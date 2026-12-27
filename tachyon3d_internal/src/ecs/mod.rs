//! Entities and components, stored by archetype.
//!
//! Every entity with the same set of components lives in the same archetype, which keeps each
//! component in its own column: row 5 of every column belongs to the same entity.
//!
//! ```
//! use tachyon3d_internal::ecs::{Component, World};
//! struct Position(f32);
//! struct Speed(f32);
//! impl Component for Position {}
//! impl Component for Speed {}
//!
//! let mut world = World::new(100);
//! let runner = world.spawn_with((Position(0.0), Speed(2.0)));
//! for (position, speed) in world.query::<(&mut Position, &Speed)>() {
//!     position.0 += speed.0;
//! }
//! assert_eq!(world.get::<Position>(runner).unwrap().0, 2.0);
//! ```
//!
//! Systems take a `Query` as an argument, and `Commands` to spawn and despawn.

use std::any::{Any, TypeId};
use std::cell::UnsafeCell;
use std::sync::Mutex;
use fxhash::FxHashMap;
use log::info;
use crate::Resource;
use crate::app::AppT3D;
use crate::app::plugin::Installation;
use crate::systems::variadics::DestructureTuple;

mod commands;
mod entity;
mod query;
#[cfg(test)]
mod tests;

pub use commands::Commands;
pub use entity::EntityKey;
pub use query::{Query, QueryData, QueryFilter, QueryIter, ReadOnly, With, Without};
use commands::Command;
use entity::{EntityDenseIndex, EntityId, EntityRegistry};

const BITS_PER_SET: u8 = 64;
// How many sets of 64 component types there is room for. Build with BITSETS=2 for 128
const BITSETS: u32 = match option_env!("BITSETS") {
    Some(val) => match u32::from_str_radix(val, 10) {
        Ok(sets) => sets,
        Err(_) => {
            panic!("* [PANIC]: Invalid 'BITSETS' (env var) input");
        }
    },
    None => 1,
};

/// Data that can be attached to an entity. `#[derive(Component)]` writes the impl
pub trait Component: Any + Send + Sync {}

/// One component, or a tuple of them, all different
pub trait Bundle<C>: for<'a> DestructureTuple<C, Sink<'a>, Collector<'a>> {}
impl<C, B: for<'a> DestructureTuple<C, Sink<'a>, Collector<'a>>> Bundle<C> for B {}

pub struct ECSPlugin;
impl Installation for ECSPlugin {
    fn install_plugin(self, app: &mut AppT3D)
    where
        Self: Sized,
    {
        info!["Installing ECS"];
        app.install(World::new(100));
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ECSError {
    EntityNotFound,
    ComponentNotFound,
}

#[derive(Copy, Clone, PartialEq, Debug)]
struct ComponentId(u32);

#[derive(Copy, Clone, PartialEq, Debug)]
struct Bitset([u64; BITSETS as usize]);

impl Bitset {
    fn new() -> Bitset {
        Bitset([0; BITSETS as usize])
    }
    fn contains(&self, id: ComponentId) -> bool {
        self.0[(id.0 / BITS_PER_SET as u32) as usize] & (1u64 << (id.0 % BITS_PER_SET as u32)) != 0
    }
    fn insert(&mut self, id: ComponentId) {
        self.0[(id.0 / BITS_PER_SET as u32) as usize] |= 1u64 << (id.0 % BITS_PER_SET as u32);
    }
    fn remove(&mut self, id: ComponentId) {
        self.0[(id.0 / BITS_PER_SET as u32) as usize] &= !(1u64 << (id.0 % BITS_PER_SET as u32));
    }
}

#[derive(Default)]
struct ComponentRegistry {
    ids: FxHashMap<TypeId, ComponentId>,
}

impl ComponentRegistry {
    fn get<C: Component>(&self) -> Option<ComponentId> {
        self.ids.get(&TypeId::of::<C>()).copied()
    }
    fn get_or_insert<C: Component>(&mut self) -> ComponentId {
        let next = self.ids.len() as u32;
        *self.ids.entry(TypeId::of::<C>()).or_insert_with(|| {
            assert!(next < BITSETS * BITS_PER_SET as u32, "no room for more than {next} component types: build with BITSETS={}", BITSETS + 1);
            ComponentId(next)
        })
    }
}

/// A `Vec<C>` whose type has been forgotten, and what archetypes need to do with one
trait Column: Any + Send + Sync {
    fn swap_remove(&mut self, row: usize);
    /// Move a row to the end of another column of the same type
    fn move_row(&mut self, row: usize, to: &mut dyn Column);
    fn new_empty(&self) -> Box<dyn Column>;
}

/// The cell lets queries over different columns be used at the same time, from different systems
struct Cells<C>(UnsafeCell<Vec<C>>);
// The scheduler, or the borrow of the World, keeps anyone from writing what someone else has
unsafe impl<C: Component> Sync for Cells<C> {}

impl<C: Component> Column for Cells<C> {
    fn swap_remove(&mut self, row: usize) {
        self.0.get_mut().swap_remove(row);
    }
    fn move_row(&mut self, row: usize, to: &mut dyn Column) {
        let value = self.0.get_mut().swap_remove(row);
        column_mut::<C>(to).push(value);
    }
    fn new_empty(&self) -> Box<dyn Column> {
        new_column::<C>()
    }
}

fn new_column<C: Component>() -> Box<dyn Column> {
    Box::new(Cells::<C>(UnsafeCell::new(Vec::new())))
}
fn column_mut<C: Component>(column: &mut dyn Column) -> &mut Vec<C> {
    (column as &mut dyn Any).downcast_mut::<Cells<C>>().expect("column of another type").0.get_mut()
}

struct Archetype {
    entities: Vec<EntityId>,
    columns: Vec<Box<dyn Column>>,
    // Which component each column holds
    component_map: Vec<ComponentId>,
}

impl Archetype {
    fn column(&self, id: ComponentId) -> Option<usize> {
        self.component_map.iter().position(|c| *c == id)
    }
    /// The start of a column
    ///
    /// # Safety
    /// `id` must be the id of `C`, and nobody may be changing the length of the column
    unsafe fn data<C: Component>(&self, id: ComponentId) -> Option<*mut C> {
        let column: &dyn Any = &*self.columns[self.column(id)?];
        let cells = column.downcast_ref::<Cells<C>>().expect("column of another type");
        let data = cells.0.get();
        unsafe {
            // Queries trust these to be the same length
            assert_eq!((&*data).len(), self.entities.len(), "a component panicked while it was being dropped");
            Some((*data).as_ptr().cast_mut())
        }
    }
}

#[derive(Default)]
struct ArchetypeRegistry {
    // Same order as the archetypes. Kept apart so a search only goes through these
    bitsets: Vec<Bitset>,
    internal: Vec<Archetype>,
}

pub struct World {
    entities: EntityRegistry,
    components: ComponentRegistry,
    archetypes: ArchetypeRegistry,
    queue: Mutex<Vec<Command>>,
}

impl Installation for World {}
impl Resource for World {}

/// Finds out which components a bundle has
pub struct Collector<'a> {
    components: &'a mut ComponentRegistry,
    found: Vec<(ComponentId, fn() -> Box<dyn Column>)>,
}

/// Puts a bundle's components where they belong
pub struct Sink<'a> {
    components: &'a ComponentRegistry,
    archetype: &'a mut Archetype,
    /// The row to overwrite where the entity already has the component
    row: usize,
}

impl<C: Component> DestructureTuple<C, Sink<'_>, Collector<'_>> for C {
    fn iterate(&self, entry: &mut Collector<'_>) {
        let id = entry.components.get_or_insert::<C>();
        assert!(entry.found.iter().all(|f| f.0 != id), "`{}` is in the same bundle twice", std::any::type_name::<C>());
        entry.found.push((id, new_column::<C>));
    }
    fn destructure(self, entry: &mut Sink<'_>) {
        let id = entry.components.get::<C>().expect("registered by iterate");
        let at = entry.archetype.column(id).expect("column made by add_components");
        let column = column_mut::<C>(&mut *entry.archetype.columns[at]);
        match column.get_mut(entry.row) {
            Some(old) => *old = self,
            None => column.push(self),
        }
    }
}

impl World {
    pub fn new(capacity: usize) -> Self {
        World {
            entities: EntityRegistry::with_capacity(capacity),
            archetypes: Default::default(),
            components: Default::default(),
            queue: Default::default(),
        }
    }

    /// How many entities are alive
    pub fn len(&self) -> usize {
        self.entities.partition_point.idx()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn is_alive(&self, entity: EntityKey) -> bool {
        self.entities.locate(entity).is_some()
    }

    /// A new entity with nothing attached
    pub fn spawn(&mut self) -> EntityKey {
        self.entities.spawn()
    }
    pub fn spawn_with<C>(&mut self, components: impl Bundle<C>) -> EntityKey {
        let entity = self.spawn();
        self.add_components(entity, components).expect("just spawned");
        entity
    }

    pub fn despawn(&mut self, entity: EntityKey) -> Result<(), ECSError> {
        // A key of something that has already gone is stale, even if its id is in use again
        let dense_loc = self.entities.locate(entity).ok_or(ECSError::EntityNotFound)?;
        let (archetype, row) = self.entities.store[dense_loc.idx()].location();
        // Out of the living first, so nothing can reach it even if dropping a component panics
        self.entities.bury(dense_loc);
        if archetype != u32::MAX {
            let from = &mut self.archetypes.internal[archetype as usize];
            for column in from.columns.iter_mut() {
                column.swap_remove(row as usize);
            }
            self.close_row(archetype, row);
        }
        Ok(())
    }

    /// Attach components. Ones it already has are replaced, the rest it keeps
    pub fn add_components<C>(&mut self, entity: EntityKey, components: impl Bundle<C>) -> Result<(), ECSError> {
        let dense_loc = self.entities.locate(entity).ok_or(ECSError::EntityNotFound)?;
        let mut collector = Collector { components: &mut self.components, found: Vec::new() };
        components.iterate(&mut collector);
        let new = collector.found;

        let (from, row) = self.entities.store[dense_loc.idx()].location();
        let mut bitset = if from == u32::MAX { Bitset::new() } else { self.archetypes.bitsets[from as usize] };
        for (id, _) in &new {
            bitset.insert(*id);
        }
        let to = self.move_entity(dense_loc, bitset, &new);
        // Moving to another archetype puts it in a new last row. Otherwise it is where it was
        let row = if to == from { row } else { self.entities.store[dense_loc.idx()].row };
        components.destructure(&mut Sink {
            components: &self.components, archetype: &mut self.archetypes.internal[to as usize], row: row as usize,
        });
        if from != u32::MAX && from != to {
            self.drop_if_empty(from);
        }
        Ok(())
    }

    /// Take a component off an entity and get it back
    pub fn remove_component<C: Component>(&mut self, entity: EntityKey) -> Result<C, ECSError> {
        let dense_loc = self.entities.locate(entity).ok_or(ECSError::EntityNotFound)?;
        let id = self.components.get::<C>().ok_or(ECSError::ComponentNotFound)?;
        let (from, row) = self.entities.store[dense_loc.idx()].location();
        if from == u32::MAX || !self.archetypes.bitsets[from as usize].contains(id) {
            return Err(ECSError::ComponentNotFound);
        }
        let archetype = &mut self.archetypes.internal[from as usize];
        let at = archetype.column(id).unwrap();
        let removed = column_mut::<C>(&mut *archetype.columns[at]).swap_remove(row as usize);
        let mut bitset = self.archetypes.bitsets[from as usize];
        bitset.remove(id);
        self.move_entity(dense_loc, bitset, &[]);
        self.drop_if_empty(from);
        Ok(removed)
    }

    pub fn has<C: Component>(&self, entity: EntityKey) -> bool {
        self.get::<C>(entity).is_some()
    }
    pub fn get<C: Component>(&self, entity: EntityKey) -> Option<&C> {
        // Holding &self means nobody has a mutable query
        unsafe { query::get::<&C, ()>(self, entity) }
    }
    pub fn get_mut<C: Component>(&mut self, entity: EntityKey) -> Option<&mut C> {
        unsafe { query::get::<&mut C, ()>(self, entity) }
    }

    /// Everything that has all of these. Entities with no components at all are never found:
    /// `query::<(EntityKey, &mut Position, &Speed)>()`
    pub fn query<Q: QueryData>(&mut self) -> Query<'_, Q> {
        self.query_filtered::<Q, ()>()
    }
    /// The same, narrowed down: `query_filtered::<&mut Position, (With<Speed>, Without<Frozen>)>()`
    pub fn query_filtered<Q: QueryData, F: QueryFilter>(&mut self) -> Query<'_, Q, F> {
        query::check::<Q>();
        // Nobody else can use the World while this query has it borrowed
        unsafe { Query::new(self) }
    }
    /// A query that only reads, so several can be used at once
    pub fn read<Q: QueryData + ReadOnly>(&self) -> Query<'_, Q> {
        unsafe { Query::new(self) }
    }

    /// Queue changes to make at the next `apply`
    pub fn commands(&self) -> Commands<'_> {
        Commands::new(self)
    }
    /// Make the queued changes, in the order they were asked for. Schedules do this when they finish
    pub fn apply(&mut self) {
        loop {
            let queue = std::mem::take(self.queue.get_mut().unwrap());
            if queue.is_empty() {
                return;
            }
            for command in queue {
                command(self);
            }
        }
    }

    /// Put an entity in the archetype with exactly these components, bringing along the ones both
    /// have. `new` makes the columns that are missing. Returns the archetype it is now in; its new
    /// components have no value yet, and the old archetype may be left empty
    fn move_entity(&mut self, dense_loc: EntityDenseIndex, bitset: Bitset, new: &[(ComponentId, fn() -> Box<dyn Column>)]) -> u32 {
        let (from, row) = self.entities.store[dense_loc.idx()].location();
        if from != u32::MAX && self.archetypes.bitsets[from as usize] == bitset {
            return from;
        }
        if bitset == Bitset::new() {
            // Nothing left. Same as an entity that was only just spawned
            let entity = &mut self.entities.store[dense_loc.idx()];
            (entity.archetype, entity.row) = (u32::MAX, u32::MAX);
            self.leave_row(from, row);
            return u32::MAX;
        }
        let to = self.archetypes.bitsets.iter().position(|b| *b == bitset).unwrap_or_else(|| {
            let mut archetype = Archetype { entities: Vec::new(), columns: Vec::new(), component_map: Vec::new() };
            if let Some(old) = self.archetypes.internal.get(from as usize) {
                for (id, column) in old.component_map.iter().zip(&old.columns).filter(|(id, _)| bitset.contains(**id)) {
                    archetype.component_map.push(*id);
                    archetype.columns.push(column.new_empty());
                }
            }
            for (id, make) in new {
                if archetype.column(*id).is_none() {
                    archetype.component_map.push(*id);
                    archetype.columns.push(make());
                }
            }
            self.archetypes.bitsets.push(bitset);
            self.archetypes.internal.push(archetype);
            self.archetypes.internal.len() - 1
        });
        if from != u32::MAX {
            let [old, target] = self.archetypes.internal.get_disjoint_mut([from as usize, to]).expect("two archetypes");
            for (id, column) in old.component_map.iter().zip(old.columns.iter_mut()) {
                if let Some(at) = target.column(*id) {
                    column.move_row(row as usize, &mut *target.columns[at]);
                }
                // A removed component's value was taken out before this was called
            }
        }
        let target = &mut self.archetypes.internal[to];
        target.entities.push(EntityId(self.entities.store[dense_loc.idx()].key.id() as u32));
        let entity = &mut self.entities.store[dense_loc.idx()];
        (entity.archetype, entity.row) = (to as u32, target.entities.len() as u32 - 1);
        if from != u32::MAX {
            self.leave_row(from, row);
        }
        to as u32
    }

    /// The columns have closed the gap with their last row, so the entities do too
    fn leave_row(&mut self, archetype: u32, row: u32) {
        let entities = &mut self.archetypes.internal[archetype as usize].entities;
        entities.swap_remove(row as usize);
        if let Some(moved) = entities.get(row as usize) {
            self.entities.by_id(moved).row = row;
        }
    }
    fn close_row(&mut self, archetype: u32, row: u32) {
        self.leave_row(archetype, row);
        self.drop_if_empty(archetype);
    }

    /// Remove an archetype nobody is in. The last one takes its place, so its entities have to be
    /// told their new address
    fn drop_if_empty(&mut self, archetype: u32) {
        if !self.archetypes.internal[archetype as usize].entities.is_empty() {
            return;
        }
        self.archetypes.bitsets.swap_remove(archetype as usize);
        self.archetypes.internal.swap_remove(archetype as usize);
        if let Some(moved) = self.archetypes.internal.get(archetype as usize) {
            for id in &moved.entities {
                self.entities.by_id(id).archetype = archetype;
            }
        }
    }
}
