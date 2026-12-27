//! Runs systems on several threads.
//!
//! `execute` returns once every system has finished, so nothing outlives the borrow of the
//! resources. A system starts when everything it was ordered after is done AND nothing running
//! right now writes what it uses. Systems that share data are therefore safe even when nobody
//! ordered them; `.order()` is only needed when it matters which goes first.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::ptr::null;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use fxhash::FxHashMap;
use crate::ResourceHandler;
use crate::schedule::Schedule;
use crate::schedule::graph::SystemKey;
use crate::systems::entry::SendSyncNonNull;

pub struct MultiThreadedExecutor {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

struct Shared {
    run: Mutex<Run>,
    /// Something may have become ready, or everything is done.
    changed: Condvar,
}

/// What each system waits for and what it can't run beside, by its place in the schedule. Worked
/// out once, so starting a system costs a few comparisons.
pub(crate) struct Plan {
    nodes: Vec<Node>,
    root: usize,
}

struct Node {
    dependents: Vec<usize>,
    associates: Vec<usize>,
    clashes: Vec<usize>,
    waits_for: u32,
}

impl Plan {
    fn new(schedule: &Schedule) -> Option<Plan> {
        let place: FxHashMap<SystemKey, usize> = schedule.systems.keys().enumerate().map(|(i, k)| (k, i)).collect();
        let places = |keys: &[SystemKey]| keys.iter().map(|k| place[k]).collect();
        let nodes = schedule.systems.iter().map(|(key, entry)| {
            let edges = &schedule.dep_graph.edges[&key];
            Node {
                dependents: places(&edges.dependents),
                associates: places(&edges.associates),
                clashes: schedule.systems.values().enumerate()
                    .filter(|(_, other)| entry.access.iter().any(|a| other.access.iter().any(|b| a.clashes(b))))
                    .map(|(i, _)| i).collect(),
                waits_for: entry.dependency_count,
            }
        }).collect();
        Some(Plan { nodes, root: place[&schedule.dep_graph.root?] })
    }
}

/// One pass over a schedule. The pointers are only used while `execute` is waiting for `left` to
/// reach zero, and each system is held by one thread at a time.
struct Run {
    plan: *const Plan,
    systems: Vec<(*mut System, *const Vec<SendSyncNonNull>)>,
    /// How many of the systems each one waits for are done.
    gates: Vec<u32>,
    ready: Vec<usize>,
    running: Vec<usize>,
    left: usize,
    panic: Option<Box<dyn Any + Send>>,
    shutdown: bool,
}
type System = Box<dyn FnMut(&[SendSyncNonNull]) + Send + Sync>;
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
                plan: null(), systems: vec![], gates: vec![], ready: vec![], running: vec![], left: 0, panic: None, shutdown: false,
            }),
            changed: Condvar::new(),
        });
        let threads = (1..threads).map(|_| {
            let shared = shared.clone();
            std::thread::spawn(move || work(&shared, false))
        }).collect();
        MultiThreadedExecutor { shared, threads }
    }

    pub fn execute(&mut self, schedule: &mut Schedule, _resources: &mut ResourceHandler) {
        if schedule.plan.as_ref().is_none_or(|p| p.nodes.len() != schedule.systems.len()) {
            schedule.plan = Plan::new(schedule);
        }
        let Schedule { plan: Some(plan), systems, .. } = schedule else { return };
        {
            let mut run = self.shared.run.lock().unwrap();
            run.left = systems.len();
            run.plan = plan;
            run.gates.clear();
            run.gates.resize(systems.len(), 0);
            run.systems.clear();
            run.systems.extend(systems.values_mut().map(|e| (&raw mut e.system, &raw const e.args)));
            run.ready.clear();
            run.unlock(plan.root);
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
    fn node(&self, i: usize) -> &'static Node {
        // Only called during a pass, when `execute` keeps the plan borrowed
        unsafe { &(&*self.plan).nodes[i] }
    }

    /// A trigger node and everything beside it may start.
    fn unlock(&mut self, i: usize) {
        self.ready.extend(self.node(i).associates.iter().rev());
        self.ready.push(i);
    }

    /// Take a ready system that shares nothing it would fight over with the running ones.
    fn take(&mut self) -> Option<usize> {
        let at = self.ready.iter().rposition(|&r| !self.running.iter().any(|busy| self.node(r).clashes.contains(busy)))?;
        let i = self.ready.remove(at);
        self.running.push(i);
        Some(i)
    }

    fn done(&mut self, i: usize) {
        self.running.retain(|k| *k != i);
        self.left -= 1;
        for &next in &self.node(i).dependents {
            self.gates[next] += 1;
            if self.gates[next] == self.node(next).waits_for {
                self.unlock(next);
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
        let Some(i) = (if run.left > 0 { run.take() } else { None }) else {
            run = shared.changed.wait(run).unwrap();
            continue;
        };
        let (system, args) = run.systems[i];
        drop(run);
        // Nobody else has this system until `done`, and nothing running clashes with it
        let result = catch_unwind(AssertUnwindSafe(|| unsafe { (*system)(&*args) }));
        run = shared.run.lock().unwrap();
        if let Err(panic) = result {
            run.panic.get_or_insert(panic);
        }
        run.done(i);
        shared.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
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
        let runs = if cfg!(miri) { 30 } else { 5000 };
        for _ in 0..runs { app.run(Tick); }
        assert_eq!(app.resources.get::<Counter>().unwrap().0, runs * 8);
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
            let start = std::time::Instant::now();
            while start.elapsed().as_secs() < 20 && MOST.load(Ordering::SeqCst) < 3 { std::thread::yield_now(); }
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

    /// Replacing a resource after `cache_inputs` must not leave systems with the old one.
    #[test]
    fn cached_inputs_follow_a_replaced_resource() {
        for threaded in [false, true] {
            let mut app = app(3);
            if !threaded { app.add_schedule(Tick, Executor::SingleThreaded(crate::schedule::executors::single::SingleThreadedExecutor)); }
            app.cache_inputs(Tick).add_systems(Tick, |c: &mut Counter| c.0 += 1);
            app.run(Tick).run(Tick);
            assert_eq!(app.resources.get::<Counter>().unwrap().0, 2);
            app.add_resource(Counter(100));
            app.run(Tick);
            assert_eq!(app.resources.get::<Counter>().unwrap().0, 101);
        }
    }

    #[test]
    #[should_panic(expected = "Counter` twice")]
    fn one_system_cannot_hold_a_resource_twice() {
        app(1).add_systems(Tick, |_: &mut Counter, _: &Counter| {});
    }

    #[test]
    #[should_panic(expected = "but nobody added it")]
    fn a_missing_resource_is_named() {
        struct Lost;
        impl Resource for Lost {}
        app(1).add_systems(Tick, |_: &Lost| {}).run(Tick);
    }
}
