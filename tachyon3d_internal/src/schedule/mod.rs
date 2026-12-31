use std::any::{Any, TypeId};
use std::collections::HashSet;
use std::ops::DerefMut;
use fxhash::FxHashMap;
use slotmap::DenseSlotMap;
use crate::{ResourceHandler};
use crate::schedule::executors::Executor;
use crate::schedule::executors::multi::Plan;

use crate::schedule::graph::{DependencyGraph, SystemKey};
use crate::systems::entry::{SendSyncNonNull, SystemEntry};
use crate::systems::variadics::{AccessKind, DestructureTuple, ScheduleBuilder};


pub mod graph;
pub mod executors;

pub struct ScheduleHandler {
    pub internal: FxHashMap<TypeId, Schedule>,
}

impl ScheduleHandler {
    pub fn get<T: 'static>(&self, label: T) -> Option<&Schedule> {
        self.internal.get(&label.type_id()).and_then(|f| Some(f))
    }
    pub fn get_mut<T: 'static>(&mut self, label: T) -> Option<&mut Schedule> {
        self.internal.get_mut(&label.type_id()).and_then(move |f| Some(f))
    }
}

pub struct Schedule {
    pub systems: DenseSlotMap<SystemKey, SystemEntry>,
    pub executor: Option<Executor>,
    pub dep_graph: DependencyGraph,
    /// The resource version the arguments were looked up at
    args_from: Option<u64>,
    /// The graph in the form the multithreaded executor uses. Rebuilt when systems are added
    plan: Option<Plan>,
}

impl Schedule {
    pub fn new(executor: Option<Executor>) -> Self {
        Schedule {
            systems: Default::default(),
            executor,
            dep_graph: DependencyGraph {
                edges: Default::default(),
                root: None,
            },
            args_from: None,
            plan: None,
        }
    }
    pub fn run(&mut self, resources: &mut ResourceHandler) {
        self.prepare(resources);
        let mut exec = self.executor.take();
        match exec.as_mut().expect("SCHEDULE: Called run on schedule with no executor") {
            Executor::SingleThreaded(single_threaded_executor) => {
                single_threaded_executor.execute(self, resources);
            },
            Executor::MultiThreaded(multi_threaded_executor) => {
                multi_threaded_executor.execute(self, resources);
            },
            Executor::Custom(executor) => {
                executor.deref_mut().execute(self, resources);
            },
        }
        self.executor = exec;
        // Spawns and despawns asked for by the systems happen now that nobody is looking
        #[cfg(feature = "ecs")]
        if let Some(world) = resources.get_mut::<crate::ecs::World>() {
            world.apply();
        }
    }
    /// Point every system at its resources
    // Reviewed - Good
    pub fn prepare(&mut self, resources: &mut ResourceHandler) {
        // Does a cache exist for this argument, and is it valid (version cached = current version)?
        // If yes, all good and continue with the cache pointers
        if self.args_from == Some(resources.version()) {
            return;
        }
        // One pointer per resource, shared by all the systems that use it
        // Avoids relookups
        let mut found: FxHashMap<TypeId, SendSyncNonNull> = FxHashMap::default();
        // Cached pointers are stored within the system
        for (_, entry) in self.systems.iter_mut() {
            entry.args.clear();
            for access in entry.access.iter().filter(|a| a.kind == AccessKind::Resource) {
                let pointer = *found.entry(access.id).or_insert_with(|| resources.pointer(&access.id).unwrap_or_else(
                    || panic!("system `{}` needs the resource `{}`, but nobody added it", entry.name, access.name)
                ));
                entry.args.push(pointer);
            }
        }
        // Stores the pointer and stores the version it got it from
        self.args_from = Some(resources.version());
    }
    pub fn add_systems<'a, U>(&'a mut self, systems: impl DestructureTuple<U, ScheduleBuilder<'a>, ()>) -> &'a mut Self {
        // args_from is which version the scheduler cached its pointers to resources from, on adding a new system we
        // reset it to none so it fills that systems cache up (as well as all the others but its so cheap it doesnt matter too much)
        self.args_from = None;
        self.plan = None;
        let current_trigger_node = self.dep_graph.root;
        // So other nodes can attach to an already existing root node if there is one
        let mut current_rank = Vec::new();
        if let Some(current_trig) = self.dep_graph.root {
            current_rank.push(current_trig);
        }
        let mut builder = ScheduleBuilder {
            last_rank: Vec::new(),
            current_rank,
            current_trigger_node,
            system_keys: Vec::new(),
            schedule: self,
        };
        systems.destructure(&mut builder);
        builder.schedule
    }
    pub fn add_systems_internal<'a, U>(&'a mut self, systems: impl DestructureTuple<U, ScheduleBuilder<'a>, ()>) {
        self.add_systems(systems);
    }
    pub fn edges_to_dot(&self) -> String {
        let mut dot = String::from("digraph DependencyGraph {\n");
        let mut associated = HashSet::new();
        let mut last_rank_set = HashSet::new();
        dot.push_str("node [shape=box, style=\"rounded, filled\", width=1.6, fontname=\"Helvetica\", fillcolor=lightblue color=none];\n");
        dot.push_str("edge [color=cadetblue, style=dashed, penwidth=2.5];\n");
        for i in self.dep_graph.edges.iter() {
            for k in i.1.dependents.iter() {
                last_rank_set.insert(k);
            }
            for k in i.1.associates.iter() {
                associated.insert(k);
            }
        }
        //dot.push_str("node [fillcolor=lightblue, style=filled, color=none]\n");
        for i in self.dep_graph.edges.iter() {
            if associated.contains(i.0) {
                continue;
            }
            if i.1.dependents.is_empty() && !last_rank_set.contains(i.0) {
                dot.push_str(
                    &format!("{:?}", &self.systems.get(*i.0).unwrap().label.clone()
                        .unwrap_or(format!("{:?}", i.0)))
                );
            }
            for k in i.1.dependents.iter() {
                dot.push_str(
                    &format!("{:?} -> {:?}",
                             &self.systems.get(*i.0).unwrap().label.clone().unwrap_or(format!("{:?}", i.0)),
                             &self.systems.get(*k).unwrap().label.clone().unwrap_or(format!("{:?}", k)))
                );
            }
        }
        dot.push_str("node [shape=box, style=\"rounded, dashed\", fillcolor=grey, color=grey]\n");
        dot.push_str("edge [color=lightblue, style=dashed, penwidth=2, weight=1];\n");
        for i in self.dep_graph.edges.iter() {
            if associated.contains(i.0) {
                for k in i.1.dependents.iter() {
                    dot.push_str(
                        &format!("{:?} -> {:?}\n",
                                 &self.systems.get(*i.0).unwrap().label.clone().unwrap_or(format!("{:?}", i.0)),
                                 &self.systems.get(*k).unwrap().label.clone().unwrap_or(format!("{:?}", k)))
                    );
                }
                continue;
            }
            dot.push_str("{rank=same;\n");
            dot.push_str(&format!("{:?}; ",&self.systems.get(*i.0).unwrap().label.clone().unwrap_or(format!("{:?}", i.0))));
            for k in i.1.associates.iter() {
                associated.insert(k);
                dot.push_str(
                    &format!("{:?}; ", &self.systems.get(*k).unwrap().label.clone().unwrap_or(format!("{:?}", k)))
                );
                if self.dep_graph.edges.get(k).unwrap().dependents.is_empty() {
                    dot.push_str(
                        &format!("{:?} -> {:?} [style=invis, weight=0.25]\n",
                                 &self.systems.get(*i.0).unwrap().label.clone().unwrap_or(format!("{:?}", i.0)),
                                 &self.systems.get(*k).unwrap().label.clone().unwrap_or(format!("{:?}", k)))
                    );
                } else {
                    dot.push_str(
                        &format!("{:?} -> {:?} [style=invis, weight=0.75]\n",
                                 &self.systems.get(*i.0).unwrap().label.clone().unwrap_or(format!("{:?}", i.0)),
                                 &self.systems.get(*k).unwrap().label.clone().unwrap_or(format!("{:?}", k)))
                    );
                }

            }
            dot.push_str("}\n");
        }
        dot.push_str("}\n");
        dot
    }
}