//! Who is alive, and where their components are.

// How many bits we want for the generation, this is a hard limit to allow for some memory optimizations
const GEN_BITS: u8 = 32;

/// Names one entity for good: the id is used again after a despawn, but with a new generation, so
/// an old key never finds the newcomer
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(transparent)]
pub struct EntityKey {
    key: u64,
}

impl EntityKey {
    pub(super) fn new(id: u64, generation: u64) -> Self {
        EntityKey { key: (id << GEN_BITS) | generation }
    }
    pub fn id(&self) -> usize {
        (self.key >> GEN_BITS) as usize
    }
    pub fn generation(&self) -> usize {
        (self.key as u32) as usize
    }
    #[must_use]
    fn increment(self) -> Self {
        EntityKey { key: (self.key & 0xFFFF_FFFF_0000_0000) | ((self.key as u32).wrapping_add(1) as u64) }
    }
}

#[derive(Copy, Clone, Default, PartialEq, Debug)]
pub(super) struct EntityDenseIndex(pub(super) u32);
impl EntityDenseIndex {
    pub(super) fn idx(&self) -> usize {
        self.0 as usize
    }
}
pub(super) struct EntityId(pub(super) u32);

pub(super) struct Entity {
    pub(super) key: EntityKey,
    /// u32::MAX while it has no components
    pub(super) archetype: u32,
    pub(super) row: u32,
}

impl Entity {
    pub(super) fn location(&self) -> (u32, u32) {
        (self.archetype, self.row)
    }
}

/// The living come first in `store`, then the dead, whose ids are waiting to be used again
#[derive(Default)]
pub(super) struct EntityRegistry {
    /// Where the dead start
    pub(super) partition_point: EntityDenseIndex,
    // DENSE
    pub(super) store: Vec<Entity>,
    // SPARSE, id -> place in the store
    mappings: Vec<EntityDenseIndex>,
}

impl EntityRegistry {
    pub(super) fn with_capacity(capacity: usize) -> Self {
        EntityRegistry { partition_point: Default::default(), store: Vec::with_capacity(capacity), mappings: Vec::with_capacity(capacity) }
    }

    /// Where an entity is, if this key is still good
    pub(super) fn locate(&self, key: EntityKey) -> Option<EntityDenseIndex> {
        let dense_loc = *self.mappings.get(key.id())?;
        (dense_loc.0 < self.partition_point.0 && self.store[dense_loc.idx()].key == key).then_some(dense_loc)
    }

    pub(super) fn key_of(&self, id: u32) -> EntityKey {
        self.store[self.mappings[id as usize].idx()].key
    }

    pub(super) fn by_id(&mut self, id: &EntityId) -> &mut Entity {
        &mut self.store[self.mappings[id.0 as usize].idx()]
    }

    pub(super) fn spawn(&mut self) -> EntityKey {
        if self.partition_point.idx() == self.store.len() {
            // Nobody to reuse. The sparse index is the dense index
            let id = u32::try_from(self.store.len()).expect("too many entities");
            self.mappings.push(EntityDenseIndex(id));
            self.store.push(Entity { key: EntityKey::new(id as u64, 0), archetype: u32::MAX, row: u32::MAX });
        }
        let key = self.store[self.partition_point.idx()].key;
        self.partition_point.0 += 1;
        key
    }

    /// Move an entity to the graveyard
    pub(super) fn bury(&mut self, dense_loc: EntityDenseIndex) {
        let entity = &mut self.store[dense_loc.idx()];
        entity.key = entity.key.increment();
        (entity.archetype, entity.row) = (u32::MAX, u32::MAX);
        self.partition_point.0 -= 1;
        // Trade places with the last one alive, and update the indirection map to match
        let last = self.partition_point;
        self.mappings.swap(self.store[dense_loc.idx()].key.id(), self.store[last.idx()].key.id());
        self.store.swap(dense_loc.idx(), last.idx());
    }
}
