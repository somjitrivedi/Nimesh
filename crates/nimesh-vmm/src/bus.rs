use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopRequest {
    ExitCode(u32),
    Reset,
}

pub trait Device: Send {
    fn read(&mut self, offset: u64, data: &mut [u8]);
    fn write(&mut self, offset: u64, data: &[u8]) -> Option<StopRequest>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Handled,
    Unhandled,
    Stop(StopRequest),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BusError {
    ZeroLength { base: u64 },
    Overflow { base: u64, len: u64 },
    Overlap { base: u64, len: u64, existing_base: u64, existing_len: u64 },
}

impl fmt::Display for BusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BusError::ZeroLength { base } => write!(f, "device at 0x{base:x} has zero length"),
            BusError::Overflow { base, len } => {
                write!(f, "device at 0x{base:x} with length 0x{len:x} overflows")
            }
            BusError::Overlap { base, len, existing_base, existing_len } => write!(
                f,
                "device 0x{base:x}+0x{len:x} overlaps device 0x{existing_base:x}+0x{existing_len:x}"
            ),
        }
    }
}

struct Entry {
    base: u64,
    len: u64,
    device: Arc<Mutex<dyn Device>>,
}

#[derive(Default)]
pub struct Bus {
    entries: Vec<Entry>,
}

fn lock<'a>(device: &'a Mutex<dyn Device + 'static>) -> MutexGuard<'a, dyn Device + 'static> {
    device.lock().unwrap_or_else(|p| p.into_inner())
}

impl Bus {
    pub fn new() -> Bus {
        Bus::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn insert(
        &mut self,
        base: u64,
        len: u64,
        device: Arc<Mutex<dyn Device>>,
    ) -> Result<(), BusError> {
        if len == 0 {
            return Err(BusError::ZeroLength { base });
        }
        let end = base.checked_add(len).ok_or(BusError::Overflow { base, len })?;
        if let Some(e) = self.entries.iter().find(|e| base < e.base + e.len && e.base < end) {
            return Err(BusError::Overlap {
                base,
                len,
                existing_base: e.base,
                existing_len: e.len,
            });
        }
        let pos = self.entries.partition_point(|e| e.base < base);
        self.entries.insert(pos, Entry { base, len, device });
        Ok(())
    }

    fn find(&self, addr: u64, len: usize) -> Option<(&Entry, u64)> {
        let idx = self.entries.partition_point(|e| e.base <= addr);
        let entry = self.entries.get(idx.checked_sub(1)?)?;
        let offset = addr - entry.base;
        if offset.checked_add(len as u64)? <= entry.len {
            Some((entry, offset))
        } else {
            None
        }
    }

    pub fn read(&self, addr: u64, data: &mut [u8]) -> bool {
        match self.find(addr, data.len()) {
            Some((entry, offset)) => {
                lock(&entry.device).read(offset, data);
                true
            }
            None => false,
        }
    }

    pub fn write(&self, addr: u64, data: &[u8]) -> Access {
        match self.find(addr, data.len()) {
            Some((entry, offset)) => match lock(&entry.device).write(offset, data) {
                Some(stop) => Access::Stop(stop),
                None => Access::Handled,
            },
            None => Access::Unhandled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Recorder {
        writes: Vec<(u64, Vec<u8>)>,
        stop_on: Option<u8>,
    }

    impl Device for Recorder {
        fn read(&mut self, offset: u64, data: &mut [u8]) {
            for (i, b) in data.iter_mut().enumerate() {
                *b = offset as u8 + i as u8;
            }
        }

        fn write(&mut self, offset: u64, data: &[u8]) -> Option<StopRequest> {
            self.writes.push((offset, data.to_vec()));
            match self.stop_on {
                Some(v) if data.first() == Some(&v) => Some(StopRequest::ExitCode(v as u32)),
                _ => None,
            }
        }
    }

    #[test]
    fn routes_accesses_by_address() {
        let a = Arc::new(Mutex::new(Recorder::default()));
        let b = Arc::new(Mutex::new(Recorder::default()));
        let mut bus = Bus::new();
        bus.insert(0x100, 0x10, b.clone()).unwrap();
        bus.insert(0x10, 0x8, a.clone()).unwrap();
        assert_eq!(bus.len(), 2);
        assert_eq!(bus.write(0x12, &[9]), Access::Handled);
        assert_eq!(bus.write(0x10f, &[7]), Access::Handled);
        assert_eq!(a.lock().unwrap().writes, vec![(2, vec![9])]);
        assert_eq!(b.lock().unwrap().writes, vec![(0xf, vec![7])]);
        let mut buf = [0u8; 2];
        assert!(bus.read(0x14, &mut buf));
        assert_eq!(buf, [4, 5]);
    }

    #[test]
    fn reports_unhandled_and_straddling_accesses() {
        let mut bus = Bus::new();
        bus.insert(0x10, 0x8, Arc::new(Mutex::new(Recorder::default()))).unwrap();
        assert_eq!(bus.write(0x0f, &[1]), Access::Unhandled);
        assert_eq!(bus.write(0x18, &[1]), Access::Unhandled);
        assert_eq!(bus.write(0x17, &[1, 2]), Access::Unhandled);
        let mut buf = [0u8; 1];
        assert!(!bus.read(0x40, &mut buf));
    }

    #[test]
    fn propagates_stop_requests() {
        let mut bus = Bus::new();
        let dev = Recorder { stop_on: Some(42), ..Recorder::default() };
        bus.insert(0xf4, 1, Arc::new(Mutex::new(dev))).unwrap();
        assert_eq!(bus.write(0xf4, &[1]), Access::Handled);
        assert_eq!(bus.write(0xf4, &[42]), Access::Stop(StopRequest::ExitCode(42)));
    }

    #[test]
    fn rejects_bad_ranges() {
        let mut bus = Bus::new();
        let dev = || Arc::new(Mutex::new(Recorder::default()));
        bus.insert(0x10, 0x10, dev()).unwrap();
        assert!(matches!(bus.insert(0x18, 0x10, dev()), Err(BusError::Overlap { .. })));
        assert!(matches!(bus.insert(0x08, 0x09, dev()), Err(BusError::Overlap { .. })));
        assert!(matches!(bus.insert(0x40, 0, dev()), Err(BusError::ZeroLength { .. })));
        assert!(matches!(bus.insert(u64::MAX, 2, dev()), Err(BusError::Overflow { .. })));
        bus.insert(0x20, 0x10, dev()).unwrap();
        bus.insert(0x08, 0x08, dev()).unwrap();
    }
}
