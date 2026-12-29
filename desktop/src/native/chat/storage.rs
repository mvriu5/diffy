//! Chat history in SQLite. The UI thread only collects what changed. One writer
//! thread applies those changes in the order they were made.
use super::*;
use rusqlite::{Connection, params};
use std::{
    cell::Cell,
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    sync::mpsc,
};

const VERSION: i64 = 1;

/// Where a turn was last written, so finished messages are serialized once.
#[derive(Default)]
pub(super) struct Stored(Cell<Option<(u64, usize)>>);
impl Clone for Stored {
    // A copied message still has to be written for its new owner.
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// Text that was not sent yet. Attachments only leave their names.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Unsent {
    prompt: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    queued: Vec<QueuedPrompt>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    compare_model: Option<(String, String)>,
    /// Project, sources, mode and model of the new-chat page.
    #[serde(skip_serializing_if = "Option::is_none")]
    chat: Option<serde_json::Value>,
}

enum Change {
    Reset,
    Meta(&'static str, String),
    Thread(u64, String),
    Turn(u64, usize, String),
    Truncate(u64, usize),
    Unsent(u64, Option<String>),
    Delete(u64),
}

struct Job {
    changes: Vec<Change>,
    /// Contains everything, so it may follow a failed write.
    full: bool,
    done: Option<mpsc::Sender<bool>>,
}

#[derive(Default, Clone, Copy)]
struct Record {
    body: u64,
    unsent: u64,
    turns: usize,
}
#[derive(Default)]
struct Written {
    meta: HashMap<&'static str, u64>,
    threads: HashMap<u64, Record>,
    draft: u64,
}

pub(super) struct Database {
    jobs: Option<mpsc::Sender<Job>>,
    writer: Option<std::thread::JoinHandle<()>>,
    written: Written,
    failed: Arc<AtomicBool>,
    failures: async_channel::Receiver<()>,
}

pub(super) struct Loaded {
    pub db: Database,
    pub store: Store,
    pub draft: Thread,
}

pub(super) fn path(file: &Path) -> PathBuf {
    file.with_extension("sqlite3")
}

fn hash(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Everything except the messages, which have their own rows.
fn body(thread: &mut Thread) -> serde_json::Result<String> {
    if let Some(live) = &thread.followups {
        let count = live.inbox.unconfirmed_count();
        thread.unconfirmed_at_save = (count > 0).then_some(count);
    }
    let turns = std::mem::take(&mut thread.turns);
    let body = serde_json::to_string(thread);
    thread.turns = turns;
    body
}

fn unsent(thread: &Thread, chat: Option<serde_json::Value>) -> serde_json::Result<Option<String>> {
    // Active attachments already belong to the request. New drops may still
    // be waiting for the next message even while that request is running.
    let files = thread
        .files
        .iter()
        .filter(|_| !thread.busy)
        .chain(thread.deferred_files.iter())
        .filter(|f| !thread.library.contains(f))
        .map(|f| f.name.clone())
        .collect();
    let value = Unsent {
        prompt: if branches::temporary_prompt(&thread.prompt) {
            String::new()
        } else {
            thread.prompt.clone()
        },
        queued: thread
            .pending_choice
            .iter()
            .chain(&thread.queued)
            .cloned()
            .collect(),
        files,
        compare_model: thread.compare_model.clone(),
        chat,
    };
    if value.prompt.is_empty()
        && value.queued.is_empty()
        && value.files.is_empty()
        && value.compare_model.is_none()
        && value.chat.is_none()
    {
        return Ok(None);
    }
    serde_json::to_string(&value).map(Some)
}

impl Written {
    fn changes(
        &mut self,
        store: &mut Store,
        draft: &mut Thread,
        full: bool,
    ) -> serde_json::Result<Vec<Change>> {
        let mut out = vec![];
        if full {
            *self = Self::default();
            out.push(Change::Reset);
        }
        let order: Vec<_> = store
            .threads
            .iter()
            .filter(|t| !t.temporary)
            .map(|t| t.id)
            .collect();
        for (key, value) in [
            ("rail", serde_json::to_string(&store.rail)?),
            ("memory", serde_json::to_string(&store.memory)?),
            ("efforts", serde_json::to_string(&store.efforts)?),
            ("last_model", serde_json::to_string(&store.last_model)?),
            ("editor", serde_json::to_string(&store.editor)?),
            ("projects", serde_json::to_string(&store.projects)?),
            ("order", serde_json::to_string(&order)?),
        ] {
            let next = hash(&value);
            if self.meta.insert(key, next) != Some(next) {
                out.push(Change::Meta(key, value));
            }
        }
        let live: HashSet<_> = order.into_iter().collect();
        self.threads.retain(|id, _| {
            let keep = live.contains(id);
            if !keep {
                out.push(Change::Delete(*id));
            }
            keep
        });
        for thread in store.threads.iter_mut().filter(|t| !t.temporary) {
            let id = thread.id;
            let known = self.threads.get(&id).copied();
            let old = known.unwrap_or_default();
            let value = body(thread)?;
            let next = hash(&value);
            if known.is_none() || old.body != next {
                out.push(Change::Thread(id, value));
            }
            for (index, turn) in thread.turns.iter().enumerate() {
                if full || turn.stored.0.get() != Some((id, index)) {
                    out.push(Change::Turn(id, index, serde_json::to_string(turn)?));
                    turn.stored.0.set(Some((id, index)));
                }
            }
            if old.turns > thread.turns.len() {
                out.push(Change::Truncate(id, thread.turns.len()));
            }
            let text = unsent(thread, None)?;
            let waiting = hash(&text);
            if old.unsent != waiting && (known.is_some() || text.is_some()) {
                out.push(Change::Unsent(id, text));
            }
            self.threads.insert(
                id,
                Record {
                    body: next,
                    unsent: waiting,
                    turns: thread.turns.len(),
                },
            );
        }
        // The new-chat draft has its own unsent row, outside the thread filter above.
        let text = if draft.temporary {
            None
        } else {
            unsent(draft, Some(serde_json::to_value(&*draft)?))?
        };
        let next = hash(&text);
        if std::mem::replace(&mut self.draft, next) != next {
            out.push(Change::Unsent(0, text));
        }
        Ok(out)
    }
}

fn apply(db: &Connection, changes: &[Change]) -> rusqlite::Result<()> {
    let run = |sql: &str, params: &[&dyn rusqlite::ToSql]| {
        db.prepare_cached(sql)?.execute(params).map(|_| ())
    };
    for change in changes {
        match change {
            Change::Reset => db.execute_batch(
                "DELETE FROM meta; DELETE FROM threads; DELETE FROM turns; DELETE FROM unsent;",
            )?,
            Change::Meta(key, value) => run(
                "INSERT OR REPLACE INTO meta(key,value) VALUES(?1,?2)",
                params![key, value],
            )?,
            Change::Thread(id, body) => run(
                "INSERT OR REPLACE INTO threads(id,body) VALUES(?1,?2)",
                params![*id as i64, body],
            )?,
            Change::Turn(id, index, body) => run(
                "INSERT OR REPLACE INTO turns(thread,position,body) VALUES(?1,?2,?3)",
                params![*id as i64, *index as i64, body],
            )?,
            Change::Truncate(id, len) => run(
                "DELETE FROM turns WHERE thread=?1 AND position>=?2",
                params![*id as i64, *len as i64],
            )?,
            Change::Unsent(id, Some(body)) => run(
                "INSERT OR REPLACE INTO unsent(thread,body) VALUES(?1,?2)",
                params![*id as i64, body],
            )?,
            Change::Unsent(id, None) => {
                run("DELETE FROM unsent WHERE thread=?1", params![*id as i64])?
            }
            Change::Delete(id) => {
                for sql in [
                    "DELETE FROM threads WHERE id=?1",
                    "DELETE FROM turns WHERE thread=?1",
                    "DELETE FROM unsent WHERE thread=?1",
                ] {
                    run(sql, params![*id as i64])?;
                }
            }
        }
    }
    Ok(())
}

fn commit(db: &mut Connection, changes: &[Change]) -> rusqlite::Result<()> {
    let tx = db.transaction()?;
    apply(&tx, changes)?;
    tx.commit()
}

type Failure = Box<dyn std::error::Error>;

fn read(db: &Connection) -> std::result::Result<(Store, Thread), Failure> {
    let mut store = Store::default();
    let mut order: Vec<u64> = vec![];
    let mut query = db.prepare("SELECT key,value FROM meta")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        let value: String = row.get(1)?;
        match key.as_str() {
            "rail" => store.rail = serde_json::from_str(&value)?,
            "memory" => store.memory = serde_json::from_str(&value)?,
            "efforts" => store.efforts = serde_json::from_str(&value)?,
            "last_model" => store.last_model = serde_json::from_str(&value)?,
            "editor" => store.editor = serde_json::from_str(&value)?,
            "projects" => store.projects = serde_json::from_str(&value)?,
            "order" => order = serde_json::from_str(&value)?,
            _ => {}
        }
    }
    let mut threads = HashMap::new();
    let mut query = db.prepare("SELECT id,body FROM threads")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let id = row.get::<_, i64>(0)? as u64;
        let mut thread: Thread = serde_json::from_str(&row.get::<_, String>(1)?)?;
        thread.id = id;
        threads.insert(id, thread);
    }
    let mut query =
        db.prepare("SELECT thread,position,body FROM turns ORDER BY thread,position")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let id = row.get::<_, i64>(0)? as u64;
        let index = row.get::<_, i64>(1)? as usize;
        let Some(thread) = threads.get_mut(&id) else {
            continue;
        };
        let turn: Turn = serde_json::from_str(&row.get::<_, String>(2)?)?;
        if index == thread.turns.len() {
            turn.stored.0.set(Some((id, index)));
        }
        thread.turns.push(turn);
    }
    let mut draft = Thread::default();
    let mut query = db.prepare("SELECT thread,body FROM unsent")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let id = row.get::<_, i64>(0)? as u64;
        let mut value: Unsent = serde_json::from_str(&row.get::<_, String>(1)?)?;
        let thread = if id == 0 {
            if let Some(chat) = value.chat.take() {
                draft = serde_json::from_value(chat)?;
            }
            // An unattended restart must not carry over elevated access.
            draft.full_access = false;
            &mut draft
        } else if let Some(thread) = threads.get_mut(&id) {
            thread
        } else {
            continue;
        };
        thread.prompt = value.prompt;
        thread.queued = value.queued.into();
        thread.compare_model = value.compare_model;
        thread.lost_files = value.files;
    }
    for id in order {
        store.threads.extend(threads.remove(&id));
    }
    let mut rest: Vec<_> = threads.into_values().collect();
    rest.sort_by_key(|t| std::cmp::Reverse(t.id));
    store.threads.extend(rest);
    Ok((store, draft))
}

/// Older files could lack IDs. Rows need a unique one per chat.
fn repair_ids(store: &mut Store) {
    let mut next = store.threads.iter().map(|t| t.id).max().unwrap_or_default();
    let mut seen = HashSet::from([0]);
    for thread in &mut store.threads {
        if !seen.insert(thread.id) {
            next += 1;
            thread.id = next;
            seen.insert(next);
        }
    }
}

/// Imports the JSON history once. The file itself is never modified.
fn migrate(db: &mut Connection, file: &Path) -> std::result::Result<(), Failure> {
    let mut store: Store = match std::fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Default::default(),
        Err(e) => return Err(e.into()),
    };
    repair_ids(&mut store);
    let changes = Written::default().changes(&mut store, &mut Thread::default(), true)?;
    let tx = db.transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS threads(id INTEGER PRIMARY KEY, body TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS turns(
            thread INTEGER NOT NULL, position INTEGER NOT NULL, body TEXT NOT NULL,
            PRIMARY KEY(thread,position));
        CREATE TABLE IF NOT EXISTS unsent(thread INTEGER PRIMARY KEY, body TEXT NOT NULL);",
    )?;
    apply(&tx, &changes)?;
    let (copy, _) = read(&tx)?;
    if serde_json::to_value(&copy)? != serde_json::to_value(&store)? {
        return Err("The imported chat history differs from the original.".into());
    }
    tx.pragma_update(None, "user_version", VERSION)?;
    tx.commit()?;
    Ok(())
}

impl Database {
    pub(super) fn open(file: &Path) -> std::result::Result<Loaded, Failure> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut db = Connection::open(path(file))?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA secure_delete=ON;",
        )?;
        match db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? {
            0 => migrate(&mut db, file)?,
            VERSION => {}
            _ => return Err("Chat history was written by a newer version.".into()),
        }
        let (mut store, mut draft) = read(&db)?;
        let mut written = Written::default();
        written.changes(&mut store, &mut draft, false)?;
        let failed = Arc::new(AtomicBool::new(false));
        let (signal, failures) = async_channel::bounded(1);
        let (jobs, queue) = mpsc::channel::<Job>();
        let state = failed.clone();
        let writer = std::thread::Builder::new()
            .name("chat-history".into())
            .spawn(move || {
                for job in queue {
                    // After a failure only a complete snapshot can restore a consistent state.
                    let ok = (job.full || !state.load(Ordering::SeqCst))
                        && commit(&mut db, &job.changes).is_ok();
                    state.store(!ok, Ordering::SeqCst);
                    if !ok {
                        let _ = signal.try_send(());
                    }
                    if let Some(done) = job.done {
                        let _ = done.send(ok);
                    }
                }
            })?;
        Ok(Loaded {
            db: Self {
                jobs: Some(jobs),
                writer: Some(writer),
                written,
                failed,
                failures,
            },
            store,
            draft,
        })
    }

    /// Queues changes in order. With `wait` it returns once they are committed.
    pub(super) fn write(&mut self, store: &mut Store, draft: &mut Thread, wait: bool) -> bool {
        loop {
            let full = self.failed.load(Ordering::SeqCst);
            let Ok(changes) = self.written.changes(store, draft, full) else {
                self.failed.store(true, Ordering::SeqCst);
                return false;
            };
            if changes.is_empty() && !wait {
                return true;
            }
            let (done, result) = mpsc::channel();
            let job = Job {
                changes,
                full,
                done: wait.then_some(done),
            };
            let sent = self
                .jobs
                .as_ref()
                .is_some_and(|jobs| jobs.send(job).is_ok());
            if !sent {
                return false;
            }
            if !wait || result.recv() == Ok(true) {
                return true;
            }
            if full {
                return false;
            }
        }
    }

    pub(super) fn failures(&self) -> async_channel::Receiver<()> {
        self.failures.clone()
    }

    /// Rewrites the unsent text of this chat, for example after a one-time notice.
    pub(super) fn forget_unsent(&mut self, id: u64) {
        if id == 0 {
            self.written.draft = 0;
        } else if let Some(record) = self.written.threads.get_mut(&id) {
            record.unsent = 0;
        }
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        // Closing the channel lets the writer finish everything already queued.
        self.jobs = None;
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

impl Thread {
    /// Nothing starts by itself after a restart: queued messages return to the composer.
    pub(super) fn restore_unsent(&mut self) {
        let mut notes = vec![];
        if !self.queued.is_empty() {
            self.restore_queue();
            notes.push("Queued messages are back in the composer. Nothing was sent.".to_owned());
        }
        let files = std::mem::take(&mut self.lost_files);
        if !files.is_empty() {
            notes.push(format!(
                "Attachments are not kept across restarts. Attach again: {}.",
                files.join(", ")
            ));
        }
        if !notes.is_empty() {
            self.notice = notes.join(" ");
        }
    }
}

impl State {
    /// Queues a write and returns immediately. Failures arrive through `watch_storage`.
    pub(super) fn queue_save(&mut self) -> bool {
        self.db
            .as_mut()
            .is_some_and(|db| db.write(&mut self.store, &mut self.draft, false))
    }

    fn unsent_signature(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.store.rail.width.hash(&mut hasher);
        for thread in self.store.threads.iter().chain([&self.draft]) {
            if let Some(live) = &thread.followups {
                live.inbox.unconfirmed_count().hash(&mut hasher);
            }
            (
                thread.id,
                &thread.prompt,
                thread.reply_to,
                thread.files.len(),
                thread.deferred_files.len(),
            )
                .hash(&mut hasher);
            for next in thread.pending_choice.iter().chain(&thread.queued) {
                (
                    &next.prompt,
                    next.reply_to,
                    &next.provider,
                    &next.model,
                    &next.effort,
                )
                    .hash(&mut hasher);
            }
        }
        let draft = &self.draft;
        (&draft.folder, draft.project_from_folder).hash(&mut hasher);
        (&draft.links, &draft.provider, &draft.model).hash(&mut hasher);
        (draft.mode as u8, &draft.compare_model, &draft.base).hash(&mut hasher);
        if let Some(project) = &draft.project {
            (&project.name, &project.path).hash(&mut hasher);
        }
        hasher.finish()
    }
}

impl Board {
    /// Saves unsent text after a short typing pause and reports failed writes.
    pub(super) fn watch_storage(&mut self, cx: &mut Context<Self>) {
        let Some(db) = &self.chat.db else { return };
        let executor = cx.background_executor().clone();
        if self.chat.storage_watch.is_none() {
            let failures = db.failures();
            let timer = executor.clone();
            self.chat.storage_watch = Some(cx.spawn(async move |this, cx| {
                while failures.recv().await.is_ok() {
                    let shown = this.update(cx, |b, cx| {
                        b.error = Some(SAVE_FAILED);
                        cx.notify();
                    });
                    if shown.is_err() {
                        break;
                    }
                    timer.timer(std::time::Duration::from_secs(5)).await;
                    let _ = this.update(cx, |b, _| b.chat.queue_save());
                }
            }));
        }
        let signature = self.chat.unsent_signature();
        if self.chat.unsent == signature {
            return;
        }
        self.chat.unsent = signature;
        self.chat.unsent_timer = Some(cx.spawn(async move |this, cx| {
            executor.timer(std::time::Duration::from_millis(400)).await;
            let _ = this.update(cx, |b, _| b.chat.queue_save());
        }));
    }
}

#[cfg(test)]
mod tests;
