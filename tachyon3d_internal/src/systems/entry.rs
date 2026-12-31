use std::ptr::NonNull;
use std::sync::atomic::AtomicU32;
use crate::systems::variadics::Access;
unsafe impl Send for SystemEntry {}
unsafe impl Sync for SystemEntry {}

unsafe impl Send for SendSyncNonNull {}
unsafe impl Sync for SendSyncNonNull {}
#[repr(transparent)]
#[derive(Copy, Clone)]
pub struct SendSyncNonNull {
    pub non_null: NonNull<u8>
}
impl SendSyncNonNull {
    // Turns a nonnull pointer into a "threadsafe" pointer through blind implementation
    pub fn from(non_null: NonNull<u8>) -> Self {
        SendSyncNonNull { non_null }
    }
}
pub struct SystemEntry {
    // This is the actual core of the system, what runs
    pub system: Box<dyn FnMut(&[SendSyncNonNull]) + Send + Sync>,
    // I dont know why i have a label and the name...?
    pub label: Option<String>,
    /// The function's own name, for error messages
    pub name: &'static str,
    /// Everything the system reads or writes. Decides what may run beside it
    pub access: Vec<Access>,
    /// Pointers to its resources, in order. Filled in by `Schedule::prepare`
    // Thank you claude for helping me clear up some of my old bullshit
    // i haven't got back to this code in a year
    pub args: Vec<SendSyncNonNull>,
    // Not sure if i need this or not, was kind of an old thing but i could in theory
    // ignore this field since thread safety is kind of ignored and shouldnt be a problem
    // as long as the user puts their non thread safe things on just the main thread
    pub thread_safe: bool,
    // How many other systems it depends on before it can run
    pub dependency_gate: AtomicU32,
    pub dependency_count: u32,
}
