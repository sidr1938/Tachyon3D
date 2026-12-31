
pub mod macros;

use std::any::{Any, TypeId};
use std::sync::atomic::AtomicU32;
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
            name: std::any::type_name::<F>(),
            access: Vec::new(),
            args: Vec::new(),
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


#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum OwnershipType {
    Ref,
    Mut,
    // This is new, gonna take a look at this
    /// Uses some of what is inside, and lists which parts separately. This is how several queries
    /// share the `World`
    Part,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum AccessKind {
    Resource,
    Component,
}

/// One thing a system uses, and how
#[derive(Copy, Clone, Debug)]
pub struct Access {
    pub ownership: OwnershipType,
    pub kind: AccessKind,
    pub id: TypeId,
    pub name: &'static str,
}

impl Access {
    pub fn new<T: Any>(kind: AccessKind, ownership: OwnershipType) -> Self {
        Access { ownership, kind, id: TypeId::of::<T>(), name: std::any::type_name::<T>() }
    }
    /// Can't both be held at once
    pub fn clashes(&self, other: &Access) -> bool {
        use OwnershipType::{Part, Ref};
        self.id == other.id && self.kind == other.kind
            && !matches!((self.ownership, other.ownership), (Ref, Ref) | (Part, Part))
    }
}

/// Stops anything that would hold two references to the same data, one of them mutable
pub(crate) fn check_access(access: &[Access], name: &str) {
    for (i, a) in access.iter().enumerate() {
        if access[..i].iter().any(|b| a.clashes(b)) {
            panic!("`{name}` uses `{}` twice, and at least one of them is mutable", a.name);
        }
    }
}

// What a system may have as an argument
pub trait Translation {
    /// Add everything this argument touches
    fn access(list: &mut Vec<Access>);
    /// Take one pointer for each `AccessKind::Resource` listed above, in the same order
    ///
    /// # Safety
    /// They must point to those resources, and nothing that clashes may be in use meanwhile
    unsafe fn fetch_data(pointers: &mut std::slice::Iter<'_, SendSyncNonNull>) -> Self;
}

// Runtime function
impl<T: Any + Unwrap + 'static> Translation for &T {
    fn access(list: &mut Vec<Access>) {
        list.push(Access::new::<T::INNER>(AccessKind::Resource, OwnershipType::Ref));
    }
    // Called alot of times, best to inline this
    #[inline(always)]
    unsafe fn fetch_data(pointers: &mut std::slice::Iter<'_, SendSyncNonNull>) -> Self {
        unsafe { pointers.next().expect("Missing argument").non_null.cast::<T>().as_ref() }
    }
}

// Runtime function
impl<T: Any + Unwrap + 'static> Translation for &mut T {
    fn access(list: &mut Vec<Access>) {
        list.push(Access::new::<T::INNER>(AccessKind::Resource, OwnershipType::Mut));
    }
    // Same here
    #[inline(always)]
    unsafe fn fetch_data(pointers: &mut std::slice::Iter<'_, SendSyncNonNull>) -> Self {
        unsafe { pointers.next().expect("Missing argument").non_null.cast::<T>().as_mut() }
    }
}

