use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::sync::Mutex;

// Private per-token keys keep different accounts (and permission changes) apart.
// REST responses require ETag validation. Snapshots have a separate, fixed lifetime.
pub struct Cache {
    db: Mutex<Connection>,
    namespace: Mutex<[u8; 32]>,
    disconnected: std::sync::atomic::AtomicBool,
}

pub struct Hit {
    pub etag: String,
    pub body: String,
    pub interval: Option<String>,
}

impl Cache {
    pub fn open(token: &str) -> Option<Self> {
        let dir = dirs::cache_dir()?.join("Diffy");
        std::fs::create_dir_all(&dir).ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).ok()?;
        }
        let db = Connection::open(dir.join("github.sqlite3")).ok()?;
        Self::init(db, token).ok()
    }

    fn init(db: Connection, token: &str) -> rusqlite::Result<Self> {
        db.execute_batch(
            "PRAGMA cache_size=-2048;
            PRAGMA busy_timeout=1000;
            PRAGMA journal_mode=WAL;
            PRAGMA synchronous=NORMAL;
            CREATE TABLE IF NOT EXISTS responses (
              key BLOB PRIMARY KEY, etag TEXT NOT NULL, body BLOB NOT NULL,
              interval TEXT, touched INTEGER NOT NULL
            );
            -- Without it, every cleanup reads through all stored bodies.
            CREATE INDEX IF NOT EXISTS responses_age ON responses(touched, octet_length(body));
            DELETE FROM responses WHERE touched < unixepoch()-604800;",
        )?;
        Ok(Self {
            db: Mutex::new(db),
            disconnected: Default::default(),
            namespace: Mutex::new(Sha256::digest(token).into()),
        })
    }

    fn key(&self, path: &str) -> Vec<u8> {
        Sha256::new()
            .chain_update(*self.namespace.lock().unwrap())
            .chain_update(path)
            .finalize()
            .to_vec()
    }

    pub fn get(&self, path: &str) -> Option<Hit> {
        let db = self.db.lock().ok()?;
        let key = self.key(path);
        let hit = db
            .query_row(
                "SELECT etag, body, interval FROM responses WHERE key=?1",
                [&key],
                |row| {
                    Ok(Hit {
                        etag: row.get(0)?,
                        body: row.get(1)?,
                        interval: row.get(2)?,
                    })
                },
            )
            .optional()
            .ok()??;
        let _ = db.execute(
            "UPDATE responses SET touched=unixepoch() WHERE key=?1 AND touched<unixepoch()-60",
            [&key],
        );
        Some(hit)
    }

    pub fn viewer_avatar(&self, url: &str) -> Option<Vec<u8>> {
        if !url.starts_with("https://avatars.githubusercontent.com/") {
            return None;
        }
        self.recent(url, 7 * 86400)
    }

    pub fn recent(&self, path: &str, seconds: i64) -> Option<Vec<u8>> {
        self.db.lock().ok()?.query_row(
            "SELECT CAST(body AS BLOB) FROM responses WHERE key=?1 AND touched BETWEEN unixepoch()-?2 AND unixepoch()",
            params![self.key(path), seconds], |row| row.get(0),
        ).ok()
    }

    /// A stored value together with the Unix time it was last confirmed.
    pub fn dated(&self, path: &str, seconds: i64) -> Option<(Vec<u8>, i64)> {
        self.db.lock().ok()?.query_row(
            "SELECT CAST(body AS BLOB), touched FROM responses WHERE key=?1 AND touched BETWEEN unixepoch()-?2 AND unixepoch()",
            params![self.key(path), seconds], |row| Ok((row.get(0)?, row.get(1)?)),
        ).ok()
    }

    /// The stored value is still current.
    pub fn confirm(&self, path: &str) {
        if let Ok(db) = self.db.lock() {
            let _ = db.execute(
                "UPDATE responses SET touched=unixepoch() WHERE key=?1",
                [self.key(path)],
            );
        }
    }

    pub fn discard(&self, path: &str) {
        if let Ok(db) = self.db.lock() {
            let _ = db.execute("DELETE FROM responses WHERE key=?1", [self.key(path)]);
        }
    }

    /// Switch to the keys of a renewed token and drop the old token's snapshot.
    pub fn adopt(&self, token: &str, snapshot: &str) {
        self.discard(snapshot);
        *self.namespace.lock().unwrap() = Sha256::digest(token).into();
    }

    pub fn put(
        &self,
        path: &str,
        etag: &str,
        body: &str,
        interval: Option<&str>,
    ) -> rusqlite::Result<()> {
        self.store(path, etag, body, interval, body.len())
    }

    pub fn forget_snapshot(&self, path: &str) {
        self.disconnected
            .store(true, std::sync::atomic::Ordering::Release);
        self.discard(path);
    }

    /// Snapshots may be larger than single responses. Never leave an outdated one behind.
    pub fn save_snapshot(&self, path: &str, body: &[u8]) {
        if body.len() > 16 * 1024 * 1024 {
            self.discard(path);
        } else {
            let _ = self.write(path, "", body, None);
        }
    }

    pub fn save(&self, path: &str, body: &[u8]) {
        let _ = self.store(path, "", body, None, body.len());
    }

    fn store(
        &self,
        path: &str,
        etag: &str,
        body: impl rusqlite::ToSql,
        interval: Option<&str>,
        len: usize,
    ) -> rusqlite::Result<()> {
        if len > 2 * 1024 * 1024 {
            return Ok(());
        }
        self.write(path, etag, body, interval)
    }

    fn write(
        &self,
        path: &str,
        etag: &str,
        body: impl rusqlite::ToSql,
        interval: Option<&str>,
    ) -> rusqlite::Result<()> {
        let mut db = self.db.lock().expect("cache lock");
        if self.disconnected.load(std::sync::atomic::Ordering::Acquire) {
            return Ok(());
        }
        let tx = db.transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO responses VALUES (?1,?2,?3,?4,unixepoch())",
            params![self.key(path), etag, body, interval],
        )?;
        tx.execute(
            "DELETE FROM responses WHERE rowid IN (
            SELECT id FROM (SELECT rowid AS id, SUM(octet_length(body)) OVER
            (ORDER BY touched DESC,rowid DESC) AS bytes FROM responses) WHERE bytes>67108864
            )",
            [],
        )?;
        tx.commit()
    }
}

/// An in-memory cache for tests elsewhere.
#[cfg(test)]
pub(crate) fn test_cache(token: &str) -> Cache {
    Cache::init(Connection::open_in_memory().unwrap(), token).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleanup_does_not_read_stored_bodies() {
        let cache = test_cache("test");
        let db = cache.db.lock().unwrap();
        let plan: String = db
            .query_row(
                "EXPLAIN QUERY PLAN SELECT touched, octet_length(body) FROM responses ORDER BY touched DESC",
                [],
                |row| row.get(3),
            )
            .unwrap();
        assert!(plan.contains("COVERING INDEX responses_age"), "{plan}");
    }
    #[test]
    fn rejects_large_bodies_and_evicts_oldest_first() {
        let cache = Cache::init(Connection::open_in_memory().unwrap(), "test").unwrap();
        let body = "ü".repeat(1024 * 1024);
        cache
            .put("/large", "v1", &format!("{body}!"), None)
            .unwrap();
        assert!(cache.get("/large").is_none());
        for i in 0..33 {
            cache.put(&format!("/{i}"), "v1", &body, None).unwrap();
        }
        assert!(cache.get("/0").is_none());
        assert_eq!(cache.get("/1").unwrap().body, body);
        assert!(cache.get("/32").is_some());
    }

    #[test]
    fn binary_snapshots_expire_even_when_read() {
        let cache = Cache::init(Connection::open_in_memory().unwrap(), "one").unwrap();
        cache.save("snapshot", &[255, 0, 1]);
        assert_eq!(cache.recent("snapshot", 60), Some(vec![255, 0, 1]));
        cache
            .db
            .lock()
            .unwrap()
            .execute("UPDATE responses SET touched=unixepoch()-120", [])
            .unwrap();
        assert!(cache.recent("snapshot", 60).is_none());
        assert_eq!(cache.recent("snapshot", 180), Some(vec![255, 0, 1]));
    }

    #[test]
    fn snapshots_report_their_age_and_stay_with_their_token() {
        let cache = test_cache("one");
        let big = vec![7; 3 * 1024 * 1024];
        cache.save_snapshot("overview", &big);
        let age = |seconds: i64| {
            cache
                .db
                .lock()
                .unwrap()
                .execute(
                    "UPDATE responses SET touched=unixepoch()-?1",
                    params![seconds],
                )
                .unwrap()
        };
        age(6 * 86400);
        let (body, at) = cache.dated("overview", 7 * 86400).unwrap();
        assert_eq!(body, big);
        cache.confirm("overview");
        assert!(cache.dated("overview", 60).unwrap().1 > at);
        age(8 * 86400);
        assert!(cache.dated("overview", 7 * 86400).is_none());
        cache.confirm("overview");
        cache.adopt("two", "overview");
        assert!(cache.dated("overview", 60).is_none());
        cache.save("overview", b"new");
        assert!(cache.dated("overview", 60).is_some());
        cache.adopt("one", "other");
        assert!(cache.dated("overview", 60).is_none());
    }

    #[test]
    fn viewer_avatar_outlives_regular_avatars_but_respects_url_changes() {
        let cache = Cache::init(Connection::open_in_memory().unwrap(), "one").unwrap();
        let url = "https://avatars.githubusercontent.com/u/123?v=1";
        cache.save(url, &[255, 0, 1]);
        cache
            .db
            .lock()
            .unwrap()
            .execute("UPDATE responses SET touched=unixepoch()-172800", [])
            .unwrap();
        assert!(cache.recent(url, 86400).is_none());
        assert_eq!(cache.viewer_avatar(url), Some(vec![255, 0, 1]));
        assert!(
            cache
                .viewer_avatar("https://avatars.githubusercontent.com/u/123?v=2")
                .is_none()
        );
        cache
            .db
            .lock()
            .unwrap()
            .execute("UPDATE responses SET touched=unixepoch()-604801", [])
            .unwrap();
        assert!(cache.viewer_avatar(url).is_none());
    }

    #[test]
    fn reopens_with_scope_isolation() {
        let path = std::env::temp_dir().join(format!("diffy-test-{}.sqlite", std::process::id()));
        let open = |token| Cache::init(Connection::open(&path).unwrap(), token).unwrap();
        open("one").put("/repos", "v1", "[]", Some("60")).unwrap();
        assert!(open("two").get("/repos").is_none());
        open("one").save("snapshot", b"private");
        assert!(open("two").recent("snapshot", 60).is_none());
        let hit = open("one").get("/repos").unwrap();
        assert_eq!(hit.body, "[]");
        assert_eq!(hit.interval.as_deref(), Some("60"));
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn signing_out_discards_snapshot_and_blocks_late_writes() {
    let db = Cache::init(Connection::open_in_memory().unwrap(), "one").unwrap();
    db.save("overview", b"old");
    db.forget_snapshot("overview");
    db.save("overview", b"late");
    assert!(db.recent("overview", 60).is_none());
}
