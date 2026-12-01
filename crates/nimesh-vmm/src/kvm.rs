use crate::error::{Error, Result};
use crate::memory::GuestMemory;
use crate::vm::Vm;
use nimesh_sys::kvm::{self as k, cap};
use nimesh_sys::os::{self, OwnedFd, RawFd};

pub const DEFAULT_KVM_DEVICE: &str = "/dev/kvm";

pub const REQUIRED_CAPS: &[u32] = &[cap::USER_MEMORY, cap::SET_TSS_ADDR, cap::IMMEDIATE_EXIT];

pub const LATER_PHASE_CAPS: &[u32] = &[
    cap::IRQCHIP,
    cap::PIT2,
    cap::EXT_CPUID,
    cap::IRQFD,
    cap::IOEVENTFD,
    cap::ADJUST_CLOCK,
    cap::KVMCLOCK_CTRL,
    cap::VCPU_EVENTS,
    cap::XSAVE,
    cap::XCRS,
    cap::TSC_DEADLINE_TIMER,
    cap::READONLY_MEM,
];

pub struct Kvm {
    fd: OwnedFd,
}

impl Kvm {
    pub fn open() -> Result<Kvm> {
        Kvm::open_path(DEFAULT_KVM_DEVICE)
    }

    pub fn open_path(path: &str) -> Result<Kvm> {
        let fd = os::open(path, os::O_RDWR | os::O_CLOEXEC)
            .map_err(|e| Error::kvm("open KVM device", e))?;
        Ok(Kvm { fd })
    }

    pub(crate) fn raw_fd(&self) -> RawFd {
        self.fd.raw()
    }

    pub fn api_version(&self) -> Result<i32> {
        unsafe { os::ioctl(self.fd.raw(), k::KVM_GET_API_VERSION, 0) }
            .map_err(|e| Error::kvm("KVM_GET_API_VERSION", e))
    }

    pub fn check_extension(&self, capability: u32) -> Result<i32> {
        unsafe { os::ioctl(self.fd.raw(), k::KVM_CHECK_EXTENSION, capability as u64) }
            .map_err(|e| Error::kvm("KVM_CHECK_EXTENSION", e))
    }

    pub fn vcpu_mmap_size(&self) -> Result<usize> {
        unsafe { os::ioctl(self.fd.raw(), k::KVM_GET_VCPU_MMAP_SIZE, 0) }
            .map(|n| n as usize)
            .map_err(|e| Error::kvm("KVM_GET_VCPU_MMAP_SIZE", e))
    }

    pub fn validate(&self) -> Result<()> {
        let version = self.api_version()?;
        if version != k::KVM_API_VERSION {
            return Err(Error::ApiVersion(version));
        }
        for &c in REQUIRED_CAPS {
            if self.check_extension(c)? <= 0 {
                return Err(Error::MissingCapability(cap::name(c)));
            }
        }
        Ok(())
    }

    pub fn create_vm(&self, memory: GuestMemory) -> Result<Vm> {
        Vm::new(self, memory)
    }
}
