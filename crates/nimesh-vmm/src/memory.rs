use nimesh_sys::os::Mmap;
use std::fmt;
use std::ptr;

pub const PAGE_SIZE: u64 = 4096;
pub const LEGACY_HOLE_START: u64 = 0xA_0000;
pub const LEGACY_HOLE_END: u64 = 0x10_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryError {
    Empty,
    ZeroSize { guest_addr: u64 },
    Unaligned { guest_addr: u64, size: u64 },
    Overlap { first: u64, second: u64 },
    TooLarge { guest_addr: u64, size: u64 },
    OutOfRange { addr: u64, len: usize },
    Map(String),
}

impl fmt::Display for MemoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MemoryError::Empty => write!(f, "no memory regions"),
            MemoryError::ZeroSize { guest_addr } => {
                write!(f, "region at 0x{guest_addr:x} has zero size")
            }
            MemoryError::Unaligned { guest_addr, size } => write!(
                f,
                "region at 0x{guest_addr:x} of 0x{size:x} bytes is not page aligned"
            ),
            MemoryError::Overlap { first, second } => {
                write!(f, "regions at 0x{first:x} and 0x{second:x} overlap")
            }
            MemoryError::TooLarge { guest_addr, size } => write!(
                f,
                "region at 0x{guest_addr:x} of 0x{size:x} bytes does not fit the address space"
            ),
            MemoryError::OutOfRange { addr, len } => write!(
                f,
                "access of {len} bytes at 0x{addr:x} is outside guest memory"
            ),
            MemoryError::Map(m) => write!(f, "cannot map guest memory: {m}"),
        }
    }
}

pub struct Region {
    guest_addr: u64,
    mmap: Mmap,
}

impl Region {
    pub fn guest_addr(&self) -> u64 {
        self.guest_addr
    }

    pub fn len(&self) -> u64 {
        self.mmap.len() as u64
    }

    pub fn is_empty(&self) -> bool {
        self.mmap.is_empty()
    }

    pub fn end(&self) -> u64 {
        self.guest_addr + self.len()
    }

    pub fn host_addr(&self) -> u64 {
        self.mmap.as_ptr() as u64
    }
}

pub struct GuestMemory {
    regions: Vec<Region>,
}

impl GuestMemory {
    pub fn pc_layout(total: u64) -> Vec<(u64, u64)> {
        if total <= LEGACY_HOLE_START {
            vec![(0, total)]
        } else {
            vec![
                (0, LEGACY_HOLE_START),
                (LEGACY_HOLE_END, total - LEGACY_HOLE_START),
            ]
        }
    }

    pub fn new(layout: &[(u64, u64)]) -> Result<GuestMemory, MemoryError> {
        if layout.is_empty() {
            return Err(MemoryError::Empty);
        }
        let mut sorted = layout.to_vec();
        sorted.sort_by_key(|(addr, _)| *addr);
        for &(guest_addr, size) in &sorted {
            if size == 0 {
                return Err(MemoryError::ZeroSize { guest_addr });
            }
            if guest_addr % PAGE_SIZE != 0 || size % PAGE_SIZE != 0 {
                return Err(MemoryError::Unaligned { guest_addr, size });
            }
            if guest_addr.checked_add(size).is_none() || size > usize::MAX as u64 {
                return Err(MemoryError::TooLarge { guest_addr, size });
            }
        }
        for pair in sorted.windows(2) {
            if pair[0].0 + pair[0].1 > pair[1].0 {
                return Err(MemoryError::Overlap {
                    first: pair[0].0,
                    second: pair[1].0,
                });
            }
        }
        let mut regions = Vec::with_capacity(sorted.len());
        for (guest_addr, size) in sorted {
            let mmap = Mmap::anonymous(size as usize).map_err(|e| MemoryError::Map(e.to_string()))?;
            regions.push(Region { guest_addr, mmap });
        }
        Ok(GuestMemory { regions })
    }

    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    pub fn total_size(&self) -> u64 {
        self.regions.iter().map(Region::len).sum()
    }

    fn locate(&self, addr: u64, len: usize) -> Result<*mut u8, MemoryError> {
        let out_of_range = MemoryError::OutOfRange { addr, len };
        let end = addr.checked_add(len as u64).ok_or(out_of_range.clone())?;
        let region = self
            .regions
            .iter()
            .find(|r| addr >= r.guest_addr && end <= r.end())
            .ok_or(out_of_range)?;
        let offset = (addr - region.guest_addr) as usize;
        Ok(unsafe { region.mmap.as_ptr().add(offset) })
    }

    pub fn write(&self, addr: u64, data: &[u8]) -> Result<(), MemoryError> {
        let dst = self.locate(addr, data.len())?;
        unsafe { ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len()) };
        Ok(())
    }

    pub fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), MemoryError> {
        let src = self.locate(addr, buf.len())?;
        unsafe { ptr::copy_nonoverlapping(src, buf.as_mut_ptr(), buf.len()) };
        Ok(())
    }

    pub fn read_vec(&self, addr: u64, len: usize) -> Result<Vec<u8>, MemoryError> {
        let mut buf = vec![0u8; len];
        self.read(addr, &mut buf)?;
        Ok(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_memory_is_one_region() {
        assert_eq!(GuestMemory::pc_layout(0x10000), vec![(0, 0x10000)]);
        assert_eq!(GuestMemory::pc_layout(LEGACY_HOLE_START), vec![(0, LEGACY_HOLE_START)]);
    }

    #[test]
    fn large_memory_skips_the_legacy_hole() {
        let layout = GuestMemory::pc_layout(2 << 20);
        assert_eq!(
            layout,
            vec![(0, LEGACY_HOLE_START), (LEGACY_HOLE_END, (2 << 20) - LEGACY_HOLE_START)]
        );
        let total: u64 = layout.iter().map(|(_, s)| s).sum();
        assert_eq!(total, 2 << 20);
    }

    #[test]
    fn round_trips_bytes_in_each_region() {
        let mem = GuestMemory::new(&GuestMemory::pc_layout(2 << 20)).unwrap();
        assert_eq!(mem.regions().len(), 2);
        assert_eq!(mem.total_size(), 2 << 20);
        mem.write(0x1000, b"nimesh").unwrap();
        mem.write(0x10_0010, &[1, 2, 3]).unwrap();
        assert_eq!(mem.read_vec(0x1000, 6).unwrap(), b"nimesh");
        assert_eq!(mem.read_vec(0x10_0010, 3).unwrap(), vec![1, 2, 3]);
        assert_eq!(mem.read_vec(0x2000, 4).unwrap(), vec![0; 4]);
    }

    #[test]
    fn rejects_accesses_in_the_hole_or_past_the_end() {
        let mem = GuestMemory::new(&GuestMemory::pc_layout(2 << 20)).unwrap();
        assert!(mem.write(0xB_8000, &[1]).is_err());
        assert!(mem.write(LEGACY_HOLE_START - 2, &[1, 2, 3, 4]).is_err());
        let top = mem.regions().last().unwrap().end();
        assert_eq!(top, LEGACY_HOLE_END + (2 << 20) - LEGACY_HOLE_START);
        assert!(mem.read_vec(top - 1, 1).is_ok());
        assert!(mem.read_vec(top, 1).is_err());
        assert!(mem.read_vec(top - 1, 2).is_err());
        assert!(mem.read_vec(u64::MAX, 2).is_err());
    }

    #[test]
    fn validates_layouts() {
        assert_eq!(GuestMemory::new(&[]).err(), Some(MemoryError::Empty));
        assert!(matches!(
            GuestMemory::new(&[(0, 0)]).err(),
            Some(MemoryError::ZeroSize { .. })
        ));
        assert!(matches!(
            GuestMemory::new(&[(0x10, 0x1000)]).err(),
            Some(MemoryError::Unaligned { .. })
        ));
        assert!(matches!(
            GuestMemory::new(&[(0, 0x2000), (0x1000, 0x1000)]).err(),
            Some(MemoryError::Overlap { .. })
        ));
        assert!(matches!(
            GuestMemory::new(&[(u64::MAX - 0xfff, 0x2000)]).err(),
            Some(MemoryError::TooLarge { .. })
        ));
    }
}
