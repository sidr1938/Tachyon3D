use crate::systems::variadics::ScheduleBuilder;
use crate::systems::entry::SendSyncNonNull;
use crate::systems::variadics::{check_access, register_node, Translation};
use crate::systems::variadics::Sequence;
use std::sync::atomic::AtomicU32;
use tachyon3d_internal::systems::variadics::DestructureTuple;
use crate::schedule::graph::SystemKey;
use crate::systems::entry::SystemEntry;

macro_rules! destructure_tuple {
    (($_0:ident, $_1:ident, $_2:tt)) => {
        // EoD
    };
    // Snip off the first element to drive recursion
    // Avoid reverse later on
    (($_0:ident, $_1:ident, $_2:tt), $(($y:ident, $ym:ident, $n:tt)),*) => {
        // Destructure recursively
        impl<In, Iter, $($ym,)* $($y: DestructureTuple<$ym, In, Iter>,)*> DestructureTuple<($($ym,)*), In, Iter> for ($($y,)*) {
            fn iterate(&self, entry: &mut Iter) {
                #[allow(non_snake_case)]
                let ($($y,)*) = self;
                $($y.iterate(entry);)*
            }
            fn destructure(self, entry: &mut In) {
                #[allow(non_snake_case)]
                let ($($y,)*) = self;
                $($y.destructure(entry);)*
            }
        }
        destructure_tuple!($(($y, $ym, $n)),*);
    };
}

macro_rules! destructure_seq {
    (($_0:ident, $_1:ident, $_2:tt)) => {};
    (($_0:ident, $_1:ident, $_2:tt), $(($y:ident, $ym:ident, $n:tt)),*) => {
        // Destructure recursively
        impl<$($ym,)* $($y: for <'a> DestructureTuple<$ym, ScheduleBuilder<'a>, ()>,)*> DestructureTuple<($($ym,)*), ScheduleBuilder<'_>, ()> for Sequence<($($y,)*)> {
            fn destructure(self, entry: &mut ScheduleBuilder) {
                 let ($($y,)*) = self.0;
                 // ((get_m, get_res, get_f), (get_f, (get_res, get_res).order()).order(), (get_f)).order()
                 // (MARKER6, get_c, (((MARKER5, get_c), get_c, (MARKER4, get_f, MARKER3)).order(), MARKER2)),
                 // This avoids making other nodes outside of the .order() scope a dependency,
                 // eg: MARKER5 wont depend on get_c
                 //    (MARKER1, get_c, get_c),
                 //    (MARKER2, get_c, get_res)
                 let mut local_last_rank: Vec<SystemKey> = entry.last_rank.clone();
                 let mut local_current_rank: Vec<SystemKey> = vec![];
                 let mut last_save = std::mem::take(&mut entry.current_rank);
                 // This preserves trigger nodes in the outerscope, eg so that MARKER2 still gets the trigger node
                 // that is MARKER6, and its not erased
                 let mut old_current_trigger_node = entry.current_trigger_node;

                 $(
                    //$y.destructure(&mut local_last_rank, &mut local_current_rank, entry.current_trigger_node, schedule);
                    $y.destructure(entry);
                    if old_current_trigger_node.is_none() {
                      old_current_trigger_node = entry.current_trigger_node;
                    }
                    // local_last_rank = std::mem::take(&mut entry.current_rank);
                    entry.last_rank = std::mem::take(&mut entry.current_rank);
                    // So MARKER6 trigger associates with MARKER5 but doesnt make get_c an associate, nor the later parts
                    entry.current_trigger_node = None;
                 )*
                 // The end of the sequence can connect with later sequences as if it was an associated node to the earlier parallel block
                 last_save.extend(entry.last_rank.clone());
                 entry.current_rank = std::mem::take(&mut last_save);
                 entry.last_rank = local_last_rank;
                 // Keeps the trigger node from earlier nodes
                 // Eg: (MARKER6, get_c, ((MARKER5, get_c, (MARKER4, get_f, MARKER3)).order(), MARKER2))
                 // MARKER 2 is not forgotten as a trigger node
                 entry.current_trigger_node = old_current_trigger_node;
            }
        }
        destructure_seq!($(($y, $ym, $n)),*);
    };
}

macro_rules! parse_tuple_current_rank {
    ($($y:ident),*) => {
        // Destructure recursively
        impl<Fn: FnMut($($y,)*) + 'static + Send + Sync, $($y: Translation),*> DestructureTuple<($($y),*), ScheduleBuilder<'_>, ()> for Fn {
            // Conversion
            fn destructure(mut self, entry: &mut ScheduleBuilder) {
                let name = std::any::type_name::<Fn>();
                let mut access = vec![];
                // These basically send the type
                $(<$y as Translation>::access(&mut access);)*
                // Need to figure out how this works, its neat, but i want to make sure performance isnt hindered
                // Personally i think what i could do is modify the planner to put colliding access nodes in sequence
                // rather than check and handle them in parallel, its a bit more complex but doable
                // or maybe this already does that
                check_access(&access, name);
                // -----
                let key = entry.schedule.systems.insert(
                    SystemEntry {
                        label: None,
                        name,
                        system: Box::new(move |pointers: &[SendSyncNonNull]| {
                            let mut arg = pointers.iter();
                            self($(unsafe { <$y as Translation>::fetch_data(&mut arg) }),*);
                        }),
                        access,
                        args: Vec::new(),
                        // Unused right now
                        thread_safe: true,
                        dependency_gate: AtomicU32::new(0),
                        // Associated nodes and trigger nodes will have the same dependency count
                        dependency_count: entry.last_rank.len() as u32,
                    }
                );
                register_node(entry, key);
            }
        }
    };
}



macro_rules! ptrs_type_erasure {
    ($_0:tt, $y:ident) => {
        // Handle the 1 argument case (the tail / end of recursion)
        parse_tuple_current_rank!($y);
    };
    // Snip off the first element to drive recursion
    ($_0:tt, $($y:ident),*) => {
        parse_tuple_current_rank!($($y),*);
        ptrs_type_erasure!($($y),*);
    };
}

destructure_tuple!(
    (X, XM, 0),
    (R, RM, 0),
    (Q, QM, 1),(P, PM, 2),(O, OM, 3),(N, NM, 4),(M, MM, 5),
    (L, LM, 6),(K, KM, 7),(J, JM, 8),(I, IM, 9),(H, HM, 10),(G, GM, 11),
    (F, FM, 12),(E, EM, 13),(D, DM, 14),(C, CM, 15),(B, BM, 16),(A, AM, 17)
);

destructure_seq!(
    (X, XM, 0),
    (R, RM, 0),
    (Q, QM, 1),(P, PM, 2),(O, OM, 3),(N, NM, 4),(M, MM, 5),
    (L, LM, 6),(K, KM, 7),(J, JM, 8),(I, IM, 9),(H, HM, 10),(G, GM, 11),
    (F, FM, 12),(E, EM, 13),(D, DM, 14),(C, CM, 15),(B, BM, 16),(A, AM, 17)
);

ptrs_type_erasure!(
    // Starter
    A,
    // Generated
    A,B,C,D,E,F,G,H,I,J,K,L,M,N,O,P,Q,R
);
