//! Runs systems on several threads.
//!
//! `execute` returns once every system has finished, so nothing outlives the borrow of the
//! resources. A system starts when everything it was ordered after is done AND nothing running
//! right now writes what it uses. Systems that share data are therefore safe even when nobody
//! ordered them; `.order()` is only needed when it matters which goes first.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::ptr::null_mut;
use std::sync::{Arc, Condvar, Mutex};
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;
use crate::ResourceHandler;
use crate::resources::fetch::DisjointedAccess;
use crate::schedule::Schedule;
use crate::schedule::graph::SystemKey;
use crate::systems::variadics::OwnershipType;

pub struct MultiThreadedExecutor {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

struct Shared {
    run: Mutex<Run>,
    /// Something may have become ready, or everything is done.
    changed: Condvar,
}

/// One pass over a schedule. The pointers are only used while `execute` is waiting for `left` to
/// reach zero, and each system is held by one thread at a time.
struct Run {
    schedule: *mut Schedule,
    resources: *mut ResourceHandler,
    ready: Vec<SystemKey>,
    running: Vec<SystemKey>,
    left: usize,
    panic: Option<Box<dyn Any + Send>>,
    shutdown: bool,
}
unsafe impl Send for Run {}

impl MultiThreadedExecutor {
    /// One thread per core. The label is kept so existing code compiles; the pool is the
    /// executor's own, so no workgroup has to be installed.
    pub fn new<T: 'static>(_workgroup: T) -> Self {
        Self::with_threads(std::thread::available_parallelism().map_or(2, |n| n.get()))
    }

    /// `threads` counts the calling thread, which works too while it waits.
    pub fn with_threads(threads: usize) -> Self {
        let shared = Arc::new(Shared {
            run: Mutex::new(Run {
                schedule: null_mut(), resources: null_mut(), ready: vec![], running: vec![], left: 0, panic: None, shutdown: false,
            }),
            changed: Condvar::new(),
        });
        let threads = (1..threads).map(|_| {
            let shared = shared.clone();
            std::thread::spawn(move || work(&shared, false))
        }).collect();
        MultiThreadedExecutor { shared, threads }
    }

    pub fn execute(&mut self, schedule: &mut Schedule, resources: &mut ResourceHandler) {
        let Some(root) = schedule.dep_graph.root else { return };
        for (_, entry) in schedule.systems.iter_mut() {
            *entry.dependency_gate.get_mut() = 0;
        }
        {
            let mut run = self.shared.run.lock().unwrap();
            run.left = schedule.systems.len();
            run.schedule = schedule;
            run.resources = resources;
            run.unlock(root);
        }
        self.shared.changed.notify_all();
        work(&self.shared, true);
        let panic = self.shared.run.lock().unwrap().panic.take();
        if let Some(panic) = panic {
            resume_unwind(panic);
        }
    }
}

impl Drop for MultiThreadedExecutor {
    fn drop(&mut self) {
        self.shared.run.lock().unwrap().shutdown = true;
        self.shared.changed.notify_all();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

impl Run {
    /// A trigger node and everything beside it may start.
    fn unlock(&mut self, node: SystemKey) {
        let beside = unsafe { &(&(*self.schedule).dep_graph.edges)[&node].associates };
        self.ready.extend(beside.iter().rev());
        self.ready.push(node);
    }

    /// Take a ready system that shares nothing it would fight over with the running ones.
    fn take(&mut self) -> Option<SystemKey> {
        let systems = unsafe { &(*self.schedule).systems };
        let clash = |a: SystemKey, b: SystemKey| systems[a].ptrs.iter().any(|(own, id)| systems[b].ptrs.iter().any(|(other, same)| {
            id == same && (matches!(own, OwnershipType::Mut) || matches!(other, OwnershipType::Mut))
        }));
        let at = self.ready.iter().rposition(|&r| !self.running.iter().any(|&busy| clash(r, busy)))?;
        let key = self.ready.remove(at);
        self.running.push(key);
        Some(key)
    }

    fn done(&mut self, key: SystemKey) {
        self.running.retain(|k| *k != key);
        self.left -= 1;
        let schedule = self.schedule;
        for next in unsafe { &(&(*schedule).dep_graph.edges)[&key].dependents } {
            let entry = unsafe { &(&(*schedule).systems)[*next] };
            if entry.dependency_gate.fetch_add(1, Ordering::Relaxed) + 1 == entry.dependency_count {
                self.unlock(*next);
            }
        }
        // A system that nothing leads to can never start. Don't wait for it.
        if self.ready.is_empty() && self.running.is_empty() {
            self.left = 0;
        }
    }
}

/// Run systems until told to stop. The caller stops as soon as the pass is over.
fn work(shared: &Shared, caller: bool) {
    let mut run = shared.run.lock().unwrap();
    loop {
        if run.shutdown || (caller && run.left == 0) {
            return;
        }
        let Some(key) = (if run.left > 0 { run.take() } else { None }) else {
            run = shared.changed.wait(run).unwrap();
            continue;
        };
        let entry = unsafe { (&mut (*run.schedule).systems).get_mut(key).unwrap() };
        let args = match &entry.cache {
            Some(cache) => cache.clone(),
            None => unsafe { (&mut (*run.resources).internal).fetch_args_unchecked(&entry.ptrs) },
        };
        // Only the function itself is borrowed while it runs; the rest stays readable.
        let system = &raw mut entry.system;
        drop(run);
        let result = catch_unwind(AssertUnwindSafe(|| unsafe { (*system)(&args) }));
        run = shared.run.lock().unwrap();
        if let Err(panic) = result {
            run.panic.get_or_insert(panic);
        }
        run.done(key);
        shared.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use crate::{Resource, app::AppT3D, schedule::executors::Executor, systems::variadics::SystemMethods};

    struct Tick;
    struct Counter(usize);
    impl Resource for Counter {}
    struct Log(Mutex<Vec<&'static str>>);
    impl Resource for Log {}

    fn app(threads: usize) -> AppT3D {
        let mut app = AppT3D::new();
        app.add_schedule(Tick, Executor::MultiThreaded(MultiThreadedExecutor::with_threads(threads)))
            .add_resource(Counter(0)).add_resource(Log(Mutex::new(vec![])));
        app
    }

    /// Eight unordered systems fight over one number. A lost update means two ran at once.
    #[test]
    fn writers_never_overlap() {
        fn add(c: &mut Counter) {
            let before = c.0;
            std::hint::black_box((0..50).sum::<usize>());
            c.0 = before + 1;
        }
        let mut app = app(6);
        app.add_systems(Tick, (add, add, add, add, add, add, add, add));
        for _ in 0..5000 { app.run(Tick); }
        assert_eq!(app.resources.get::<Counter>().unwrap().0, 40_000);
    }

    #[test]
    fn order_is_kept_and_run_waits_for_the_end() {
        let mut app = app(4);
        fn first(l: &Log) { l.0.lock().unwrap().push("first") }
        fn side(l: &Log) { std::thread::sleep(std::time::Duration::from_micros(200)); l.0.lock().unwrap().push("side") }
        fn last(l: &Log) { l.0.lock().unwrap().push("last") }
        app.add_systems(Tick, (first, (side, side, side), last).order());
        for _ in 0..200 {
            app.run(Tick);
            let log = std::mem::take(&mut *app.resources.get::<Log>().unwrap().0.lock().unwrap());
            assert_eq!(log, ["first", "side", "side", "side", "last"]);
        }
    }

    #[test]
    fn readers_do_run_together() {
        static NOW: AtomicUsize = AtomicUsize::new(0);
        static MOST: AtomicUsize = AtomicUsize::new(0);
        fn slow(_: &Counter) {
            MOST.fetch_max(NOW.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(20));
            NOW.fetch_sub(1, Ordering::SeqCst);
        }
        let mut app = app(4);
        app.add_systems(Tick, (slow, slow, slow, slow));
        app.run(Tick);
        assert!(MOST.load(Ordering::SeqCst) >= 3);
    }

    #[test]
    fn a_panic_reaches_the_caller() {
        let mut app = app(3);
        app.add_systems(Tick, (|| panic!("oops"), || {}));
        assert!(catch_unwind(AssertUnwindSafe(|| { app.run(Tick); })).is_err());
    }
}
