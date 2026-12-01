use nimesh_vmm::guests::TestGuest;
use nimesh_vmm::machine::{run_guest, GuestExit, MachineConfig};
use nimesh_vmm::testkit::require_kvm;
use std::time::Duration;

const TARGET: Duration = Duration::from_millis(200);

#[test]
fn median_time_to_first_guest_exit_is_under_target() {
    if !require_kvm("median_time_to_first_guest_exit_is_under_target") {
        return;
    }
    let image = TestGuest::Hello.image().unwrap();
    let mut samples: Vec<Duration> = (0..11)
        .map(|_| {
            let r = run_guest(MachineConfig::default(), &image).unwrap();
            assert_eq!(r.exit, GuestExit::ExitCode(0));
            r.timings.to_first_exit.unwrap()
        })
        .collect();
    samples.sort();
    let median = samples[samples.len() / 2];
    eprintln!("time to first guest exit: median {median:?}, min {:?}, max {:?}", samples[0], samples[samples.len() - 1]);
    assert!(median < TARGET, "median {median:?} exceeds {TARGET:?}");
}
