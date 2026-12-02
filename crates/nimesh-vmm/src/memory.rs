use std::fmt;

pub const PAGE_SIZE: u64 = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryError {
    Empty,
    ZeroSize { guest_addr: u64 },
    Unaligned { guest_addr: u64, size: u64 },
    Overlap { first: u64, second: u64 },
    TooLarge { guest_addr: u64, size: u64 },
    OutOfRange { addr: u64, len: usize },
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
        }
    }
}

pub struct Region {
    guest_addr: u64,
    bytes: Box<[u8]>,
}

impl Region {
    pub fn guest_addr(&self) -> u64 {
        self.guest_addr
    }

    pub fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn end(&self) -> u64 {
        self.guest_addr + self.len()
    }
}

pub struct GuestMemory {
    regions: Vec<Region>,
}

impl GuestMemory {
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
            if guest_addr.checked_add(size).is_none() || size > isize::MAX as u64 {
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
        let regions = sorted
            .into_iter()
            .map(|(guest_addr, size)| Region {
                guest_addr,
                bytes: vec![0u8; size as usize].into_boxed_slice(),
            })
            .collect();
        Ok(GuestMemory { regions })
    }

    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    pub fn total_size(&self) -> u64 {
        self.regions.iter().map(Region::len).sum()
    }

    fn locate(&self, addr: u64, len: usize) -> Result<(usize, usize), MemoryError> {
        let out_of_range = MemoryError::OutOfRange { addr, len };
        let end = addr.checked_add(len as u64).ok_or(out_of_range.clone())?;
        let index = self
            .regions
            .iter()
            .position(|r| addr >= r.guest_addr && end <= r.end())
            .ok_or(out_of_range)?;
        Ok((index, (addr - self.regions[index].guest_addr) as usize))
    }

    pub fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), MemoryError> {
        let (index, offset) = self.locate(addr, data.len())?;
        self.regions[index].bytes[offset..offset + data.len()].copy_from_slice(data);
        Ok(())
    }

    pub fn read(&self, addr: u64, buf: &mut [u8]) -> Result<(), MemoryError> {
        let (index, offset) = self.locate(addr, buf.len())?;
        buf.copy_from_slice(&self.regions[index].bytes[offset..offset + buf.len()]);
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

    const RAM: u64 = 0x8000_0000;

    #[test]
    fn round_trips_bytes_in_each_region() {
        let mut mem = GuestMemory::new(&[(RAM, 0x10_0000), (0x1000, 0x1000)]).unwrap();
        assert_eq!(mem.regions().len(), 2);
        assert_eq!(mem.regions()[0].guest_addr(), 0x1000);
        assert_eq!(mem.total_size(), 0x10_1000);
        mem.write(RAM + 0x10, b"nimesh").unwrap();
        mem.write(0x1ffd, &[1, 2, 3]).unwrap();
        assert_eq!(mem.read_vec(RAM + 0x10, 6).unwrap(), b"nimesh");
        assert_eq!(mem.read_vec(0x1ffd, 3).unwrap(), vec![1, 2, 3]);
        assert_eq!(mem.read_vec(RAM + 0x2000, 4).unwrap(), vec![0; 4]);
    }

    #[test]
    fn rejects_accesses_between_regions_or_past_the_end() {
        let mut mem = GuestMemory::new(&[(0x1000, 0x1000), (RAM, 0x2000)]).unwrap();
        assert!(mem.write(0x4000, &[1]).is_err());
        assert!(mem.write(0x1ffe, &[1, 2, 3]).is_err());
        let top = mem.regions().last().unwrap().end();
        assert_eq!(top, RAM + 0x2000);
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
