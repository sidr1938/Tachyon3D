
use std::any::TypeId;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use log::info;
use crate::Resource;
use crate::app::AppT3D;
use crate::schedule::executors::{Executor, multi::MultiThreadedExecutor, single::SingleThreadedExecutor};
use crate::systems::variadics::SystemMethods;
use super::*;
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
        )).unwrap();
    s
        .add_components(person2, (
            HeadHealth(100),
        )).unwrap();
    s.add_components(person3, (
            HeadHealth(100),
        )).unwrap();


    // dbg![&s.archetypes.internal.len()];
    // dbg![&s.archetypes[0].entities];
    let mut mx: Vec<_> = s.query::<&mut HeadHealth>().into_iter().collect();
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
        )).unwrap();
    let mut mx: Vec<_> = s.query::<&mut HeadHealth>().into_iter().collect();

    for i in mx.iter_mut() {
        dbg![i];
    }

    dbg![&s.archetypes.internal.len()];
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

    s.add_components(e_a, (HeadHealth(10),)).unwrap();
    s.add_components(e_b, (TorsoHealth(20),)).unwrap();
    s.add_components(e_c, (RightArmHealth(30),)).unwrap();

    assert_eq!(s.archetypes.internal.len(), 3);

    // Despawn the MIDDLE archetype's only entity — not the last archetype.
    // This should hit the "reusable whole archetype, not last -> swap with last, relabel" branch.
    s.despawn(e_b).expect("despawn failed");

    assert_eq!(s.archetypes.internal.len(), 2, "middle archetype should be reusabled and removed");

    // e_a's archetype (0) should be untouched.
    let mut head: Vec<_> = s.query::<&mut HeadHealth>().into_iter().collect();
    assert_eq!(head.len(), 1);
    assert_eq!(head[0].0, 10);

    // e_c's data should have survived the swap-into-reusabled-slot and still be reachable/correct.
    let mut arm: Vec<_> = s.query::<&mut RightArmHealth>().into_iter().collect();
    assert_eq!(arm.len(), 1);
    assert_eq!(arm[0].0, 30);

    // e_c's EntityLocation.archetype must have been correctly relabeled to its NEW index (1),
    // since it got swapped from index 2 into the reusabled slot at index 1.
    let e_c_dense = s.entities.locate(e_c).unwrap();
    let e_c_loc = &s.entities.store[e_c_dense.idx()];
    assert_eq!(e_c_loc.archetype, 1, "e_c should now point at the archetype that was swapped into the reusabled slot");
    assert_eq!(e_c_loc.row, 0);

    // Bitsets must have moved in lockstep with archetypes, or this query would silently
    // match the wrong archetype's data.
    assert!(s.archetypes.bitsets[1].contains(s.components.ids[&TypeId::of::<RightArmHealth>()]));

    // Sanity: e_b itself should no longer resolve to anything live.
    assert!(s.despawn(e_b).is_err(), "e_b should already be despawned");

    // Confirm the reusabled-and-reused archetype slot still works correctly for NEW insertions —
    // add a second entity with RightArmHealth and make sure it lands in the same (now index-1) archetype.
    let e_d = s.spawn();
    dbg![s.archetypes.internal.len()];
    s.add_components(e_d, (RightArmHealth(99),)).unwrap();
    assert_eq!(s.archetypes.internal.len(), 2, "should reuse archetype 1, not create a new one");
    let mut arm2: Vec<_> = s.query::<&mut RightArmHealth>().into_iter().collect();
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

    s.add_components(e0, (HeadHealth(10),)).unwrap();
    s.add_components(e1, (HeadHealth(11),)).unwrap();
    s.add_components(e2, (HeadHealth(12),)).unwrap();
    s.add_components(e3, (HeadHealth(13),)).unwrap();

    assert_eq!(s.archetypes.internal.len(), 1, "all four should share one archetype");
    assert_eq!(s.archetypes.internal[0].entities.len(), 4);

    // --- Despawn ROW 0 specifically (not last, not "the middle one" from the earlier test) ---
    s.despawn(e0).expect("despawn e0 failed");
    assert_eq!(s.archetypes.internal.len(), 1, "archetype should survive, 3 entities still in it");
    assert_eq!(s.archetypes.internal[0].entities.len(), 3);

    {
        let mut head: Vec<_> = s.query::<&mut HeadHealth>().into_iter().collect();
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
    assert_eq!(s.archetypes.internal.len(), 1);
    assert_eq!(s.archetypes.internal[0].entities.len(), 2);

    {
        let mut head: Vec<_> = s.query::<&mut HeadHealth>().into_iter().collect();
        let mut vals: Vec<u32> = head.iter().map(|h| h.0).collect();
        vals.sort();
        assert_eq!(vals, vec![11, 12]);
    }
}


// ---- keys, moving between archetypes, removal ----

#[derive(Clone, Copy, PartialEq, Debug)]
struct A(u32);
#[derive(Clone, PartialEq, Debug)]
struct B(String);
#[derive(Clone, Copy, PartialEq, Debug)]
struct C(u64);
#[derive(Clone, Copy, PartialEq, Debug)]
struct Tag;
impl Component for A {}
impl Component for B {}
impl Component for C {}
impl Component for Tag {}

fn b(n: u32) -> B {
    B(format!("number {n}"))
}

#[test]
fn a_stale_key_finds_nothing() {
    let mut w = World::new(1);
    let old = w.spawn_with(A(1));
    w.despawn(old).unwrap();
    let new = w.spawn_with(A(2));
    assert_eq!(old.id(), new.id());
    assert!(!w.is_alive(old) && w.is_alive(new));
    assert_eq!((w.get::<A>(old), w.get::<A>(new)), (None, Some(&A(2))));
    assert_eq!(w.add_components(old, C(1)), Err(ECSError::EntityNotFound));
    assert_eq!(w.despawn(old), Err(ECSError::EntityNotFound));
    // A key from some other, bigger world
    assert!(!w.is_alive(EntityKey::new(900, 0)));
}

#[test]
fn a_reused_entity_starts_with_nothing() {
    let mut w = World::new(1);
    let keep = w.spawn_with((A(7), b(7)));
    let old = w.spawn_with((A(1), b(1)));
    w.despawn(old).unwrap();
    let new = w.spawn();
    assert!(!w.has::<A>(new));
    // This used to take a row out of the old archetype
    w.despawn(new).unwrap();
    assert_eq!((w.get::<A>(keep), w.get::<B>(keep)), (Some(&A(7)), Some(&b(7))));
}

#[test]
// Human reviewed, again not sure why rust rover is marking it as invalid
fn adding_keeps_what_was_there() {
    let mut w = World::new(1);
    let others = [w.spawn_with(A(10)), w.spawn_with((A(11), C(11)))];
    let e = w.spawn_with(A(1));
    w.add_components(e, (b(2), C(3))).unwrap();
    assert_eq!((w.get::<A>(e), w.get::<B>(e), w.get::<C>(e)), (Some(&A(1)), Some(&b(2)), Some(&C(3))));
    // Again: one replaced, one new
    w.add_components(e, (A(5), Tag)).unwrap();
    assert_eq!((w.get::<A>(e), w.get::<B>(e), w.has::<Tag>(e)), (Some(&A(5)), Some(&b(2)), true));
    // Nothing new: stays where it is
    w.add_components(e, A(6)).unwrap();
    assert_eq!(w.get::<A>(e), Some(&A(6)));
    assert_eq!(others.map(|o| w.get::<A>(o).unwrap().0), [10, 11]);
    assert_eq!(w.query::<&A>().len(), 3);
}

#[test]
fn removing_gives_the_component_back() {
    let mut w = World::new(1);
    let (e, other) = (w.spawn_with((A(1), b(1))), w.spawn_with((A(2), b(2))));
    assert_eq!(w.remove_component::<B>(e), Ok(b(1)));
    assert_eq!(w.remove_component::<B>(e), Err(ECSError::ComponentNotFound));
    assert_eq!(w.remove_component::<C>(e), Err(ECSError::ComponentNotFound));
    assert_eq!((w.get::<A>(e), w.get::<B>(e), w.get::<B>(other)), (Some(&A(1)), None, Some(&b(2))));
    assert_eq!(w.remove_component::<A>(e), Ok(A(1)));
    assert!(w.is_alive(e) && w.query::<EntityKey>().into_iter().eq([other]));
    w.add_components(e, C(9)).unwrap();
    assert_eq!(w.get::<C>(e), Some(&C(9)));
}

#[test]
#[should_panic(expected = "in the same bundle twice")]
fn a_bundle_cannot_repeat() {
    World::new(1).spawn_with((A(1), A(2)));
}

/// Every component is dropped exactly once, whatever happened to its entity.
#[test]
fn nothing_leaks_or_drops_twice() {
    static LIVE: AtomicUsize = AtomicUsize::new(0);
    struct Counted;
    impl Counted { fn new() -> Self { LIVE.fetch_add(1, Ordering::SeqCst); Counted } }
    impl Drop for Counted { fn drop(&mut self) { LIVE.fetch_sub(1, Ordering::SeqCst); } }
    impl Component for Counted {}
    let mut w = World::new(1);
    let e: Vec<_> = (0..10).map(|i| w.spawn_with((A(i), Counted::new()))).collect();
    assert_eq!(LIVE.load(Ordering::SeqCst), 10);
    w.despawn(e[0]).unwrap();
    w.add_components(e[1], C(0)).unwrap();
    w.add_components(e[2], Counted::new()).unwrap();
    drop(w.remove_component::<Counted>(e[3]).unwrap());
    assert_eq!(LIVE.load(Ordering::SeqCst), 8);
    drop(w);
    assert_eq!(LIVE.load(Ordering::SeqCst), 0);
}

// ---- queries ----

#[test]
fn queries_find_the_right_entities() {
    let mut w = World::new(1);
    assert_eq!(w.query::<&mut A>().into_iter().count(), 0, "a component nobody has used yet");
    let x = w.spawn_with((A(1), C(10)));
    let y = w.spawn_with((A(2), C(20), Tag));
    let z = w.spawn_with(A(3));
    for (a, c) in w.query::<(&mut A, &C)>() {
        a.0 += c.0 as u32;
    }
    let mut all: Vec<_> = w.read::<(EntityKey, &A, Option<&C>)>().iter().map(|(k, a, c)| (k, a.0, c.map(|c| c.0))).collect();
    all.sort_by_key(|a| a.1);
    assert_eq!(all, [(z, 3, None), (x, 11, Some(10)), (y, 22, Some(20))]);
    assert_eq!(w.query_filtered::<EntityKey, (With<C>, Without<Tag>)>().into_iter().collect::<Vec<_>>(), [x]);
    assert_eq!(w.query_filtered::<EntityKey, Without<B>>().len(), 3);

    let mut q = w.query_filtered::<&mut A, With<Tag>>();
    assert!(q.get_mut(x).is_none(), "the filter counts here too");
    q.get_mut(y).unwrap().0 = 99;
    assert_eq!(w.get::<A>(y), Some(&A(99)));
    w.get_mut::<A>(z).unwrap().0 = 4;
    let (one, two) = (w.read::<&A>(), w.read::<(&A, &C)>());
    assert_eq!((one.iter().count(), two.iter().count(), one.get(z)), (3, 2, Some(&A(4))));
}

#[test]
#[should_panic(expected = "A` twice")]
fn a_query_cannot_hold_a_component_twice() {
    World::new(1).query::<(&mut A, &A)>();
}

/// Thousands of random changes, checked against a plain map after each one.
#[test]
fn it_agrees_with_a_simple_model() {
    let mut seed = 12345u32;
    let mut roll = move |n: u32| { seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (seed >> 12) % n };
    let mut w = World::new(1);
    let mut model: HashMap<EntityKey, (Option<A>, Option<B>, Option<C>)> = HashMap::new();
    let mut dead: Vec<EntityKey> = vec![];
    let steps = if cfg!(miri) { 400 } else { 20_000 };
    for step in 0..steps {
        let some = |roll: &mut dyn FnMut(u32) -> u32, model: &HashMap<EntityKey, _>| {
            let mut keys: Vec<_> = model.keys().copied().collect();
            keys.sort_by_key(|k| k.id());
            (!keys.is_empty()).then(|| keys[roll(keys.len() as u32) as usize])
        };
        let e = some(&mut roll, &model);
        match (roll(9), e) {
            (0, _) => { model.insert(w.spawn(), (None, None, None)); }
            (1, _) => { model.insert(w.spawn_with((A(step), C(step as u64))), (Some(A(step)), None, Some(C(step as u64)))); }
            // Shrinks as fast as it grows once there are 40
            (2, Some(e)) => { w.despawn(e).unwrap(); model.remove(&e); dead.push(e); }
            (3, Some(e)) if model.len() > 40 => { w.despawn(e).unwrap(); model.remove(&e); dead.push(e); }
            (3 | 4, Some(e)) => { w.add_components(e, (b(step), A(step))).unwrap(); let m = model.get_mut(&e).unwrap(); (m.0, m.1) = (Some(A(step)), Some(b(step))); }
            (5, Some(e)) => { w.add_components(e, C(step as u64)).unwrap(); model.get_mut(&e).unwrap().2 = Some(C(step as u64)); }
            (6, Some(e)) => assert_eq!(w.remove_component::<A>(e).ok(), model.get_mut(&e).unwrap().0.take()),
            (7, Some(e)) => assert_eq!(w.remove_component::<B>(e).ok(), model.get_mut(&e).unwrap().1.take()),
            (8, Some(e)) => assert_eq!(w.remove_component::<C>(e).ok(), model.get_mut(&e).unwrap().2.take()),
            _ => {}
        }
        assert_eq!(w.len(), model.len());
        for (e, m) in &model {
            assert_eq!((w.get::<A>(*e), w.get::<B>(*e), w.get::<C>(*e)), (m.0.as_ref(), m.1.as_ref(), m.2.as_ref()), "step {step}");
        }
        let seen: HashMap<_, _> = w.read::<(EntityKey, &A, Option<&B>)>().iter().map(|(k, a, b)| (k, (*a, b.cloned()))).collect();
        let want: HashMap<_, _> = model.iter().filter_map(|(k, m)| Some((*k, (m.0?, m.1.clone())))).collect();
        assert_eq!(seen, want);
        assert!(dead.iter().rev().take(20).all(|d| !w.is_alive(*d)));
        assert!(w.archetypes.internal.iter().all(|a| !a.entities.is_empty()));
    }
}

// ---- in a schedule ----

struct Tick;
struct Total(u64);
impl Resource for Total {}

fn app(threads: usize) -> AppT3D {
    let mut app = AppT3D::new();
    app.install(ECSPlugin).add_resource(Total(0));
    app.add_schedule(Tick, if threads == 1 { Executor::SingleThreaded(SingleThreadedExecutor) } else {
        Executor::MultiThreaded(MultiThreadedExecutor::with_threads(threads))
    });
    app
}

#[test]
fn systems_take_queries() {
    fn walk(mut walkers: Query<(&mut C, &A), Without<Tag>>) {
        for (c, a) in &mut walkers { c.0 += a.0 as u64; }
    }
    fn count(all: Query<&C>, total: &mut Total) {
        total.0 += all.iter().map(|c| c.0).sum::<u64>();
    }
    for threads in [1, 4] {
        let mut app = app(threads);
        app.add_systems(Tick, (walk, count).order());
        let w = app.resources.get_mut::<World>().unwrap();
        w.spawn_with((C(0), A(2)));
        w.spawn_with((C(100), A(2), Tag));
        app.run(Tick).run(Tick);
        assert_eq!(app.resources.get::<Total>().unwrap().0, 102 + 104);
    }
}

#[test]
fn commands_happen_when_the_schedule_ends() {
    fn split(all: Query<(EntityKey, &A)>, commands: Commands) {
        for (key, a) in &all {
            commands.despawn(key);
            // Asking twice does no harm
            commands.despawn(key);
            if a.0 > 1 {
                commands.spawn(A(a.0 / 2));
                commands.spawn((A(a.0 / 2), Tag));
            }
        }
    }
    let mut app = app(3);
    app.add_systems(Tick, split);
    app.resources.get_mut::<World>().unwrap().spawn_with(A(8));
    let counts: Vec<usize> = (0..5).map(|_| app.run(Tick).resources.get::<World>().unwrap().len()).collect();
    assert_eq!(counts, [2, 4, 8, 0, 0]);
}

/// Different components: at the same time. The same one, written: never.
#[test]
fn queries_run_together_only_when_they_can() {
    static NOW: AtomicUsize = AtomicUsize::new(0);
    static MOST: AtomicUsize = AtomicUsize::new(0);
    static WANT: AtomicUsize = AtomicUsize::new(0);
    /// Wait for the others that should be here too, but not for ever
    fn busy() {
        MOST.fetch_max(NOW.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        let start = std::time::Instant::now();
        let patience = if WANT.load(Ordering::SeqCst) > 1 { 20_000 } else { 15 };
        while start.elapsed().as_millis() < patience && MOST.load(Ordering::SeqCst) < WANT.load(Ordering::SeqCst).max(2) {
            std::thread::yield_now();
        }
        NOW.fetch_sub(1, Ordering::SeqCst);
    }
    fn a(mut q: Query<&mut A>) { for a in &mut q { a.0 += 1; } busy(); }
    fn c(mut q: Query<&mut C>) { for c in &mut q { c.0 += 1; } busy(); }
    fn tag(q: Query<&Tag>) { assert_eq!(q.len(), 0); busy(); }
    fn whole(_: &World) { busy(); }
    fn change(w: &mut World) { let e = w.spawn_with(Tag); busy(); w.despawn(e).unwrap(); }
    let expect = |want: usize, add: &dyn Fn(&mut AppT3D)| {
        MOST.store(0, Ordering::SeqCst);
        WANT.store(want, Ordering::SeqCst);
        let mut app = app(4);
        add(&mut app);
        app.resources.get_mut::<World>().unwrap().spawn_with((A(0), C(0)));
        app.run(Tick);
        assert_eq!(MOST.load(Ordering::SeqCst), want);
    };
    expect(3, &|app| { app.add_systems(Tick, (a, c, tag)); });
    expect(1, &|app| { app.add_systems(Tick, (a, a, a)); });
    expect(1, &|app| { app.add_systems(Tick, (a, whole, change, change)); });
}
