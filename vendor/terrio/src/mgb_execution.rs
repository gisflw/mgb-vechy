//! Scoped CPU execution for embedding applications with explicit worker limits.
use std::sync::{Arc, OnceLock, Weak};
#[derive(Clone, Default)]
enum Selected {
    #[default]
    Default,
    Serial,
    Pool(Arc<OnceLock<Weak<rayon::ThreadPool>>>),
}
thread_local! {static SELECTED:std::cell::RefCell<Selected>=const{std::cell::RefCell::new(Selected::Default)};}
struct Guard(Selected);
impl Drop for Guard {
    fn drop(&mut self) {
        SELECTED.with(|v| *v.borrow_mut() = self.0.clone());
    }
}
fn enter<R>(selected: Selected, f: impl FnOnce() -> R) -> R {
    let previous = SELECTED.with(|v| v.replace(selected));
    let _guard = Guard(previous);
    f()
}
/// Execute on the caller, including decoders and background work.
pub fn with_serial<R>(f: impl FnOnce() -> R) -> R {
    enter(Selected::Serial, f)
}
/// An owned CPU pool. Worker context follows all spawned jobs and drops with the owner.
#[derive(Clone)]
pub struct ExecutionContext {
    pool: Arc<rayon::ThreadPool>,
    key: Arc<OnceLock<Weak<rayon::ThreadPool>>>,
}
impl ExecutionContext {
    /// Build a pool with precisely the requested positive worker limit.
    pub fn new(workers: usize) -> std::result::Result<Self, rayon::ThreadPoolBuildError> {
        let key = Arc::new(OnceLock::new());
        let for_workers = key.clone();
        let pool = Arc::new(
            rayon::ThreadPoolBuilder::new()
                .num_threads(workers.max(1))
                .panic_handler(|_| {})
                .start_handler(move |_| {
                    SELECTED.with(|v| *v.borrow_mut() = Selected::Pool(for_workers.clone()));
                })
                .build()?,
        );
        let _ = key.set(Arc::downgrade(&pool));
        Ok(Self { pool, key })
    }
    /// Make this context active for the entire operation. Background jobs run on this same pool.
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        let _keep_alive = &self.pool;
        enter(Selected::Pool(self.key.clone()), f)
    }
}
pub(crate) fn selected_pool() -> Option<Option<Arc<rayon::ThreadPool>>> {
    SELECTED.with(|v| match &*v.borrow() {
        Selected::Default => None,
        Selected::Serial => Some(None),
        Selected::Pool(key) => Some(key.get().and_then(Weak::upgrade)),
    })
}

/// Carry the caller's scoped execution choice into a short-lived decoder thread.
pub(crate) fn inherit<R>(operation: impl FnOnce() -> R) -> impl FnOnce() -> R {
    let selected = SELECTED.with(|value| value.borrow().clone());
    move || enter(selected, operation)
}
