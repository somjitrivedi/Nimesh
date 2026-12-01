use crate::ioctl::{io, ior, iow};
use std::mem::size_of;

pub const KVMIO: u64 = 0xAE;
pub const KVM_API_VERSION: i32 = 12;

pub const KVM_GET_API_VERSION: u64 = io(KVMIO, 0x00);
pub const KVM_CREATE_VM: u64 = io(KVMIO, 0x01);
pub const KVM_CHECK_EXTENSION: u64 = io(KVMIO, 0x03);
pub const KVM_GET_VCPU_MMAP_SIZE: u64 = io(KVMIO, 0x04);
pub const KVM_CREATE_VCPU: u64 = io(KVMIO, 0x41);
pub const KVM_SET_USER_MEMORY_REGION: u64 =
    iow(KVMIO, 0x46, size_of::<KvmUserspaceMemoryRegion>() as u64);
pub const KVM_SET_TSS_ADDR: u64 = io(KVMIO, 0x47);
pub const KVM_RUN: u64 = io(KVMIO, 0x80);
pub const KVM_GET_REGS: u64 = ior(KVMIO, 0x81, size_of::<KvmRegs>() as u64);
pub const KVM_SET_REGS: u64 = iow(KVMIO, 0x82, size_of::<KvmRegs>() as u64);
pub const KVM_GET_SREGS: u64 = ior(KVMIO, 0x83, size_of::<KvmSregs>() as u64);
pub const KVM_SET_SREGS: u64 = iow(KVMIO, 0x84, size_of::<KvmSregs>() as u64);

pub mod cap {
    pub const IRQCHIP: u32 = 0;
    pub const HLT: u32 = 1;
    pub const USER_MEMORY: u32 = 3;
    pub const SET_TSS_ADDR: u32 = 4;
    pub const EXT_CPUID: u32 = 7;
    pub const NR_VCPUS: u32 = 9;
    pub const NR_MEMSLOTS: u32 = 10;
    pub const IRQFD: u32 = 32;
    pub const PIT2: u32 = 33;
    pub const IOEVENTFD: u32 = 36;
    pub const SET_IDENTITY_MAP_ADDR: u32 = 37;
    pub const ADJUST_CLOCK: u32 = 39;
    pub const VCPU_EVENTS: u32 = 41;
    pub const DEBUGREGS: u32 = 50;
    pub const XSAVE: u32 = 55;
    pub const XCRS: u32 = 56;
    pub const MAX_VCPUS: u32 = 66;
    pub const TSC_DEADLINE_TIMER: u32 = 72;
    pub const KVMCLOCK_CTRL: u32 = 76;
    pub const READONLY_MEM: u32 = 81;
    pub const IMMEDIATE_EXIT: u32 = 136;

    pub const ALL: &[(u32, &str)] = &[
        (IRQCHIP, "KVM_CAP_IRQCHIP"),
        (HLT, "KVM_CAP_HLT"),
        (USER_MEMORY, "KVM_CAP_USER_MEMORY"),
        (SET_TSS_ADDR, "KVM_CAP_SET_TSS_ADDR"),
        (EXT_CPUID, "KVM_CAP_EXT_CPUID"),
        (NR_VCPUS, "KVM_CAP_NR_VCPUS"),
        (NR_MEMSLOTS, "KVM_CAP_NR_MEMSLOTS"),
        (IRQFD, "KVM_CAP_IRQFD"),
        (PIT2, "KVM_CAP_PIT2"),
        (IOEVENTFD, "KVM_CAP_IOEVENTFD"),
        (SET_IDENTITY_MAP_ADDR, "KVM_CAP_SET_IDENTITY_MAP_ADDR"),
        (ADJUST_CLOCK, "KVM_CAP_ADJUST_CLOCK"),
        (VCPU_EVENTS, "KVM_CAP_VCPU_EVENTS"),
        (DEBUGREGS, "KVM_CAP_DEBUGREGS"),
        (XSAVE, "KVM_CAP_XSAVE"),
        (XCRS, "KVM_CAP_XCRS"),
        (MAX_VCPUS, "KVM_CAP_MAX_VCPUS"),
        (TSC_DEADLINE_TIMER, "KVM_CAP_TSC_DEADLINE_TIMER"),
        (KVMCLOCK_CTRL, "KVM_CAP_KVMCLOCK_CTRL"),
        (READONLY_MEM, "KVM_CAP_READONLY_MEM"),
        (IMMEDIATE_EXIT, "KVM_CAP_IMMEDIATE_EXIT"),
    ];

    pub fn name(id: u32) -> &'static str {
        ALL.iter()
            .find(|(c, _)| *c == id)
            .map(|(_, n)| *n)
            .unwrap_or("KVM_CAP_UNKNOWN")
    }
}

pub const KVM_EXIT_UNKNOWN: u32 = 0;
pub const KVM_EXIT_EXCEPTION: u32 = 1;
pub const KVM_EXIT_IO: u32 = 2;
pub const KVM_EXIT_HYPERCALL: u32 = 3;
pub const KVM_EXIT_DEBUG: u32 = 4;
pub const KVM_EXIT_HLT: u32 = 5;
pub const KVM_EXIT_MMIO: u32 = 6;
pub const KVM_EXIT_IRQ_WINDOW_OPEN: u32 = 7;
pub const KVM_EXIT_SHUTDOWN: u32 = 8;
pub const KVM_EXIT_FAIL_ENTRY: u32 = 9;
pub const KVM_EXIT_INTR: u32 = 10;
pub const KVM_EXIT_INTERNAL_ERROR: u32 = 17;
pub const KVM_EXIT_SYSTEM_EVENT: u32 = 24;

pub const KVM_EXIT_IO_IN: u8 = 0;
pub const KVM_EXIT_IO_OUT: u8 = 1;

pub const KVM_SYSTEM_EVENT_SHUTDOWN: u32 = 1;
pub const KVM_SYSTEM_EVENT_RESET: u32 = 2;
pub const KVM_SYSTEM_EVENT_CRASH: u32 = 3;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KvmRegs {
    pub rax: u64,
    pub rbx: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub rsi: u64,
    pub rdi: u64,
    pub rsp: u64,
    pub rbp: u64,
    pub r8: u64,
    pub r9: u64,
    pub r10: u64,
    pub r11: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
    pub rip: u64,
    pub rflags: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KvmSegment {
    pub base: u64,
    pub limit: u32,
    pub selector: u16,
    pub type_: u8,
    pub present: u8,
    pub dpl: u8,
    pub db: u8,
    pub s: u8,
    pub l: u8,
    pub g: u8,
    pub avl: u8,
    pub unusable: u8,
    pub padding: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KvmDtable {
    pub base: u64,
    pub limit: u16,
    pub padding: [u16; 3],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KvmSregs {
    pub cs: KvmSegment,
    pub ds: KvmSegment,
    pub es: KvmSegment,
    pub fs: KvmSegment,
    pub gs: KvmSegment,
    pub ss: KvmSegment,
    pub tr: KvmSegment,
    pub ldt: KvmSegment,
    pub gdt: KvmDtable,
    pub idt: KvmDtable,
    pub cr0: u64,
    pub cr2: u64,
    pub cr3: u64,
    pub cr4: u64,
    pub cr8: u64,
    pub efer: u64,
    pub apic_base: u64,
    pub interrupt_bitmap: [u64; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KvmUserspaceMemoryRegion {
    pub slot: u32,
    pub flags: u32,
    pub guest_phys_addr: u64,
    pub memory_size: u64,
    pub userspace_addr: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KvmRunIo {
    pub direction: u8,
    pub size: u8,
    pub port: u16,
    pub count: u32,
    pub data_offset: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KvmRunMmio {
    pub phys_addr: u64,
    pub data: [u8; 8],
    pub len: u32,
    pub is_write: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KvmRunFailEntry {
    pub hardware_entry_failure_reason: u64,
    pub cpu: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KvmRunInternal {
    pub suberror: u32,
    pub ndata: u32,
    pub data: [u64; 16],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KvmRunSystemEvent {
    pub kind: u32,
    pub ndata: u32,
    pub data: [u64; 16],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union KvmRunExit {
    pub io: KvmRunIo,
    pub mmio: KvmRunMmio,
    pub fail_entry: KvmRunFailEntry,
    pub internal: KvmRunInternal,
    pub system_event: KvmRunSystemEvent,
    pub padding: [u8; 256],
}

#[repr(C)]
pub struct KvmRun {
    pub request_interrupt_window: u8,
    pub immediate_exit: u8,
    pub padding1: [u8; 6],
    pub exit_reason: u32,
    pub ready_for_interrupt_injection: u8,
    pub if_flag: u8,
    pub flags: u16,
    pub cr8: u64,
    pub apic_base: u64,
    pub exit: KvmRunExit,
    pub kvm_valid_regs: u64,
    pub kvm_dirty_regs: u64,
}

pub const KVM_RUN_IMMEDIATE_EXIT_OFFSET: usize = 1;

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn struct_sizes_match_linux_abi() {
        assert_eq!(size_of::<KvmRegs>(), 144);
        assert_eq!(size_of::<KvmSegment>(), 24);
        assert_eq!(size_of::<KvmDtable>(), 16);
        assert_eq!(size_of::<KvmSregs>(), 312);
        assert_eq!(size_of::<KvmUserspaceMemoryRegion>(), 32);
        assert_eq!(size_of::<KvmRunIo>(), 16);
        assert_eq!(size_of::<KvmRunMmio>(), 24);
        assert_eq!(size_of::<KvmRunExit>(), 256);
    }

    #[test]
    fn kvm_run_field_offsets_match_linux_abi() {
        assert_eq!(offset_of!(KvmRun, immediate_exit), KVM_RUN_IMMEDIATE_EXIT_OFFSET);
        assert_eq!(offset_of!(KvmRun, exit_reason), 8);
        assert_eq!(offset_of!(KvmRun, cr8), 16);
        assert_eq!(offset_of!(KvmRun, exit), 32);
        assert_eq!(offset_of!(KvmRun, kvm_valid_regs), 288);
        assert_eq!(offset_of!(KvmRunMmio, len), 16);
        assert_eq!(offset_of!(KvmRunMmio, is_write), 20);
        assert_eq!(offset_of!(KvmSregs, gdt), 192);
        assert_eq!(offset_of!(KvmSregs, cr0), 224);
        assert_eq!(offset_of!(KvmSregs, interrupt_bitmap), 280);
    }

    #[test]
    fn ioctl_numbers_match_linux_headers() {
        assert_eq!(KVM_GET_API_VERSION, 0xAE00);
        assert_eq!(KVM_CREATE_VM, 0xAE01);
        assert_eq!(KVM_CHECK_EXTENSION, 0xAE03);
        assert_eq!(KVM_GET_VCPU_MMAP_SIZE, 0xAE04);
        assert_eq!(KVM_CREATE_VCPU, 0xAE41);
        assert_eq!(KVM_SET_USER_MEMORY_REGION, 0x4020_AE46);
        assert_eq!(KVM_SET_TSS_ADDR, 0xAE47);
        assert_eq!(KVM_RUN, 0xAE80);
        assert_eq!(KVM_GET_REGS, 0x8090_AE81);
        assert_eq!(KVM_SET_REGS, 0x4090_AE82);
        assert_eq!(KVM_GET_SREGS, 0x8138_AE83);
        assert_eq!(KVM_SET_SREGS, 0x4138_AE84);
    }

    #[test]
    fn capability_names_resolve() {
        assert_eq!(cap::name(cap::IMMEDIATE_EXIT), "KVM_CAP_IMMEDIATE_EXIT");
        assert_eq!(cap::name(9999), "KVM_CAP_UNKNOWN");
    }
}
