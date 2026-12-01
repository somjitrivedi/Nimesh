use nimesh_vmm::guests::TestGuest;
use nimesh_vmm::machine::{run_guest, GuestExit, MachineConfig};
use nimesh_vmm::testkit::require_kvm;

fn open_fds() -> usize {
    std::fs::read_dir("/proc/self/fd").map(|d| d.count()).unwrap_or(0)
}

#[test]
fn repeated_machines_release_their_file_descriptors() {
    if !require_kvm("repeated_machines_release_their_file_descriptors") {
        return;
    }
    let image = TestGuest::Hello.image().unwrap();
    let warm = run_guest(MachineConfig::default(), &image).unwrap();
    assert_eq!(warm.exit, GuestExit::ExitCode(0));
    let before = open_fds();
    for _ in 0..50 {
        let r = run_guest(MachineConfig::default(), &image).unwrap();
        assert_eq!(r.exit, GuestExit::ExitCode(0));
    }
    let after = open_fds();
    assert!(after <= before + 1, "fds before {before}, after {after}");
}
