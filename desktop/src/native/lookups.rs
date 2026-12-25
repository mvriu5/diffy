//! Session-local picker data. UI reads never wait on a network request.
use super::*;
use std::sync::Mutex;
use std::time::{Duration, Instant};

type Entry<T> = Arc<Mutex<Option<(Instant, T)>>>;
pub(super) struct Cache<T> {
    ttl: Duration,
    entries: HashMap<String, Entry<T>>,
}
impl<T: Clone> Cache<T> {
    fn new(seconds: u64) -> Self {
        Self {
            ttl: Duration::from_secs(seconds),
            entries: HashMap::new(),
        }
    }
    pub fn get(&self, key: &str) -> Option<T> {
        let guard = self.entries.get(key)?.try_lock().ok()?;
        let (at, value) = guard.as_ref()?;
        (at.elapsed() < self.ttl).then(|| value.clone())
    }
    pub fn put(&mut self, key: String, value: T) {
        self.entries
            .insert(key, Arc::new(Mutex::new(Some((Instant::now(), value)))));
    }
    pub fn invalidate(&mut self, key: &str) {
        self.entries.remove(key);
    }
    // The per-key lock is only taken on background threads. Rapid reopens share one request.
    pub fn loader<F>(
        &mut self,
        key: &str,
        fetch: F,
    ) -> impl FnOnce() -> Result<T> + Send + use<T, F>
    where
        T: Send + 'static,
        F: FnOnce() -> Result<T> + Send + 'static,
    {
        let ttl = self.ttl;
        self.entries.retain(|_, entry| {
            Arc::strong_count(entry) > 1
                || entry
                    .try_lock()
                    .is_ok_and(|v| v.as_ref().is_some_and(|(at, _)| at.elapsed() < ttl))
        });
        let entry = self.entries.entry(key.to_owned()).or_default().clone();
        move || {
            let mut slot = entry.lock().map_err(|_| "Cache not available.")?;
            if let Some((at, value)) = &*slot
                && at.elapsed() < ttl
            {
                return Ok(value.clone());
            }
            let value = fetch()?;
            *slot = Some((Instant::now(), value.clone()));
            Ok(value)
        }
    }
}
pub(super) struct Lookups {
    pub tips: Cache<String>,
    pub planning: Cache<V>,
    pub choices: Cache<(Vec<String>, bool)>,
    pub people: Cache<Vec<V>>,
    pub labels: Cache<Vec<V>>,
    pub projects: Cache<Vec<editors::Project>>,
    pub fields: Cache<editors::Project>,
    pub issues: Cache<Vec<V>>,
}
impl Default for Lookups {
    fn default() -> Self {
        Self {
            tips: Cache::new(600),
            planning: Cache::new(60),
            choices: Cache::new(30),
            people: Cache::new(600),
            labels: Cache::new(600),
            projects: Cache::new(600),
            fields: Cache::new(600),
            issues: Cache::new(60),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shares_pending_requests_and_isolates_keys() {
        let mut c = Cache::new(60);
        let first = c.loader("a", || Ok(7));
        let next = c.loader("a", || panic!("duplicate request"));
        assert_eq!(first(), Ok(7));
        assert_eq!(next(), Ok(7));
        assert_eq!(c.get("a"), Some(7));
        assert_eq!(c.get("b"), None);
        c.invalidate("a");
        assert_eq!(c.get("a"), None);
    }
    #[test]
    fn retries_failures_and_expires() {
        let mut c = Cache::new(60);
        assert!(c.loader("repo", || Err("offline"))().is_err());
        assert_eq!(c.loader("repo", || Ok(1))(), Ok(1));
        c.ttl = Duration::ZERO;
        assert_eq!(c.get("repo"), None);
        assert_eq!(c.loader("repo", || Ok(2))(), Ok(2));
    }
}
