use std::any::{Any, TypeId};
use crate::app::AppT3D;
use crate::schedule::Schedule;
use crate::systems::variadics::{DestructureTuple, ScheduleBuilder};

pub trait RunAsOwned {
    fn runtime(self, app: AppT3D);
}

// This
// AppPluginAccess<'lifetime of the inner borrow>
pub struct AppPluginAccess<'a> {
        pub(crate) inner: &'a mut AppT3D
}

// Lifetime can be elided since all methods return &mut self and already match its lifetime
impl AppPluginAccess<'_> {
    // Adding
    pub fn add_systems<T: 'static, U>(&mut self, schedule: T, systems: impl for <'a> DestructureTuple<U, ScheduleBuilder<'a>, ()>) -> &mut Self {
        self.inner.add_systems(schedule, systems);
        self
    }
    pub fn add_resource<T: Any + Send + Sync>(&mut self, resource: T) -> &mut Self {
        self.inner.add_resource(resource);
        self
    }
    pub fn add_plugins<P: Plugin>(&mut self, plugin: P) -> &mut Self {
        self.inner.add_plugins(plugin);
        self
    }
    
    // Getting
    pub fn get_res_mut<T: Any + Send + Sync>(&mut self) -> Option<&mut T> {
        self.inner.resources.get_mut::<T>()
    }
    pub fn get_res<T: Any + Send + Sync>(&self) -> Option<&T> {
        self.inner.resources.get::<T>()
    }
}
pub trait Plugin where Self: 'static {
    fn build(self, app: &mut AppPluginAccess) where Self: Sized {
        app.inner.resources.insert(self);
    }
}

// Installations have more options with how they can be built,
// however other than that they are the exact same, but are the preferred method for external
// modifications, plugins can be converted to installations very easily by changing the trait impl
pub trait Installation where Self: 'static {
    fn build(self, app: &mut AppT3D) -> Self where Self: Sized {
        self
    }
    fn build_ref(&mut self, app: &mut AppT3D) where Self: Sized {}
    fn install_plugin(self, app: &mut AppT3D) where Self: Sized {
        let mut installation = self.build(app);
        installation.build_ref(app);
        app.resources.insert(installation);
    }
}

