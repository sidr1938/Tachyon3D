//! Changes to make later.
//!
//! Spawning and despawning move components about, which can't be done while a query is looking at
//! them. A system asks for `Commands` and says what it wants. It happens when the schedule ends.

// Gonna work on hadnwriting this, looks solid though
use crate::ecs::{Bundle, Component, EntityKey, World};
use crate::systems::entry::SendSyncNonNull;
use crate::systems::variadics::{Access, AccessKind, Translation, OwnershipType};

pub(super) type Command = Box<dyn FnOnce(&mut World) + Send>;

#[derive(Copy, Clone)]
pub struct Commands<'w> {
    world: &'w World,
}

impl<'w> Commands<'w> {
    pub(super) fn new(world: &'w World) -> Self {
        Commands { world }
    }
    /// Anything at all, with the whole World to yourself
    pub fn run(&self, command: impl FnOnce(&mut World) + Send + 'static) {
        self.world.queue.lock().unwrap().push(Box::new(command));
    }
    pub fn spawn<C>(&self, components: impl Bundle<C> + Send + 'static) {
        self.run(|world| { world.spawn_with(components); });
    }
    // For these three, an entity that has gone by then is left alone
    pub fn despawn(&self, entity: EntityKey) {
        self.run(move |world| { let _ = world.despawn(entity); });
    }
    pub fn add_components<C>(&self, entity: EntityKey, components: impl Bundle<C> + Send + 'static) {
        self.run(move |world| { let _ = world.add_components(entity, components); });
    }
    pub fn remove_component<C: Component>(&self, entity: EntityKey) {
        self.run(move |world| { let _ = world.remove_component::<C>(entity); });
    }
}

impl Translation for Commands<'static> {
    fn access(list: &mut Vec<Access>) {
        list.push(Access::new::<World>(AccessKind::Resource, OwnershipType::Part));
    }
    unsafe fn fetch_data(pointers: &mut std::slice::Iter<'_, SendSyncNonNull>) -> Self {
        unsafe { Commands::new(pointers.next().expect("Missing argument").non_null.cast::<World>().as_ref()) }
    }
}
