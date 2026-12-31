use std::any::{Any, TypeId};
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;
use std::sync::atomic::AtomicU32;
use std::thread::{JoinHandle, ScopedJoinHandle};
use fxhash::FxHashMap;
use tachyon3d_internal::app::plugin::Installation;
use tachyon3d_internal::systems::variadics::DestructureTuple;
use crate::{Resource, ResourceHandler};
pub use crate::app::plugin::{Plugin, RunAsOwned};
use crate::app::plugin::AppPluginAccess;
use crate::schedule::executors::Executor;
use crate::schedule::{Schedule, ScheduleHandler};
use crate::systems::variadics::{ScheduleBuilder};

pub mod plugin;

pub struct AppT3D {
    // Stable
    pub schedules: ScheduleHandler,
    pub resources: ResourceHandler,
}



impl AppT3D {
    pub fn new() -> Self {
        Self {
            schedules: ScheduleHandler {
                internal: FxHashMap::default(),
            },
            resources: ResourceHandler::new(),
        }
    }
    pub fn run<T: 'static>(&mut self, label: T) -> &mut Self {
        self.schedules.internal.get_mut(&label.type_id()).unwrap().run(&mut self.resources);
        self
    }
    // Not really a full 'ecs' system and not sure if i want to go with an integrated ecs
    // HRTB allows a local lifetime to be created for the borrow so its not tied to app itself
    pub fn add_systems<T: 'static, U>(&mut self, schedule: T, systems: impl for <'a> DestructureTuple<U, ScheduleBuilder<'a>, ()>) -> &mut Self {
        let scheduler = self.schedules.internal.get_mut(&schedule.type_id()).expect("No scheduler exists");
        // adding a system means we need to invalidate the cache
        scheduler.add_systems(systems);
        self
    }
    pub fn add_schedule<T: 'static>(&mut self, label: T, executor: Executor) -> &mut Self {
        self.schedules.internal.insert(label.type_id(), Schedule::new(Some(executor)));
        self
    }

    // External functionality just like how bevy does it
    pub fn add_plugins<P: Plugin>(&mut self, plugin: P) -> &mut Self {
        // We wrap it to restrict plugins from things they don't need
        // Installations are not restricted and are given full access
        plugin.build(&mut AppPluginAccess {
            inner: self,
        });
        self
    }
    pub fn install<I: Installation>(&mut self, installation: I) -> &mut Self {
        installation.install_plugin(self);
        self
    }
    // Convenience method
    pub fn add_resource<T: Any + Send + Sync>(&mut self, resource: T) -> &mut Self {
        self.resources.insert(resource);
        self
    }
    // Kind of a convenience method
    pub fn run_owned<R: RunAsOwned + Any>(mut self) {
        self.resources.remove::<R>().unwrap().runtime(self);
    }
}



