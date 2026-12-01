use crate::error::{Error, Result};
use crate::kvm::Kvm;
use crate::memory::GuestMemory;
use crate::vcpu::Vcpu;
use nimesh_sys::kvm::{self as k, KvmUserspaceMemoryRegion};
use nimesh_sys::os::{self, OwnedFd};

pub const TSS_ADDRESS: u64 = 0xfffb_d000;

pub struct Vm {
    fd: OwnedFd,
    memory: GuestMemory,
    run_size: usize,
}

impl Vm {
    pub fn new(kvm: &Kvm, memory: GuestMemory) -> Result<Vm> {
        let run_size = kvm.vcpu_mmap_size()?;
        let raw = unsafe { os::ioctl(kvm.raw_fd(), k::KVM_CREATE_VM, 0) }
            .map_err(|e| Error::kvm("KVM_CREATE_VM", e))?;
        let vm = Vm {
            fd: unsafe { OwnedFd::from_raw(raw) },
            memory,
            run_size,
        };
        unsafe { os::ioctl(vm.fd.raw(), k::KVM_SET_TSS_ADDR, TSS_ADDRESS) }
            .map_err(|e| Error::kvm("KVM_SET_TSS_ADDR", e))?;
        for (slot, region) in vm.memory.regions().iter().enumerate() {
            let r = KvmUserspaceMemoryRegion {
                slot: slot as u32,
                flags: 0,
                guest_phys_addr: region.guest_addr(),
                memory_size: region.len(),
                userspace_addr: region.host_addr(),
            };
            unsafe { os::ioctl_with_ref(vm.fd.raw(), k::KVM_SET_USER_MEMORY_REGION, &r) }
                .map_err(|e| Error::kvm("KVM_SET_USER_MEMORY_REGION", e))?;
        }
        Ok(vm)
    }

    pub fn memory(&self) -> &GuestMemory {
        &self.memory
    }

    pub fn create_vcpu(&self, id: u32) -> Result<Vcpu> {
        Vcpu::new(self.fd.raw(), id, self.run_size)
    }
}
