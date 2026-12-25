//! Share only overlapping GETs within one authenticated backend.
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock, Weak},
};

type Response = Result<Value, &'static str>;
type Flight = OnceLock<Response>;

#[derive(Default)]
pub(super) struct Shared(Mutex<HashMap<String, Weak<Flight>>>);

pub(super) struct Write<'a>(&'a Shared);
impl Drop for Write<'_> {
    fn drop(&mut self) {
        self.0.invalidate();
    }
}

impl Shared {
    pub fn invalidate(&self) {
        self.0.lock().unwrap().clear();
    }
    pub fn writing(&self) -> Write<'_> {
        self.invalidate();
        Write(self)
    }
    fn join(&self, path: &str) -> Arc<Flight> {
        let mut pending = self.0.lock().unwrap();
        if let Some(slot) = pending.get(path).and_then(Weak::upgrade) {
            return slot;
        }
        pending.retain(|_, entry| entry.strong_count() != 0);
        let slot = Arc::new(OnceLock::new());
        pending.insert(path.to_owned(), Arc::downgrade(&slot));
        slot
    }
    pub fn get(&self, path: &str, fetch: impl FnOnce() -> Response) -> Response {
        let slot = self.join(path);
        let _ = slot.get_or_init(fetch);
        // Move the JSON out in the common case of a single consumer.
        match Arc::try_unwrap(slot) {
            Ok(cell) => cell.into_inner().unwrap(),
            Err(shared) => shared.get().unwrap().clone(),
        }
    }
}

#[test]
fn joins_only_live_reads_and_separates_writes() {
    let reads = Shared::default();
    let a = reads.join("/a");
    assert_eq!(
        reads.get("/a", || Ok(Value::Bool(true))),
        Ok(Value::Bool(true))
    );
    assert_eq!(
        reads.get("/a", || panic!("duplicate")),
        Ok(Value::Bool(true))
    );
    assert!(!Arc::ptr_eq(&a, &reads.join("/b")));
    let during = {
        let _write = reads.writing();
        reads.join("/a")
    };
    assert!(!Arc::ptr_eq(&a, &during));
    assert!(!Arc::ptr_eq(&during, &reads.join("/a")));
    assert_eq!(reads.get("/a", || Err("failed")), Err("failed"));
    assert_eq!(reads.get("/a", || Ok(Value::Null)), Ok(Value::Null));
}
