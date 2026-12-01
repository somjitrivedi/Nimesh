use nimesh_vmm::devices::probe::MmioProbe;
use nimesh_vmm::guests::{
    TestGuest, HELLO_MESSAGE, MMIO_READ_OFFSET, MMIO_WRITE_VALUE, POKE_ADDR, POKE_BYTES, TEST_MMIO_BASE, TEST_MMIO_LEN,
};
use nimesh_vmm::machine::{GuestExit, Machine, MachineConfig, RunReport};
use nimesh_vmm::testkit::require_kvm;
use nimesh_vmm::Error;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

fn config() -> MachineConfig {
    MachineConfig { timeout: Some(Duration::from_secs(10)), ..MachineConfig::default() }
}

fn boot(guest: TestGuest, config: MachineConfig) -> (Machine, RunReport) {
    let mut machine = Machine::new(config).expect("create machine");
    machine.load(&guest.image().expect("assemble")).expect("load");
    let report = machine.run().expect("run");
    (machine, report)
}

#[test]
fn hello_guest_prints_and_exits_zero() {
    if !require_kvm("hello_guest_prints_and_exits_zero") {
        return;
    }
    let (_, r) = boot(TestGuest::Hello, config());
    assert_eq!(r.exit, GuestExit::ExitCode(0));
    assert_eq!(r.serial_text(), HELLO_MESSAGE);
    assert_eq!(r.exits.io_out as usize, HELLO_MESSAGE.len() + 1);
    assert_eq!(r.exits.unhandled, 0);
    let first = r.timings.to_first_exit.expect("first exit recorded");
    assert!(first <= r.timings.total);
}

#[test]
fn exit_codes_reach_the_host() {
    if !require_kvm("exit_codes_reach_the_host") {
        return;
    }
    for code in [1u8, 42, 255] {
        let (_, r) = boot(TestGuest::Exit(code), config());
        assert_eq!(r.exit, GuestExit::ExitCode(code as u32));
        assert!(!r.exit.is_success());
    }
}

#[test]
fn halt_guest_stops_as_halted() {
    if !require_kvm("halt_guest_stops_as_halted") {
        return;
    }
    let (_, r) = boot(TestGuest::Halt, config());
    assert_eq!(r.exit, GuestExit::Halted);
    assert_eq!(r.exits.hlt, 1);
}

#[test]
fn echo_guest_round_trips_serial_input() {
    if !require_kvm("echo_guest_round_trips_serial_input") {
        return;
    }
    let input = b"ping\nnimesh\n".to_vec();
    let (_, r) = boot(TestGuest::Echo, MachineConfig { serial_input: input.clone(), ..config() });
    assert_eq!(r.exit, GuestExit::ExitCode(0));
    assert_eq!(r.serial, input);
    assert!(r.exits.io_in as usize >= input.len() * 2);

    let (_, empty) = boot(TestGuest::Echo, config());
    assert_eq!(empty.exit, GuestExit::ExitCode(0));
    assert!(empty.serial.is_empty());
}

#[test]
fn mmio_accesses_reach_a_registered_device() {
    if !require_kvm("mmio_accesses_reach_a_registered_device") {
        return;
    }
    let probe = MmioProbe::new(b'N');
    let log = probe.log();
    let mut machine = Machine::new(config()).unwrap();
    machine.add_mmio_device(TEST_MMIO_BASE, TEST_MMIO_LEN, Arc::new(Mutex::new(probe))).unwrap();
    machine.load(&TestGuest::Mmio.image().unwrap()).unwrap();
    let r = machine.run().unwrap();
    assert_eq!(r.exit, GuestExit::ExitCode(0));
    assert_eq!(r.serial, b"N");
    let log = log.lock().unwrap();
    assert_eq!(log.writes, vec![(0, vec![MMIO_WRITE_VALUE])]);
    assert_eq!(log.reads, vec![(MMIO_READ_OFFSET as u64, 1)]);
    assert_eq!((r.exits.mmio_write, r.exits.mmio_read), (1, 1));
}

#[test]
fn unclaimed_mmio_reads_all_ones() {
    if !require_kvm("unclaimed_mmio_reads_all_ones") {
        return;
    }
    let (_, r) = boot(TestGuest::Mmio, config());
    assert_eq!(r.exit, GuestExit::ExitCode(0));
    assert_eq!(r.serial, vec![0xff]);
    assert_eq!(r.exits.unhandled, 2);
}

#[test]
fn spinning_guest_is_stopped_by_the_timeout() {
    if !require_kvm("spinning_guest_is_stopped_by_the_timeout") {
        return;
    }
    let started = Instant::now();
    let (_, r) = boot(
        TestGuest::Spin,
        MachineConfig { timeout: Some(Duration::from_millis(150)), ..MachineConfig::default() },
    );
    let elapsed = started.elapsed();
    assert_eq!(r.exit, GuestExit::TimedOut);
    assert!(r.exits.interrupted >= 1);
    assert!(elapsed >= Duration::from_millis(150), "{elapsed:?}");
    assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
}

#[test]
fn guest_memory_writes_are_visible_to_the_host() {
    if !require_kvm("guest_memory_writes_are_visible_to_the_host") {
        return;
    }
    let (machine, r) = boot(TestGuest::Poke, config());
    assert_eq!(r.exit, GuestExit::ExitCode(0));
    assert_eq!(machine.memory().read_vec(POKE_ADDR as u64, 2).unwrap(), POKE_BYTES.to_vec());
}

#[test]
fn large_memory_layout_still_boots() {
    if !require_kvm("large_memory_layout_still_boots") {
        return;
    }
    let (machine, r) = boot(TestGuest::Hello, MachineConfig { memory_bytes: 512 << 20, ..config() });
    assert_eq!(r.exit, GuestExit::ExitCode(0));
    assert_eq!(machine.memory().regions().len(), 2);
    assert_eq!(machine.memory().total_size(), 512 << 20);
}

#[test]
fn machines_run_once_and_need_a_guest() {
    if !require_kvm("machines_run_once_and_need_a_guest") {
        return;
    }
    let mut empty = Machine::new(config()).unwrap();
    assert!(matches!(empty.run(), Err(Error::Config(_))));

    let (mut machine, _) = boot(TestGuest::Halt, config());
    assert!(matches!(machine.run(), Err(Error::Config(_))));
    assert!(matches!(machine.load(&TestGuest::Halt.image().unwrap()), Err(Error::Config(_))));
}

#[test]
fn oversized_or_misplaced_images_are_rejected() {
    if !require_kvm("oversized_or_misplaced_images_are_rejected") {
        return;
    }
    let mut machine = Machine::new(config()).unwrap();
    let mut image = TestGuest::Hello.image().unwrap();
    image.code = vec![0x90; 0x8000];
    assert!(matches!(machine.load(&image), Err(Error::Config(_))));
    let mut image = TestGuest::Hello.image().unwrap();
    image.entry = 0x500;
    assert!(matches!(machine.load(&image), Err(Error::Config(_))));
}

#[test]
fn parallel_machines_keep_their_own_kicks() {
    if !require_kvm("parallel_machines_keep_their_own_kicks") {
        return;
    }
    let handles: Vec<_> = (0..4)
        .map(|i| {
            thread::spawn(move || {
                if i % 2 == 0 {
                    let (_, r) = boot(TestGuest::Spin, MachineConfig { timeout: Some(Duration::from_millis(100)), ..MachineConfig::default() });
                    r.exit
                } else {
                    let (_, r) = boot(TestGuest::Hello, config());
                    r.exit
                }
            })
        })
        .collect();
    for (i, h) in handles.into_iter().enumerate() {
        let exit = h.join().unwrap();
        if i % 2 == 0 {
            assert_eq!(exit, GuestExit::TimedOut);
        } else {
            assert_eq!(exit, GuestExit::ExitCode(0));
        }
    }
}
