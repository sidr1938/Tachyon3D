use std::any::{Any, TypeId};
use std::collections::{HashMap, VecDeque};
use std::ptr::NonNull;
use fxhash::FxHashMap;
use crate::app::{AppT3D};
use crate::app::plugin::Installation;
use crate::resources::access::Unwrap;
use crate::systems::entry::SendSyncNonNull;
use crate::systems::variadics::{Access, AccessKind, OwnershipType, Translation};



struct EventQueue {
    events: FxHashMap<TypeId, Box<dyn QueueStorage>>
}
// Tell the compiler its safe and predictable even though we only use Queue
trait QueueStorage: Any + Send + Sync {
    fn as_mut(&mut self) -> &mut dyn Any;
}
impl<T: Send + Sync + 'static> QueueStorage for Queue<T> {
    fn as_mut(&mut self) -> &mut dyn Any {
        self
    }
}

struct Queue<T> {
    inner: VecDeque<T>,
    links: u32
}

pub struct EventTX<T: Sized> {
    link: NonNull<Queue<T>>
}

impl<T: Any + Unwrap + 'static> Translation for EventTX<T> {
    fn access(list: &mut Vec<Access>) {
        list.push(Access::new::<T::INNER>(AccessKind::Resource, OwnershipType::Mut));
    }
    // Same here
    #[inline(always)]
    unsafe fn fetch_data(pointers: &mut std::slice::Iter<'_, SendSyncNonNull>) -> Self {
        let ptr = pointers.next().expect("Missing argument");

        EventTX {
            link: ptr.non_null.cast::<Queue<T>>(),
        }
    }
}

impl<T: Any + Unwrap + 'static> Translation for EventRX<T> {
    fn access(list: &mut Vec<Access>) {
        list.push(Access::new::<T::INNER>(AccessKind::Resource, OwnershipType::Mut));
    }
    // Same here
    #[inline(always)]
    unsafe fn fetch_data(pointers: &mut std::slice::Iter<'_, SendSyncNonNull>) -> Self {
        let ptr = pointers.next().expect("Missing argument");

        EventRX {
            // ptr creates the link, or caches it if its already created
            link: ptr.non_null.cast::<Queue<T>>(),
        }
    }
}




pub struct EventRX<T: Sized> {
    link: NonNull<Queue<T>>
}
impl EventQueue {
    fn new() -> EventQueue {
        EventQueue {
            events: FxHashMap::default()
        }
    }
}

pub trait Events {
    fn add_event<T: Send + Sync + 'static>(&mut self, event: T) -> &mut Self;
}

impl Events for AppT3D {
    fn add_event<T: Send + Sync + 'static>(&mut self, event: T) -> &mut Self {
        self.add_resource(event)
    }
}