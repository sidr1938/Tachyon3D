use std::any::{Any, TypeId};
use std::ptr::NonNull;
use fxhash::FxHashMap;
use crate::systems::entry::SendSyncNonNull;
pub mod access;

pub struct ResourceHandler {
    // Private so nobody can swap a box without `version` noticing: schedules that called
    // `cache_inputs` hold pointers into these
    internal: FxHashMap<TypeId, Box<dyn Any>>,
    version: u64,
}

impl ResourceHandler {
    pub fn new() -> Self {
        Self {
            internal: Default::default(),
            // This allows for recaching during runtime
            version: 0,
        }
    }
    // Reviewed - Good
    pub fn insert<T: Any>(&mut self, resource: T) -> &mut Self {
        self.version += 1;
        self.internal.insert(TypeId::of::<T>(), Box::new(resource));
        self
    }
    pub fn get<T: Any>(&self) -> Option<&T> {
        self.get_direct(&TypeId::of::<T>())
            .and_then(|r| r.downcast_ref())
    }
    pub fn get_direct(&self, key: &TypeId) -> Option<&Box<dyn Any>> {
        self.internal.get(key)
    }
    pub fn get_mut<T: Any>(&mut self) -> Option<&mut T> {
        self.internal.get_mut(&TypeId::of::<T>())
            .and_then(|r| r.downcast_mut())
    }
    pub fn get_mut_direct(&mut self, key: &TypeId) -> Option<&mut Box<dyn Any>> {
        // The caller could put another box in its place
        self.version += 1;
        self.internal.get_mut(key)
    }
    pub fn contains_key(&self, key: &TypeId) -> bool {
        self.internal.contains_key(&key)
    }
    pub fn remove<T: Any>(&mut self) -> Option<T> {
        self.remove_direct(&TypeId::of::<T>())
            .and_then(|f| f.downcast::<T>()
                .ok().map(|r| *r))
    }
    pub fn remove_direct(&mut self, key: &TypeId) -> Option<Box<dyn Any>> {
        self.version += 1;
        self.internal.remove(key)
    }
    /// Goes up whenever a resource is added, replaced or removed
    pub fn version(&self) -> u64 {
        self.version
    }
    /// Where a resource lives. Good until the version changes
    pub(crate) fn pointer(&mut self, key: &TypeId) -> Option<SendSyncNonNull> {
        let data: &mut dyn Any = self.internal.get_mut(key)?.as_mut();
        Some(SendSyncNonNull::from(NonNull::from(data).cast::<u8>()))
    }
}


