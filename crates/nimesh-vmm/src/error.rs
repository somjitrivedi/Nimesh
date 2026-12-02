use crate::bus::BusError;
use crate::memory::MemoryError;
use std::fmt;

#[derive(Debug)]
pub enum Error {
    Memory(MemoryError),
    Bus(BusError),
    Config(String),
    Host(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Memory(e) => write!(f, "guest memory: {e}"),
            Error::Bus(e) => write!(f, "device bus: {e}"),
            Error::Config(m) => write!(f, "invalid configuration: {m}"),
            Error::Host(m) => write!(f, "host: {m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<MemoryError> for Error {
    fn from(e: MemoryError) -> Error {
        Error::Memory(e)
    }
}

impl From<BusError> for Error {
    fn from(e: BusError) -> Error {
        Error::Bus(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
