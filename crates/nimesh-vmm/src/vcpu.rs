use crate::error::{Error, Result};
use nimesh_sys::kvm::{self as k, KvmRegs, KvmRun, KvmSregs};
use nimesh_sys::os::{self, Mmap, OwnedFd, RawFd};
use std::mem::size_of;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;

pub const KICK_SIGNAL: i32 = os::SIGUSR2;
pub const RFLAGS_RESERVED: u64 = 0x2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VcpuExit {
    IoOut { port: u16, size: u8, data: Vec<u8> },
    IoIn { port: u16, size: u8, count: u32 },
    MmioRead { addr: u64, len: u32 },
    MmioWrite { addr: u64, data: Vec<u8> },
    Hlt,
    Shutdown,
    FailEntry { reason: u64, cpu: u32 },
    InternalError { suberror: u32 },
    SystemEvent { kind: u32 },
    Interrupted,
    Other(u32),
}

pub struct Vcpu {
    fd: OwnedFd,
    id: u32,
    run: Arc<Mmap>,
    thread: Arc<AtomicU64>,
}

fn immediate_exit(run: &Mmap) -> &AtomicU8 {
    unsafe { &*(run.as_ptr().add(k::KVM_RUN_IMMEDIATE_EXIT_OFFSET) as *const AtomicU8) }
}

impl Vcpu {
    pub(crate) fn new(vm_fd: RawFd, id: u32, run_size: usize) -> Result<Vcpu> {
        let raw = unsafe { os::ioctl(vm_fd, k::KVM_CREATE_VCPU, id as u64) }
            .map_err(|e| Error::kvm("KVM_CREATE_VCPU", e))?;
        let fd = unsafe { OwnedFd::from_raw(raw) };
        if run_size < size_of::<KvmRun>() {
            return Err(Error::Host(format!("kvm_run area of {run_size} bytes is too small")));
        }
        let run = Mmap::shared_fd(fd.raw(), run_size).map_err(|e| Error::kvm("mmap kvm_run", e))?;
        Ok(Vcpu {
            fd,
            id,
            run: Arc::new(run),
            thread: Arc::new(AtomicU64::new(0)),
        })
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn get_regs(&self) -> Result<KvmRegs> {
        let mut regs = KvmRegs::default();
        unsafe { os::ioctl_with_mut(self.fd.raw(), k::KVM_GET_REGS, &mut regs) }
            .map_err(|e| Error::kvm("KVM_GET_REGS", e))?;
        Ok(regs)
    }

    pub fn set_regs(&self, regs: &KvmRegs) -> Result<()> {
        unsafe { os::ioctl_with_ref(self.fd.raw(), k::KVM_SET_REGS, regs) }
            .map_err(|e| Error::kvm("KVM_SET_REGS", e))?;
        Ok(())
    }

    pub fn get_sregs(&self) -> Result<KvmSregs> {
        let mut sregs = KvmSregs::default();
        unsafe { os::ioctl_with_mut(self.fd.raw(), k::KVM_GET_SREGS, &mut sregs) }
            .map_err(|e| Error::kvm("KVM_GET_SREGS", e))?;
        Ok(sregs)
    }

    pub fn set_sregs(&self, sregs: &KvmSregs) -> Result<()> {
        unsafe { os::ioctl_with_ref(self.fd.raw(), k::KVM_SET_SREGS, sregs) }
            .map_err(|e| Error::kvm("KVM_SET_SREGS", e))?;
        Ok(())
    }

    pub fn setup_real_mode(&self, entry: u16, stack: u16) -> Result<()> {
        let mut sregs = self.get_sregs()?;
        for seg in [
            &mut sregs.cs,
            &mut sregs.ds,
            &mut sregs.es,
            &mut sregs.fs,
            &mut sregs.gs,
            &mut sregs.ss,
        ] {
            seg.base = 0;
            seg.selector = 0;
        }
        self.set_sregs(&sregs)?;
        self.set_regs(&KvmRegs {
            rip: entry as u64,
            rsp: stack as u64,
            rflags: RFLAGS_RESERVED,
            ..KvmRegs::default()
        })
    }

    fn run_struct(&self) -> &KvmRun {
        unsafe { &*(self.run.as_ptr() as *const KvmRun) }
    }

    fn run_struct_mut(&mut self) -> &mut KvmRun {
        unsafe { &mut *(self.run.as_ptr() as *mut KvmRun) }
    }

    fn run_bytes(&self, offset: usize, len: usize) -> Option<&[u8]> {
        let end = offset.checked_add(len)?;
        if end > self.run.len() {
            return None;
        }
        Some(unsafe { std::slice::from_raw_parts(self.run.as_ptr().add(offset), len) })
    }

    pub fn run(&mut self) -> Result<VcpuExit> {
        match unsafe { os::ioctl(self.fd.raw(), k::KVM_RUN, 0) } {
            Ok(_) => Ok(self.decode_exit()),
            Err(e) if matches!(e.raw_os_error(), Some(os::EINTR) | Some(os::EAGAIN)) => {
                immediate_exit(&self.run).store(0, Ordering::SeqCst);
                Ok(VcpuExit::Interrupted)
            }
            Err(e) => Err(Error::kvm("KVM_RUN", e)),
        }
    }

    fn decode_exit(&self) -> VcpuExit {
        let run = self.run_struct();
        match run.exit_reason {
            k::KVM_EXIT_IO => {
                let io = unsafe { run.exit.io };
                if io.direction == k::KVM_EXIT_IO_OUT {
                    let len = io.size as usize * io.count as usize;
                    let data = self
                        .run_bytes(io.data_offset as usize, len)
                        .map(<[u8]>::to_vec)
                        .unwrap_or_default();
                    VcpuExit::IoOut { port: io.port, size: io.size, data }
                } else {
                    VcpuExit::IoIn { port: io.port, size: io.size, count: io.count }
                }
            }
            k::KVM_EXIT_MMIO => {
                let mmio = unsafe { run.exit.mmio };
                let len = (mmio.len as usize).min(8);
                if mmio.is_write != 0 {
                    VcpuExit::MmioWrite { addr: mmio.phys_addr, data: mmio.data[..len].to_vec() }
                } else {
                    VcpuExit::MmioRead { addr: mmio.phys_addr, len: len as u32 }
                }
            }
            k::KVM_EXIT_HLT => VcpuExit::Hlt,
            k::KVM_EXIT_SHUTDOWN => VcpuExit::Shutdown,
            k::KVM_EXIT_FAIL_ENTRY => {
                let f = unsafe { run.exit.fail_entry };
                VcpuExit::FailEntry { reason: f.hardware_entry_failure_reason, cpu: f.cpu }
            }
            k::KVM_EXIT_INTERNAL_ERROR => {
                VcpuExit::InternalError { suberror: unsafe { run.exit.internal.suberror } }
            }
            k::KVM_EXIT_SYSTEM_EVENT => {
                VcpuExit::SystemEvent { kind: unsafe { run.exit.system_event.kind } }
            }
            k::KVM_EXIT_INTR => VcpuExit::Interrupted,
            other => VcpuExit::Other(other),
        }
    }

    pub fn set_io_in_data(&mut self, data: &[u8]) {
        let io = unsafe { self.run_struct().exit.io };
        let len = data.len().min(io.size as usize * io.count as usize);
        let offset = io.data_offset as usize;
        if offset.checked_add(len).map_or(true, |end| end > self.run.len()) {
            return;
        }
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), self.run.as_ptr().add(offset), len) };
    }

    pub fn set_mmio_read_data(&mut self, data: &[u8]) {
        let run = self.run_struct_mut();
        let mmio = unsafe { &mut run.exit.mmio };
        let n = data.len().min(mmio.len as usize).min(8);
        mmio.data[..n].copy_from_slice(&data[..n]);
    }

    pub fn kicker(&self) -> Kicker {
        Kicker { run: Arc::clone(&self.run), thread: Arc::clone(&self.thread) }
    }

    pub fn bind_current_thread(&self) {
        self.thread.store(os::current_thread(), Ordering::SeqCst);
    }

    pub fn unbind_thread(&self) {
        self.thread.store(0, Ordering::SeqCst);
    }
}

#[derive(Clone)]
pub struct Kicker {
    run: Arc<Mmap>,
    thread: Arc<AtomicU64>,
}

impl Kicker {
    pub fn kick(&self) {
        immediate_exit(&self.run).store(1, Ordering::SeqCst);
        let thread = self.thread.load(Ordering::SeqCst);
        if thread != 0 {
            let _ = os::signal_thread(thread, KICK_SIGNAL);
        }
    }
}
