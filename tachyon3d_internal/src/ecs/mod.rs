use std::any::{Any, TypeId};
use std::cmp::{max, PartialEq};
use std::collections::HashMap;
use std::fmt::Debug;
use std::num::{NonZeroU32, ParseIntError};
use std::ops::BitOrAssign;
use std::slice::IterMut;
use std::sync::atomic::{AtomicU32, Ordering};
use fxhash::FxHashMap;
use tachyon3d_internal::systems::variadics::DestructureTuple;
use crate::app::AppT3D;on 3d
use crate::app::plugin::Installation;
use log::{info, warn, error};
// How many bits we want for the generation, this is a hard limit to allow for some memory optimizations
const GEN_BITS: u8 = 32;
const BITS_PER_SET: u8 = 64;
const BITSETS: u32 = match option_env!("BITSETS") {

    Some(val) => match usize::from_str_radix(val, 10) {
        Ok(sets) => {
            sets as u32
        }
        Err(_) => {
            panic!("* [PANIC]: Invalid 'BITSETS' (env var) input");
        }
    },
    None => {
        if false {
            (512 / BITS_PER_SET as u32)
        } else {
            1
        }
    }
};


// NOTE:
// u8/i8/bool - 1 byte
// u16/i16 - 2 bytes
// u32/f32/i32 - 4 byte
// u64/f64/i64 - 8 bytes

// Get 1s for all slots that gen_bits exists and 0s for all slots that index exists
// Masking is applied via an & operation, where only bits that are 1 survive,
// this helps filter out the index

pub struct ECSPlugin;
#[derive(Copy, Clone)]
#[repr(transparent)]
#[derive(Debug)]
pub struct EntityKey {
    pub key: u64
}
#[derive(Copy, Clone)]
#[derive(PartialEq)]
struct ComponentId(u32);
#[derive(Debug)]
struct Bitset([u64; BITSETS as usize]);
#[derive(Copy, Clone, Default)]
#[derive(PartialEq)]
struct EntityDenseIndex(u32);
impl EntityDenseIndex {
    fn idx(&self) -> usize {
        self.0 as usize
    }
}
struct EntityId(u32);

impl Bitset {
    fn new() -> Bitset {
        Bitset([0; BITSETS as usize])
    }
    fn contains(&self, bitset: &Bitset) -> bool {
        // container & requirer == requirer
        // 1111 & 0110 == 0110
        self.0.iter().zip(bitset.0.iter())
            .all(|(c,r)| c & r == *r)
    }
    fn push_one_by_offset(&mut self, offset: u32) {
        let offset_chunk = offset / BITS_PER_SET as u32;
        self.0[offset_chunk as usize] |= 1u64 << (offset % BITS_PER_SET as u32);
    }
}
struct Entity {
    key: EntityKey,
    archetype: u32,
    row: u32,
}


#[derive(Default)]
struct EntityRegistry {
    reusable: u32,
    partition_point: EntityDenseIndex,
    // DENSE
    store: Vec<Entity>, // u64
    // SPARSE
    mappings: Vec<EntityDenseIndex>, // u32
}

impl EntityRegistry {
    fn get_entity(&self, idx: EntityDenseIndex) -> Option<&Entity> {
        self.store.get(idx.idx())
    }

    fn get_mut_entity(&mut self, idx: EntityDenseIndex) -> Option<&mut Entity> {
        self.store.get_mut(idx.idx())
    }

    fn index_entity_ref(&self, idx: EntityDenseIndex) -> &Entity {
        &self.store[idx.idx()]
    }
    fn index_entity_mut(&mut self, idx: EntityDenseIndex) -> &mut Entity {
        &mut self.store[idx.idx()]
    }
}

impl Entity {
    fn new(id: u64, generation: u64) -> Self {
        Entity {
            key: EntityKey::new(id, generation),
            archetype: u32::MAX,
            row: u32::MAX,
        } 
    }

    fn from(entity: EntityKey) -> Self {
        Entity {
            key: entity,
            archetype: u32::MAX,
            row: u32::MAX,
        }
    }
}
#[derive(Default)]
struct ComponentRegistry {
    counter: AtomicU32,
    ids: FxHashMap<TypeId, ComponentId>,
    // Will get rid of soon
    vtables: Vec<ComponentVTable>,
}

struct ComponentVTable {
    swap_remove: fn(&mut Box<Column>, u32)
}

impl ComponentVTable {
    fn swap_remove(&self, col: &mut Box<Column>, row: u32) {
        (self.swap_remove)(col, row);
    }
}

#[derive(Default)]
struct ArchetypeRegistry {
    bitsets: Vec<Bitset>,
    internal: Vec<Archetype>,
}

pub struct World {
    entities: EntityRegistry,
    components: ComponentRegistry,
    archetypes: ArchetypeRegistry
}


trait Component {}


// impl EntityLocation {
//     fn new() -> Self {
//         EntityLocation {
//             archetype: u32::MAX,
//             row: u32::MAX,
//         }
//     }
// }

impl EntityRegistry {

    fn insert(&mut self, sparse_loc: EntityDenseIndex, dense_loc: EntityDenseIndex) {
        if let Some(ptr) = self.mappings.get_mut(sparse_loc.idx()) {
            // Set the dense location
            *ptr = dense_loc;
        } else {
            // Add a new location if the entities exceed the initial capacity
            self.mappings.push(dense_loc);
        }
    }
}
impl Installation for ECSPlugin {
    fn install_plugin(self, app: &mut AppT3D)
    where
        Self: Sized,
    {
        info!["Installing ECS"];
        app.install(World::new(100));
    }
}


impl Installation for World {}
#[derive(Debug)]
pub enum ECSError {
    EntityNotFound,
    OutOfBounds
}

impl PartialEq for EntityKey {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

type Column = dyn Any;
struct Archetype {
    entities: Vec<EntityId>,
    columns: Vec<Box<Column>>,
    component_map: Vec<ComponentId>
}

impl Archetype {
    fn new() -> Self {
        Archetype {
            entities: Vec::new(),
            columns: Default::default(),
            component_map: Vec::new(),
        }
    }
}


impl<C: Component + 'static> DestructureTuple<C, (&mut Archetype, &mut FxHashMap<TypeId, ComponentId>), (&mut FxHashMap<TypeId, ComponentId>, &mut Bitset, &mut AtomicU32, &mut Vec<ComponentVTable>, &mut bool)> for C {
    fn iterate(&self, entry: &mut (&mut FxHashMap<TypeId, ComponentId>, &mut Bitset, &mut AtomicU32, &mut Vec<ComponentVTable>, &mut bool)) {
        let id = entry.0.entry(TypeId::of::<C>()).or_insert_with(||
            {
                *entry.4 = true;
                entry.3.push(ComponentVTable {
                    swap_remove: |col: &mut Box<Column>, row: u32| {
                        let handle = col.downcast_mut::<Vec<Self>>().unwrap();
                        if handle.len() > 1 {
                            handle.swap_remove(row as usize);
                        } else {
                            handle.pop();
                        }

                    },
                });
                ComponentId(entry.2.fetch_add(1, Ordering::Relaxed))
            }
        );
        entry.1.push_one_by_offset(id.0);
    }
    fn destructure(self, entry: &mut (&mut Archetype, &mut FxHashMap<TypeId, ComponentId>)) -> () {
        if let Some(bit_idx) = entry.1.get(&TypeId::of::<C>()) {
            for (local_idx, col_idx) in entry.0.component_map.iter().enumerate() {
                if col_idx == bit_idx {
                    entry.0.columns[local_idx].downcast_mut::<Vec<Self>>().expect("DWF").push(self);
                    return;
                }
            }
            entry.0.columns.push(Box::new(Vec::from([self])));
            entry.0.component_map.push(*bit_idx);
        }
    }
}


impl PartialEq for Bitset {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl World {
    pub fn new(capacity: usize) -> Self {
        World {
            entities: Default::default(),
            archetypes: Default::default(),
            components: Default::default(),
        }
    }
    pub fn spawn(&mut self) -> EntityKey {
        let entity_key;
        if self.entities.reusable == 0 {
            let dense_loc = self.entities.store.len() as u32;
            // The sparse index is the dense index
            self.entities.insert(EntityDenseIndex(dense_loc), EntityDenseIndex(dense_loc));
            // Send the new entity
            entity_key = EntityKey::new(dense_loc as u64, 0u64);
            self.entities.store.push(Entity::from(entity_key));
            //self.entity_locations.push(EntityLocation::new());
        } else {
            entity_key = self.entities.store[self.entities.partition_point.idx()].key;
            //self.entity_locations.push(EntityLocation::new());
            self.entities.reusable -= 1;
        }
        self.entities.partition_point.0 += 1;
        entity_key
    }

    pub fn despawn(&mut self, entity_key: EntityKey) -> Result<(), ECSError> {
        let dense_loc = self.entities.mappings[entity_key.id()];
        // Test if the entity being accessed is the same in the list, if not its stale

        if let Some(entity) = self.entities.get_mut_entity(dense_loc) {
            if entity_key != self.entities.index_entity_ref(dense_loc).key {
                return Err(ECSError::EntityNotFound)
            }
            // done for every deallocation
            self.entities.partition_point.0 -= 1;
            self.entities.reusable += 1;
            entity.key.increment();
            // Get the entity location pointer
            // let entity_location = if self.entities.store.len() > 1 {
            //     let location = self.entities.internal[entity.key.id()] as usize;
            //     self.entity_locations.swap_remove(location)
            //     // Now the last element will be in place of the current entity.id() element,
            // } else {
            //     self.entity_locations.pop().unwrap()
            // };
            // Send the entity into the graveyard and adjust indices
            // This part officially removes it out of the world
            // But its archetype data still exists
            if dense_loc != self.entities.partition_point {
                // Get the last alive entity
                let partition_entity = self.entities.get_entity(self.entities.partition_point).unwrap().key.id();
                // Update the indirection map so the id() index points to the new entity location
                self.partition_point.internal.swap(entity.id(), partition_entity);
                // Swaps it into the graveyard, partition index is already updated
                self.entities.swap(dense_loc as usize, (self.partition_point) as usize);
            }
            // From here we need to do the following steps
            // Check if the entity is in archetype
            // Deallocate the entity from the archetype
            // Deallocate the archetype if its the lat entity in it
            // Juggle indices around after all the swap removes
            if entity_location.archetype != u32::MAX {
                // Now we need to get a handle to that archetype so we can do our swapping operations
                let archetype = &mut self.archetypes[entity_location.archetype as usize];
                if archetype.entities.len() == 1 {
                    // In the case that this is the last entity in the archetype, we can just reusable the whole thing
                    // The bitsets are the indexing list for the archetypes so we adjust that too
                    if entity_location.archetype as usize == (self.archetypes.len() - 1) {
                        // If this is the end archetype we can avoid alot of work and just pop it off
                        self.archetypes.pop();
                        self.bitsets.pop();
                    } else {
                        // BEFORE that though... (in this case)
                        // There is another layer of indexing we have to do here, when swap removing
                        // the archetype we need to adjust all entities that point to that archetype
                        // We do it before to avoid having to do extra work rather than after
                        for entity_id in self.archetypes.last().unwrap().entities.iter() {
                            // Its actual dense location (which is what entity location mirrors)
                            // is dependent on the entity_pointers indirection map which allows for O(1) lookups
                            let location = self.entity_pointers.internal[*entity_id as usize] as usize;
                            // Set the archetype for those each entity to be the deleted archetype's index
                            self.entity_locations[location].archetype = entity_location.archetype;
                        }
                        self.archetypes.swap_remove(entity_location.archetype as usize);
                        self.bitsets.swap_remove(entity_location.archetype as usize);
                    }
                } else {
                    // Next we perform a swap and remove operation on all its columns
                    for (idx, column) in archetype.columns.iter_mut().enumerate() {
                        // The component map contains the ids of each component, which I can use to index into the
                        // vtable that I build earlier on that defines operations to be done on the component
                        // formed while destructuring (that's the only time we have the type information)
                        // We pass in the column to swap and pop along with what index we want to delete
                        self.component_vtables[archetype.component_map[idx].0 as usize]
                            .swap_remove(column, entity_location.row);
                    }
                    // The one caveat of this is that we now need to update the swapped entity location
                    // which is pointing to the wrong row right now
                    // We get the entity that was swapped with via the field here and update it
                    // HOWEVER... we only swap if the entity isnt already the last one
                    if *archetype.entities.last().unwrap() as usize != entity.id() {
                        let last_entity_location = self.entity_pointers.internal[*archetype.entities.last().unwrap() as usize];
                        self.entity_locations[last_entity_location as usize].row = entity_location.row;
                        // Now we swap remove the entity within the archetype
                        archetype.entities.swap_remove(entity_location.row as usize);
                    } else {
                        archetype.entities.pop();
                    }
                }
            }

            // Everything went well and no errors
            return Ok(())
        }
        Err(ECSError::EntityNotFound)
    }

    pub fn construct_bitset(&mut self, components: &Vec<TypeId>) -> Bitset {
        let mut bitset = Bitset::new();
        for type_id in components {
            let id = self.component_ids.entry(*type_id)
                .or_insert_with(|| // If the hashmap doesnt contain the component insert it with this id
                    ComponentId(self.component_counter.fetch_add(1, Ordering::Relaxed))
                );
            bitset.push_one_by_offset(id.0);
        }
        bitset
    }

    pub fn to_bitset(&self, components: &Vec<TypeId>) -> Bitset {
        let mut bitset = Bitset::new();
        for type_id in components {
            bitset.push_one_by_offset(self.component_ids.get(&type_id).unwrap().0);
        }
        bitset
    }

    pub fn add_components<C>(&mut self, entity: Entity, components: impl for <'w> DestructureTuple<C, (&'w mut Archetype, &'w mut FxHashMap<TypeId, ComponentId>), (&'w mut FxHashMap<TypeId, ComponentId>, &'w mut Bitset, &'w mut AtomicU32, &'w mut Vec<ComponentVTable>, &'w mut bool)>) {
        let mut bitset = Bitset::new();
        let mut new = false;
        components.iterate(&mut (&mut self.component_ids, &mut bitset, &mut self.component_counter, &mut self.component_vtables, &mut new));

        let dense_loc = self.entity_pointers.internal[entity.id() as usize] as usize;
        for (idx, archetype_bitset) in self.bitsets.iter().enumerate() {
            if *archetype_bitset == bitset {

                self.entity_locations[dense_loc].archetype = idx as u32;
                self.entity_locations[dense_loc].row = self.archetypes[idx].entities.len() as u32;
                self.archetypes[idx].entities.push(entity.id() as u32);
                components.destructure(&mut (&mut self.archetypes[idx], &mut self.component_ids));
                return;
            }
        }
        let mut archetype = Archetype::new();
        self.entity_locations[dense_loc].archetype = self.archetypes.len() as u32;
        self.entity_locations[dense_loc].row = 0;
        archetype.entities.push(entity.id() as u32);

        components.destructure(&mut (&mut archetype, &mut self.component_ids));
        self.bitsets.push(bitset);
        self.archetypes.push(archetype);
    }

    pub fn query<A: Component + 'static>(&mut self) -> Vec<&mut A> {
        let bitset = self.to_bitset(&vec![TypeId::of::<A>()]);
        let mut query = Vec::new();
        let component_id = self.component_ids.get(&TypeId::of::<A>()).unwrap();
        for (arch_idx, i) in self.bitsets.iter().enumerate() {
            if i.contains(&bitset) {
                let mut matching = Vec::new();
                for (column_idx, component_idx_to_column_idx) in self.archetypes[arch_idx].component_map.iter().enumerate() {
                    if component_idx_to_column_idx == component_id {
                        matching.push(column_idx);
                    }
                }
                for column_idx in matching {
                    query.push(&raw mut self.archetypes[arch_idx].columns[column_idx]);
                }
            }
        }
        let mut result = Vec::new();
        unsafe {
            for i in query {
                result.extend(i.as_mut().unwrap().downcast_mut::<Vec<A>>().unwrap());
            }
        }

        result
    }
}


impl EntityKey {
    fn new(id: u64, generation: u64) -> Self {
        EntityKey { key: (id << GEN_BITS) | generation }
    }
    fn id(&self) -> usize {
        (self.key >> GEN_BITS) as usize
    }
    fn generation(&self) -> usize {
        (self.key as u32) as usize
    }
    fn increment(mut self) -> Self {
        self.key = (self.key & 0xFFFF_FFFF_0000_0000) | ((self.key as u32).wrapping_add(1) as u64);
        self
    }
}


mod tests {
    use log::info;
    use tachyon3d_internal::ecs::Component;
    use crate::ecs::World;
    impl Component for HeadHealth {}
    impl Component for TorsoHealth {}
    impl Component for RightArmHealth {}
    impl Component for RightLegHealth {}
    impl Component for LeftArmHealth {}
    impl Component for LeftLegHealth {}
    #[derive(Debug)]
    struct HeadHealth(u32);
    struct TorsoHealth(u32);
    struct RightArmHealth(u32);
    struct RightLegHealth(u32);
    struct LeftArmHealth(u32);
    struct LeftLegHealth(u32);



    // MY TESTS (in depth usage)
    #[test]
    fn test() {
        let _ = env_logger::builder().is_test(true).try_init();
        info!["Installing ECS"];
        let mut s = World::new(1);
        // let handle1 = s.spawn();
        // let handle2 = s.spawn();
        // let handle3 = s.spawn();
        // s.despawn(handle1).unwrap();
        // let handle1 = s.spawn();
        // s.despawn(handle1).unwrap();
        // let handle1 = s.spawn();
        // s.despawn(handle1).unwrap();
        // let handle1 = s.spawn();
        //
        //
        // //let handle4 = s.spawn();
        // s.despawn(handle1).expect("Error");
        // let handle = s.spawn();
        // s.despawn(handle).expect("Error");
        // let handle = s.spawn();
        // s.despawn(handle).expect("Error");
        // s.despawn(handle2).expect("Error");
        // s.despawn(handle3).expect("Error");
        let person = s.spawn();
        let person2 = s.spawn();
        let person3 = s.spawn();

        s
            .add_components(person, (
                HeadHealth(100),
            ));
        s
            .add_components(person2, (
                HeadHealth(100),
            ));
        s.add_components(person3, (
                HeadHealth(100),
            ));


        // dbg![&s.archetypes.len()];
        // dbg![&s.archetypes[0].entities];
        let mut mx = s.query::<HeadHealth>();
        for i in mx.iter_mut() {
            i.0 -= i.0 / 2;
        }
        s.despawn(person).expect("TODO: panic message");
        s.despawn(person3).expect("TODO: panic message");
        s.despawn(person2).expect("TODO: panic message");

        let person3 = s.spawn();
        s
            .add_components(person3, (
                HeadHealth(100),
            ));
        let mut mx = s.query::<HeadHealth>();

        for i in mx.iter_mut() {
            dbg![i];
        }

        dbg![&s.archetypes.len()];
        // dbg![&s.archetypes[0].data.len()];
        //dbg![&s.archetypes[0].entities];
        // for i in s.archetypes[0].data.iter_mut() {
        //     dbg![1];
        //     let s = i.downcast_mut::<Health>().unwrap();
        //     s.0.lessen();
        //     s.1.increase();
        // }
    }
    #[test]
    fn test_entity_spawn_delete() {
        info!["Installing ECS"];
        //eprintln!["* [INFO]: Loading WorldPlugin"];
        let mut world = World::new(2);
        let e1 = world.spawn();
        let e2 = world.spawn();
        // Spawning
        assert_ne!(e1.id(), e2.id());

        // EntityKey destruction and error return on stale handle
        assert!(world.despawn(e1).is_ok());
        assert!(world.despawn(e1).is_err());

        // Old entity reuse
        let e3 = world.spawn();
        assert_eq!(e1.id(), e3.id());
        assert_eq!(e3.generation(), 1);
        let a = world.spawn();
        let b = world.spawn();
        world.spawn();
    }


    // AI GENERATED SANITY CHECKS
    #[test]
    fn test_despawn_middle_archetype() {
        let _ = env_logger::builder().is_test(true).try_init();

        let mut s = World::new(4);

        // Three entities, each in its OWN archetype (distinct single-component shapes),
        // so each despawn reusables a whole archetype rather than just a row.
        let e_a = s.spawn(); // archetype 0
        let e_b = s.spawn(); // archetype 1 <- this is the one we'll despawn
        let e_c = s.spawn(); // archetype 2 (last)

        s.add_components(e_a, (HeadHealth(10),));
        s.add_components(e_b, (TorsoHealth(20),));
        s.add_components(e_c, (RightArmHealth(30),));

        assert_eq!(s.archetypes.len(), 3);

        // Despawn the MIDDLE archetype's only entity — not the last archetype.
        // This should hit the "reusable whole archetype, not last -> swap with last, relabel" branch.
        s.despawn(e_b).expect("despawn failed");

        assert_eq!(s.archetypes.len(), 2, "middle archetype should be reusabled and removed");

        // e_a's archetype (0) should be untouched.
        let mut head = s.query::<HeadHealth>();
        assert_eq!(head.len(), 1);
        assert_eq!(head[0].0, 10);

        // e_c's data should have survived the swap-into-reusabled-slot and still be reachable/correct.
        let mut arm = s.query::<RightArmHealth>();
        assert_eq!(arm.len(), 1);
        assert_eq!(arm[0].0, 30);

        // e_c's EntityLocation.archetype must have been correctly relabeled to its NEW index (1),
        // since it got swapped from index 2 into the reusabled slot at index 1.
        let e_c_dense = s.entity_pointers.internal[e_c.id()];
        let e_c_loc = &s.entity_locations[e_c_dense as usize];
        assert_eq!(e_c_loc.archetype, 1, "e_c should now point at the archetype that was swapped into the reusabled slot");
        assert_eq!(e_c_loc.row, 0);

        // Bitsets must have moved in lockstep with archetypes, or this query would silently
        // match the wrong archetype's data.
        assert!(s.bitsets[1].contains(&s.to_bitset(&vec![std::any::TypeId::of::<RightArmHealth>()])));

        // Sanity: e_b itself should no longer resolve to anything live.
        assert!(s.despawn(e_b).is_err(), "e_b should already be despawned");

        // Confirm the reusabled-and-reused archetype slot still works correctly for NEW insertions —
        // add a second entity with RightArmHealth and make sure it lands in the same (now index-1) archetype.
        let e_d = s.spawn();
        dbg![s.archetypes.len()];
        s.add_components(e_d, (RightArmHealth(99),));
        assert_eq!(s.archetypes.len(), 2, "should reuse archetype 1, not create a new one");
        let mut arm2 = s.query::<RightArmHealth>();
        assert_eq!(arm2.len(), 2);
    }

    #[test]
    fn test_despawn_shared_archetype_rows() {
        let _ = env_logger::builder().is_test(true).try_init();

        let mut s = World::new(4);

        // Four entities, ALL sharing the same component shape -> one shared archetype, 4 rows.
        let e0 = s.spawn();
        let e1 = s.spawn();
        let e2 = s.spawn();
        let e3 = s.spawn();

        s.add_components(e0, (HeadHealth(10),));
        s.add_components(e1, (HeadHealth(11),));
        s.add_components(e2, (HeadHealth(12),));
        s.add_components(e3, (HeadHealth(13),));

        assert_eq!(s.archetypes.len(), 1, "all four should share one archetype");
        assert_eq!(s.archetypes[0].entities.len(), 4);

        // --- Despawn ROW 0 specifically (not last, not "the middle one" from the earlier test) ---
        s.despawn(e0).expect("despawn e0 failed");
        assert_eq!(s.archetypes.len(), 1, "archetype should survive, 3 entities still in it");
        assert_eq!(s.archetypes[0].entities.len(), 3);

        {
            let mut head = s.query::<HeadHealth>();
            let mut vals: Vec<u32> = head.iter().map(|h| h.0).collect();
            vals.sort();
            assert_eq!(vals, vec![11, 12, 13], "e0's value must be gone, other three intact");
        }

        // Confirm e0 is genuinely dead and nothing else got corrupted by the row-0 swap_remove
        assert!(s.despawn(e0).is_err());

        // --- Despawn the entity that got swapped into row 0 (whichever of e1/e2/e3 that is) ---
        // Row 0 after the above swap_remove now holds whichever entity was previously LAST (e3),
        // per standard swap_remove semantics. Despawn it again to make sure the fixup chain holds
        // across repeated row-0 removals, not just a single one.
        s.despawn(e3).expect("despawn e3 failed");
        assert_eq!(s.archetypes.len(), 1);
        assert_eq!(s.archetypes[0].entities.len(), 2);

        {
            let mut head = s.query::<HeadHealth>();
            let mut vals: Vec<u32> = head.iter().map(|h| h.0).collect();
            vals.sort();
            assert_eq!(vals, vec![11, 12]);
        }
    }
}