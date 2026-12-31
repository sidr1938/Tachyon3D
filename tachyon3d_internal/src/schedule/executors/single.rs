use std::sync::atomic::{AtomicU32, Ordering};
use crate::{ResourceHandler};
use crate::schedule::Schedule;

pub struct SingleThreadedExecutor;
impl SingleThreadedExecutor {
    pub fn execute(&mut self, schedule: &mut Schedule, _resources: &mut ResourceHandler) {
        // To run our scheduler we need an executor,
        // typically you would want a multithreaded executor, but
        // for demonstration purposes we will go for a single thread
        // An executor can be made in anyway
        // but a basic one would start off with a queue
        let mut queue = vec![];
        // A system that panicked last time may have left a count half way
        // Reset the dependency gates for all systems to 0
        for (_, entry) in schedule.systems.iter_mut() {
            *entry.dependency_gate.get_mut() = 0;
        }
        // The dependency graph builder provides you with a slotmap,
        // directed acyclic graph, and a single root to start from
        // The algorithm batches parallel blocks, with a trigger node having associated nodes
        // to reduce memory costs of parallel - parallel block connections significantly
        // Sometimes the user wont build a plan right away and they are just prototyping, so if theres no root
        // there no plan, and we dont do anything
        if let Some(root) = &schedule.dep_graph.root {
            // Go through its assoicate nodes, reversing is optional, just makes unordered execution
            // happen forward in a single threaded basic executor if you want
            for i in schedule.dep_graph.edges.get(&root).unwrap().associates.iter().rev() {
                queue.push(i)
            }
            // Push the root up now
            queue.push(root);
        }
        // Keep looping while the queue has items
        while let Some(key) = queue.pop() {
            // Get the system entry (a system with metadata) in the slotmap via the key
            let sys = schedule.systems.get_mut(*key).unwrap();
            // A system will typically have arguements, get_disjoint_unchecked is a custom method
            // that handles it for us to get the data we need to input into the system
            // Just debug testing, not needed, everything is nominal if all schedule run orderly.
            // If you did what I did here using .rev() and putting the root after since queue is a .pop()
            // function (you can see the debug message go sequentially from 1v1 -> 2v1 -> 3v1...)
            // There is a bug if it is jumping around in a single threaded scheduler,
            // multithreaded is not gaurenteed, jumping around is expected there
            // if sys.label.is_some() {
            //     dbg![&sys.label];
            // } else {
            //     dbg![&key];
            // }
            // Deref it mutably so it can modify the state of our application
            // Schedule::prepare already looked up what it needs, or kept it from last time if
            // cache_inputs was called and no resource has changed since
            (sys.system)(&sys.args);
            // Will review over this being a vector of default keys since this section is sort of
            // connected to the old algorithm, but technically there should only be one dependent pointer
            // at all times due to the new batching system
            // ! Check out the dot format of your schedule to see what I mean if you're confused !
            let next_node = schedule.dep_graph.edges.get(key).unwrap().dependents.iter();
            for i in next_node {
                // The dependent (Eg: the next trigger node with its associates), will have
                // a max gate that if the atomic count equals it that means all dependencies have ran.
                // The other way would be where the dependent checks if the dependencies are finished,
                // that would require polling and is much slower and unreliable
                let max = schedule.systems.get(*i).unwrap().dependency_count;
                let count = &mut schedule.systems.get_mut(*i).unwrap().dependency_gate;
                // Add to the atomic count
                let current = count.fetch_add(1, Ordering::Relaxed);
                // Once the last node finishes (can be the root aswell) within the parallel block
                // the gate is unlocked and the node pushes the next task upto the queue
                if current + 1 == max {
                    // Push all of its associates, if any
                    for k in schedule.dep_graph.edges.get(i).unwrap().associates.iter().rev() {
                        queue.push(k);
                    }
                    queue.push(i);
                    // Reset for the next run, doesnt affect execution since were done with
                    // the atomic count
                    *count = AtomicU32::new(0);
                }
            }
        }
    }
}


