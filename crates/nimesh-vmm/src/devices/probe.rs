use crate::bus::{Device, StopRequest};
use std::sync::{Arc, Mutex};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ProbeLog {
    pub writes: Vec<(u64, Vec<u8>)>,
    pub reads: Vec<(u64, usize)>,
}

pub struct MmioProbe {
    log: Arc<Mutex<ProbeLog>>,
    reply: u8,
}

impl MmioProbe {
    pub fn new(reply: u8) -> MmioProbe {
        MmioProbe {
            log: Arc::new(Mutex::new(ProbeLog::default())),
            reply,
        }
    }

    pub fn log(&self) -> Arc<Mutex<ProbeLog>> {
        Arc::clone(&self.log)
    }
}

impl Device for MmioProbe {
    fn read(&mut self, offset: u64, data: &mut [u8]) {
        self.log.lock().unwrap_or_else(|p| p.into_inner()).reads.push((offset, data.len()));
        data.fill(self.reply);
    }

    fn write(&mut self, offset: u64, data: &[u8]) -> Option<StopRequest> {
        self.log
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .writes
            .push((offset, data.to_vec()));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_accesses_and_replies() {
        let mut p = MmioProbe::new(b'N');
        let log = p.log();
        assert_eq!(p.write(4, &[1, 2]), None);
        let mut buf = [0u8; 3];
        p.read(8, &mut buf);
        assert_eq!(buf, [b'N'; 3]);
        let log = log.lock().unwrap();
        assert_eq!(log.writes, vec![(4, vec![1, 2])]);
        assert_eq!(log.reads, vec![(8, 3)]);
    }
}
