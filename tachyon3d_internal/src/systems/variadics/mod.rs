
pub mod macros;

use std::any::{Any, TypeId};
use std::ptr::NonNull;
use std::sync::atomic::AtomicU32;
use fxhash::{FxHashMap, FxHashSet};
use crate::resources::access::Unwrap;
use crate::schedule::{Schedule};
use crate::schedule::graph::{NodeConnections, SystemKey};
use crate::systems::entry::{SendSyncNonNull, SystemEntry};

// Switched over to a general destructuring method
// A few optimizations can be made since the code is a bit messed up after the refactor
// but overall the refactor made it alot cleaner and im glad i did it
// This should also be turned into a standalone crate
pub trait DestructureTuple<M, In, Iter> {
    fn iterate(&self, entry: &mut Iter) {}
    fn destructure(self, entry: &mut In);
}

pub struct Sequence<T>(T);
pub trait SystemMethods<T> {
    fn order(self) -> Sequence<Self> where Self: Sized;
}
pub struct ScheduleBuilder<'a> {
    pub last_rank: Vec<SystemKey>,
    pub current_rank: Vec<SystemKey>,
    pub current_trigger_node: Option<SystemKey>,
    pub system_keys: Vec<SystemKey>,
    pub schedule: &'a mut Schedule
}

impl<F: FnMut() + 'static + Send + Sync> DestructureTuple<(), ScheduleBuilder<'_>, ()> for F {
    fn destructure(mut self, entry: &mut ScheduleBuilder<'_>) -> () {
        let key = entry.schedule.systems.insert(SystemEntry {
            label: None,
            system: Box::new(
                move |_: &[SendSyncNonNull]| {
                    self();
                }
            ),
            ptrs: Vec::new(),
            cache: None,
            thread_safe: true,
            dependency_gate: AtomicU32::new(0),
            // Associated nodes and trigger nodes will have the same dependency count
            dependency_count: entry.last_rank.len() as u32,
        });
        // should make a register function for this
        // made it, add to updates
        register_node(entry, key);

    }
}

fn register_node(entry: &mut ScheduleBuilder, key: SystemKey) {
    entry.current_rank.push(key);
    if let Some(current_trigger_node) = entry.current_trigger_node {
        entry.schedule.dep_graph.edges.get_mut(&current_trigger_node).unwrap().associates.push(key);
    } else {
        if entry.schedule.dep_graph.root.is_none() {
            entry.schedule.dep_graph.root = Some(key);
        }
        for i in entry.last_rank.iter() {
            entry.schedule.dep_graph.edges.get_mut(i).unwrap().dependents.push(key);
        }
        entry.current_trigger_node = Some(key)
    }
    entry.schedule.dep_graph.edges.insert(key, NodeConnections::new(vec![], vec![]));
}

impl<'a, A, B: DestructureTuple<A, ScheduleBuilder<'a>, ()>> SystemMethods<A> for B {
    fn order(self) -> Sequence<Self> {
        Sequence::<Self>(self)
    }
}


pub enum OwnershipType {
    Ref,
    Mut,
}

pub trait InnerAccess {
    const OWNERSHIP: (OwnershipType, TypeId);
    fn fetch_data(pointer: NonNull<u8>) -> Self;
}

// Runtime function
impl<T: Any + Unwrap + 'static > InnerAccess for &T {
    const OWNERSHIP: (OwnershipType, TypeId) = (OwnershipType::Ref, TypeId::of::<T::INNER>());
    // Called alot of times, best to inline this
    #[inline(always)]
    fn fetch_data(pointer: NonNull<u8>) -> Self {
        unsafe { return &*(pointer.as_ptr() as *const T) }
    }
}

// Runtime function
impl<T: Any + Unwrap + 'static> InnerAccess for &mut T {
    const OWNERSHIP: (OwnershipType, TypeId) = (OwnershipType::Mut, TypeId::of::<T::INNER>());
    // Same here
    #[inline(always)]
    fn fetch_data(pointer: NonNull<u8>) -> Self {
        unsafe { &mut *(pointer.as_ptr() as *mut T) }
    }
}




