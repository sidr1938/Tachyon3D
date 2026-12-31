//! Looking through every entity that has certain components.
// Looks fun to code too, ill work on my own here
use std::marker::PhantomData;
use crate::ecs::{Archetype, Component, EntityKey, World};
use crate::systems::entry::SendSyncNonNull;
use crate::systems::variadics::{Access, AccessKind, Translation, OwnershipType, check_access};

/// What to fetch for each entity: `&C`, `&mut C`, an `Option` of either, `EntityKey`, or a tuple.
///
/// # Safety
/// `access` must list every component `item` hands out, and how
pub unsafe trait QueryData {
    type Item<'a>;
    /// Pointers to the columns of one archetype
    type Fetch: Copy;
    fn access(list: &mut Vec<Access>);
    /// `None` if this archetype doesn't have what is needed
    #[doc(hidden)]
    #[allow(private_interfaces)]
    unsafe fn fetch(world: &World, archetype: &Archetype) -> Option<Self::Fetch>;
    #[doc(hidden)]
    unsafe fn item<'a>(world: &'a World, fetch: Self::Fetch, id: u32, row: usize) -> Self::Item<'a>;
}

/// A query that changes nothing
///
/// # Safety
/// `access` must only list `Ref`
pub unsafe trait ReadOnly {}

unsafe impl<C: Component> QueryData for &C {
    type Item<'a> = &'a C;
    type Fetch = *const C;
    fn access(list: &mut Vec<Access>) {
        list.push(Access::new::<C>(AccessKind::Component, OwnershipType::Ref));
    }
    #[allow(private_interfaces)]
    unsafe fn fetch(world: &World, archetype: &Archetype) -> Option<*const C> {
        unsafe { archetype.data::<C>(world.components.get::<C>()?).map(|p| p.cast_const()) }
    }
    #[inline(always)]
    unsafe fn item<'a>(_: &'a World, fetch: *const C, _: u32, row: usize) -> &'a C {
        unsafe { &*fetch.add(row) }
    }
}
unsafe impl<C: Component> ReadOnly for &C {}

unsafe impl<C: Component> QueryData for &mut C {
    type Item<'a> = &'a mut C;
    type Fetch = *mut C;
    fn access(list: &mut Vec<Access>) {
        list.push(Access::new::<C>(AccessKind::Component, OwnershipType::Mut));
    }
    #[allow(private_interfaces)]
    unsafe fn fetch(world: &World, archetype: &Archetype) -> Option<*mut C> {
        unsafe { archetype.data::<C>(world.components.get::<C>()?) }
    }
    #[inline(always)]
    unsafe fn item<'a>(_: &'a World, fetch: *mut C, _: u32, row: usize) -> &'a mut C {
        unsafe { &mut *fetch.add(row) }
    }
}

unsafe impl QueryData for EntityKey {
    type Item<'a> = EntityKey;
    type Fetch = ();
    fn access(_: &mut Vec<Access>) {}
    #[allow(private_interfaces)]
    unsafe fn fetch(_: &World, _: &Archetype) -> Option<()> {
        Some(())
    }
    #[inline(always)]
    unsafe fn item<'a>(world: &'a World, _: (), id: u32, _: usize) -> EntityKey {
        world.entities.key_of(id)
    }
}
unsafe impl ReadOnly for EntityKey {}

unsafe impl<Q: QueryData> QueryData for Option<Q> {
    type Item<'a> = Option<Q::Item<'a>>;
    type Fetch = Option<Q::Fetch>;
    fn access(list: &mut Vec<Access>) {
        Q::access(list);
    }
    #[allow(private_interfaces)]
    unsafe fn fetch(world: &World, archetype: &Archetype) -> Option<Self::Fetch> {
        unsafe { Some(Q::fetch(world, archetype)) }
    }
    #[inline(always)]
    unsafe fn item<'a>(world: &'a World, fetch: Self::Fetch, id: u32, row: usize) -> Self::Item<'a> {
        unsafe { fetch.map(|f| Q::item(world, f, id, row)) }
    }
}
unsafe impl<Q: ReadOnly> ReadOnly for Option<Q> {}

/// Which archetypes to look in. Fetches nothing, so it never stops systems running together
pub trait QueryFilter {
    #[doc(hidden)]
    #[allow(private_interfaces)]
    fn matches(world: &World, archetype: &Archetype) -> bool;
}
pub struct With<C>(PhantomData<C>);
pub struct Without<C>(PhantomData<C>);
impl<C: Component> QueryFilter for With<C> {
    #[allow(private_interfaces)]
    fn matches(world: &World, archetype: &Archetype) -> bool {
        world.components.get::<C>().is_some_and(|id| archetype.column(id).is_some())
    }
}
impl<C: Component> QueryFilter for Without<C> {
    #[allow(private_interfaces)]
    fn matches(world: &World, archetype: &Archetype) -> bool {
        !With::<C>::matches(world, archetype)
    }
}

macro_rules! query_tuple {
    ($($q:ident)*) => {
        #[allow(non_snake_case, unused_variables, clippy::unused_unit)]
        unsafe impl<$($q: QueryData),*> QueryData for ($($q,)*) {
            type Item<'a> = ($($q::Item<'a>,)*);
            type Fetch = ($($q::Fetch,)*);
            fn access(list: &mut Vec<Access>) {
                $($q::access(list);)*
            }
            #[allow(private_interfaces)]
            unsafe fn fetch(world: &World, archetype: &Archetype) -> Option<Self::Fetch> {
                unsafe { Some(($($q::fetch(world, archetype)?,)*)) }
            }
            #[inline(always)]
            unsafe fn item<'a>(world: &'a World, fetch: Self::Fetch, id: u32, row: usize) -> Self::Item<'a> {
                let ($($q,)*) = fetch;
                unsafe { ($($q::item(world, $q, id, row),)*) }
            }
        }
        unsafe impl<$($q: ReadOnly),*> ReadOnly for ($($q,)*) {}
        impl<$($q: QueryFilter),*> QueryFilter for ($($q,)*) {
            #[allow(private_interfaces, unused_variables)]
            fn matches(world: &World, archetype: &Archetype) -> bool {
                true $(&& $q::matches(world, archetype))*
            }
        }
    };
}
macro_rules! query_tuples {
    () => { query_tuple!(); };
    ($first:ident $($rest:ident)*) => { query_tuple!($first $($rest)*); query_tuples!($($rest)*); };
}
query_tuples!(A B C D E F G H I J K L);

/// Every entity with what `Q` asks for, that `F` lets through. A system can have it as an argument:
///
/// `fn walk(mut walkers: Query<(&mut Position, &Speed), Without<Dead>>)`
///
/// Systems whose queries don't write anything the other uses run at the same time.
pub struct Query<'w, Q: QueryData, F: QueryFilter = ()> {
    world: &'w World,
    what: PhantomData<(Q, F)>,
}

pub(super) fn check<Q: QueryData>() {
    let mut access = Vec::new();
    Q::access(&mut access);
    check_access(&access, std::any::type_name::<Q>());
}

/// # Safety
/// Nobody may be using these components in a way that clashes for as long as `'w`
pub(super) unsafe fn get<'w, Q: QueryData, F: QueryFilter>(world: &'w World, entity: EntityKey) -> Option<Q::Item<'w>> {
    let (archetype, row) = world.entities.store[world.entities.locate(entity)?.idx()].location();
    let archetype = world.archetypes.internal.get(archetype as usize)?;
    if !F::matches(world, archetype) {
        return None;
    }
    unsafe { Some(Q::item(world, Q::fetch(world, archetype)?, entity.id() as u32, row as usize)) }
}

impl<'w, Q: QueryData, F: QueryFilter> Query<'w, Q, F> {
    /// # Safety
    /// Nobody may be using these components in a way that clashes for as long as `'w`
    pub(super) unsafe fn new(world: &'w World) -> Self {
        Query { world, what: PhantomData }
    }

    pub fn iter_mut(&mut self) -> QueryIter<'_, Q, F> {
        QueryIter::new(self.world)
    }
    pub fn iter(&self) -> QueryIter<'_, Q, F> where Q: ReadOnly {
        QueryIter::new(self.world)
    }
    /// One entity, if it is alive and has everything
    pub fn get_mut(&mut self, entity: EntityKey) -> Option<Q::Item<'_>> {
        unsafe { get::<Q, F>(self.world, entity) }
    }
    pub fn get(&self, entity: EntityKey) -> Option<Q::Item<'_>> where Q: ReadOnly {
        unsafe { get::<Q, F>(self.world, entity) }
    }
    /// How many there are, without going through them
    pub fn len(&self) -> usize {
        self.world.archetypes.internal.iter()
            .filter(|a| F::matches(self.world, a) && unsafe { Q::fetch(self.world, a) }.is_some())
            .map(|a| a.entities.len()).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<'w, Q: QueryData, F: QueryFilter> IntoIterator for Query<'w, Q, F> {
    type Item = Q::Item<'w>;
    type IntoIter = QueryIter<'w, Q, F>;
    fn into_iter(self) -> Self::IntoIter {
        QueryIter::new(self.world)
    }
}
impl<'q, Q: QueryData, F: QueryFilter> IntoIterator for &'q mut Query<'_, Q, F> {
    type Item = Q::Item<'q>;
    type IntoIter = QueryIter<'q, Q, F>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}
impl<'q, Q: QueryData + ReadOnly, F: QueryFilter> IntoIterator for &'q Query<'_, Q, F> {
    type Item = Q::Item<'q>;
    type IntoIter = QueryIter<'q, Q, F>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

pub struct QueryIter<'w, Q: QueryData, F: QueryFilter = ()> {
    world: &'w World,
    /// The next archetype to look at
    next: usize,
    now: Option<(&'w Archetype, Q::Fetch)>,
    row: usize,
    what: PhantomData<F>,
}

impl<'w, Q: QueryData, F: QueryFilter> QueryIter<'w, Q, F> {
    fn new(world: &'w World) -> Self {
        QueryIter { world, next: 0, now: None, row: 0, what: PhantomData }
    }
}

impl<'w, Q: QueryData, F: QueryFilter> Iterator for QueryIter<'w, Q, F> {
    type Item = Q::Item<'w>;
    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some((archetype, fetch)) = self.now {
                if let Some(id) = archetype.entities.get(self.row) {
                    self.row += 1;
                    // Each row is handed out once
                    return Some(unsafe { Q::item(self.world, fetch, id.0, self.row - 1) });
                }
            }
            let archetype = self.world.archetypes.internal.get(self.next)?;
            self.next += 1;
            self.row = 0;
            self.now = if F::matches(self.world, archetype) {
                unsafe { Q::fetch(self.world, archetype) }.map(|f| (archetype, f))
            } else {
                None
            };
        }
    }
}

impl<Q: QueryData, F: QueryFilter> Translation for Query<'static, Q, F> {
    fn access(list: &mut Vec<Access>) {
        list.push(Access::new::<World>(AccessKind::Resource, OwnershipType::Part));
        Q::access(list);
    }
    unsafe fn fetch_data(pointers: &mut std::slice::Iter<'_, SendSyncNonNull>) -> Self {
        unsafe { Query::new(pointers.next().expect("Missing argument").non_null.cast::<World>().as_ref()) }
    }
}
