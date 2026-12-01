use crate::kvm::Kvm;
use std::sync::OnceLock;

pub const REQUIRE_KVM_ENV: &str = "NIMESH_REQUIRE_KVM";

pub fn kvm_status() -> &'static Result<(), String> {
    static STATUS: OnceLock<Result<(), String>> = OnceLock::new();
    STATUS.get_or_init(|| Kvm::open().and_then(|k| k.validate()).map_err(|e| e.to_string()))
}

pub fn kvm_available() -> bool {
    kvm_status().is_ok()
}

pub fn kvm_required_by_env() -> bool {
    std::env::var(REQUIRE_KVM_ENV).map(|v| v == "1").unwrap_or(false)
}

pub fn require_kvm(test: &str) -> bool {
    match kvm_status() {
        Ok(()) => true,
        Err(reason) => {
            if kvm_required_by_env() {
                panic!("{test}: {REQUIRE_KVM_ENV}=1 but KVM is unavailable: {reason}");
            }
            eprintln!("SKIP {test}: KVM unavailable ({reason})");
            false
        }
    }
}
