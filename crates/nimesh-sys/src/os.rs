use std::io;
use std::ptr::NonNull;

pub type RawFd = i32;

pub const O_RDWR: i32 = 2;
pub const O_CLOEXEC: i32 = 0o2000000;
pub const EINTR: i32 = 4;
pub const EAGAIN: i32 = 11;
pub const SIGUSR2: i32 = 12;

#[cfg(target_os = "linux")]
mod ffi {
    use std::os::raw::{c_char, c_int, c_long, c_ulong, c_void};

    extern "C" {
        pub fn open(path: *const c_char, flags: c_int, ...) -> c_int;
        pub fn close(fd: c_int) -> c_int;
        pub fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
        pub fn mmap(
            addr: *mut c_void,
            len: usize,
            prot: c_int,
            flags: c_int,
            fd: c_int,
            offset: c_long,
        ) -> *mut c_void;
        pub fn munmap(addr: *mut c_void, len: usize) -> c_int;
        pub fn getuid() -> u32;
        pub fn geteuid() -> u32;
        pub fn getgroups(size: c_int, list: *mut u32) -> c_int;
        pub fn pthread_self() -> c_ulong;
        pub fn pthread_kill(thread: c_ulong, sig: c_int) -> c_int;
        pub fn signal(signum: c_int, handler: usize) -> usize;
    }
}

#[cfg(not(target_os = "linux"))]
fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "this operation requires Linux with KVM",
    )
}

#[derive(Debug)]
pub struct OwnedFd(RawFd);

impl OwnedFd {
    pub unsafe fn from_raw(fd: RawFd) -> OwnedFd {
        OwnedFd(fd)
    }

    pub fn raw(&self) -> RawFd {
        self.0
    }
}

impl Drop for OwnedFd {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        unsafe {
            ffi::close(self.0);
        }
    }
}

pub fn open(path: &str, flags: i32) -> io::Result<OwnedFd> {
    #[cfg(target_os = "linux")]
    {
        let c = std::ffi::CString::new(path)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))?;
        let fd = unsafe { ffi::open(c.as_ptr(), flags) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedFd(fd))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (path, flags);
        Err(unsupported())
    }
}

pub unsafe fn ioctl(fd: RawFd, request: u64, arg: u64) -> io::Result<i32> {
    #[cfg(target_os = "linux")]
    {
        let rc = ffi::ioctl(
            fd,
            request as std::os::raw::c_ulong,
            arg as std::os::raw::c_ulong,
        );
        if rc < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(rc)
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (fd, request, arg);
        Err(unsupported())
    }
}

pub unsafe fn ioctl_with_ref<T>(fd: RawFd, request: u64, arg: &T) -> io::Result<i32> {
    ioctl(fd, request, arg as *const T as u64)
}

pub unsafe fn ioctl_with_mut<T>(fd: RawFd, request: u64, arg: &mut T) -> io::Result<i32> {
    ioctl(fd, request, arg as *mut T as u64)
}

pub struct Mmap {
    ptr: NonNull<u8>,
    len: usize,
}

unsafe impl Send for Mmap {}
unsafe impl Sync for Mmap {}

impl Mmap {
    pub fn anonymous(len: usize) -> io::Result<Mmap> {
        if len == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "zero-length mapping",
            ));
        }
        imp::anonymous(len).map(|ptr| Mmap { ptr, len })
    }

    pub fn shared_fd(fd: RawFd, len: usize) -> io::Result<Mmap> {
        if len == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "zero-length mapping",
            ));
        }
        imp::shared_fd(fd, len).map(|ptr| Mmap { ptr, len })
    }

    pub fn as_ptr(&self) -> *mut u8 {
        self.ptr.as_ptr()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Drop for Mmap {
    fn drop(&mut self) {
        imp::unmap(self.ptr, self.len);
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::ffi;
    use std::io;
    use std::os::raw::c_void;
    use std::ptr::{null_mut, NonNull};

    const PROT_READ: i32 = 1;
    const PROT_WRITE: i32 = 2;
    const MAP_SHARED: i32 = 0x01;
    const MAP_PRIVATE: i32 = 0x02;
    const MAP_ANONYMOUS: i32 = 0x20;
    const MAP_NORESERVE: i32 = 0x4000;

    fn check(p: *mut c_void) -> io::Result<NonNull<u8>> {
        if p as isize == -1 {
            return Err(io::Error::last_os_error());
        }
        NonNull::new(p as *mut u8)
            .ok_or_else(|| io::Error::new(io::ErrorKind::Other, "mmap returned null"))
    }

    pub fn anonymous(len: usize) -> io::Result<NonNull<u8>> {
        let p = unsafe {
            ffi::mmap(
                null_mut(),
                len,
                PROT_READ | PROT_WRITE,
                MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE,
                -1,
                0,
            )
        };
        check(p)
    }

    pub fn shared_fd(fd: i32, len: usize) -> io::Result<NonNull<u8>> {
        let p = unsafe { ffi::mmap(null_mut(), len, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0) };
        check(p)
    }

    pub fn unmap(ptr: NonNull<u8>, len: usize) {
        unsafe {
            ffi::munmap(ptr.as_ptr() as *mut c_void, len);
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use std::alloc::{alloc_zeroed, dealloc, Layout};
    use std::io;
    use std::ptr::NonNull;

    const ALIGN: usize = 4096;

    pub fn anonymous(len: usize) -> io::Result<NonNull<u8>> {
        let layout = Layout::from_size_align(len, ALIGN)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
        let p = unsafe { alloc_zeroed(layout) };
        NonNull::new(p).ok_or_else(|| io::Error::new(io::ErrorKind::OutOfMemory, "allocation failed"))
    }

    pub fn shared_fd(_fd: i32, _len: usize) -> io::Result<NonNull<u8>> {
        Err(super::unsupported())
    }

    pub fn unmap(ptr: NonNull<u8>, len: usize) {
        unsafe { dealloc(ptr.as_ptr(), Layout::from_size_align_unchecked(len, ALIGN)) }
    }
}

pub fn current_thread() -> u64 {
    #[cfg(target_os = "linux")]
    {
        unsafe { ffi::pthread_self() as u64 }
    }
    #[cfg(not(target_os = "linux"))]
    {
        0
    }
}

pub fn signal_thread(thread: u64, sig: i32) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        let rc = unsafe { ffi::pthread_kill(thread as std::os::raw::c_ulong, sig) };
        if rc != 0 {
            return Err(io::Error::from_raw_os_error(rc));
        }
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (thread, sig);
        Err(unsupported())
    }
}

pub fn install_noop_signal_handler(sig: i32) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        extern "C" fn noop(_: std::os::raw::c_int) {}
        let handler = noop as extern "C" fn(std::os::raw::c_int) as usize;
        let prev = unsafe { ffi::signal(sig, handler) };
        if prev == usize::MAX {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = sig;
        Err(unsupported())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ids {
    pub uid: u32,
    pub euid: u32,
    pub groups: Vec<u32>,
}

pub fn ids() -> Option<Ids> {
    #[cfg(target_os = "linux")]
    {
        unsafe {
            let n = ffi::getgroups(0, std::ptr::null_mut());
            let mut groups = vec![0u32; n.max(0) as usize];
            let m = if n > 0 {
                ffi::getgroups(n, groups.as_mut_ptr())
            } else {
                0
            };
            groups.truncate(m.max(0) as usize);
            Some(Ids {
                uid: ffi::getuid(),
                euid: ffi::geteuid(),
                groups,
            })
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anonymous_mapping_is_zeroed_and_writable() {
        let m = Mmap::anonymous(8192).unwrap();
        assert_eq!(m.len(), 8192);
        assert_eq!(m.as_ptr() as usize % 4096, 0);
        unsafe {
            assert_eq!(*m.as_ptr().add(4000), 0);
            *m.as_ptr().add(4000) = 7;
            assert_eq!(*m.as_ptr().add(4000), 7);
        }
    }

    #[test]
    fn zero_length_mapping_is_rejected() {
        assert!(Mmap::anonymous(0).is_err());
    }

    #[test]
    fn opening_a_missing_device_fails() {
        assert!(open("/nonexistent/nimesh-device", O_RDWR | O_CLOEXEC).is_err());
    }
}
