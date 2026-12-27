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
    pub fn from(non_null: NonNull<u8>) -> Self {
        SendSyncNonNull { non_null }
    }
}
pub struct SystemEntry {
    pub system: Box<dyn FnMut(&[SendSyncNonNull]) + Send + Sync>,
    pub label: Option<String>,
    /// The function's own name, for error messages
    pub name: &'static str,
    /// Everything the system reads or writes. Decides what may run beside it
    pub access: Vec<Access>,
    /// Pointers to its resources, in order. Filled in by `Schedule::prepare`
    pub args: Vec<SendSyncNonNull>,
    pub thread_safe: bool,
    pub dependency_gate: AtomicU32,
    pub dependency_count: u32,
}
