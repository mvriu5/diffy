use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::sync::Mutex;

// Private per-token keys keep different accounts (and permission changes) apart.
// Responses are used only after a successful GitHub revalidation.
pub struct Cache {
    db: Mutex<Connection>,
    namespace: [u8; 32],
}

pub struct Hit {
    pub etag: String,
    pub body: String,
    pub interval: Option<String>,
}

impl Cache {
    pub fn open(token: &str) -> Option<Self> {
        let dir = dirs::cache_dir()?.join("Gitboard");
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
            CREATE TABLE IF NOT EXISTS responses (
              key BLOB PRIMARY KEY, etag TEXT NOT NULL, body BLOB NOT NULL,
              interval TEXT, touched INTEGER NOT NULL
            );
            DELETE FROM responses WHERE touched < unixepoch()-604800;",
        )?;
        Ok(Self {
            db: Mutex::new(db),
            namespace: Sha256::digest(token).into(),
        })
    }

    fn key(&self, path: &str) -> Vec<u8> {
        Sha256::new()
            .chain_update(self.namespace)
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

    pub fn put(
        &self,
        path: &str,
        etag: &str,
        body: &str,
        interval: Option<&str>,
    ) -> rusqlite::Result<()> {
        if body.len() > 2 * 1024 * 1024 {
            return Ok(());
        }
        let mut db = self.db.lock().expect("cache lock");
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

#[cfg(test)]
mod tests {
    use super::*;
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
    fn reopens_with_scope_isolation() {
        let path =
            std::env::temp_dir().join(format!("gitboard-test-{}.sqlite", std::process::id()));
        let open = |token| Cache::init(Connection::open(&path).unwrap(), token).unwrap();
        open("one").put("/repos", "v1", "[]", Some("60")).unwrap();
        assert!(open("two").get("/repos").is_none());
        let hit = open("one").get("/repos").unwrap();
        assert_eq!(hit.body, "[]");
        assert_eq!(hit.interval.as_deref(), Some("60"));
        std::fs::remove_file(path).unwrap();
    }
}
