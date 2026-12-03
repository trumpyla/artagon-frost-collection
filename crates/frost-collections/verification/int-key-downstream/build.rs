#![forbid(unsafe_code)]

fn is_valid_probe_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=FROST_COMPILE_FAIL_EXPECTED_PROBES");
    match std::env::var("FROST_COMPILE_FAIL_EXPECTED_PROBES") {
        Ok(raw) => {
            let mut formatted = Vec::new();
            for entry in raw
                .split('\n')
                .map(|s| s.trim_end_matches('\r'))
                .filter(|s| !s.is_empty())
            {
                assert!(
                    is_valid_probe_name(entry),
                    "FROST_COMPILE_FAIL_EXPECTED_PROBES entry {entry:?} must match ^[A-Za-z0-9_]+$"
                );
                formatted.push(format!("{entry:?}"));
            }
            let values = formatted.join(", ");
            println!("cargo::rustc-check-cfg=cfg(frost_compile_fail_probe, values({values}))");
        }
        Err(std::env::VarError::NotPresent) => {
            println!("cargo::rustc-check-cfg=cfg(frost_compile_fail_probe, values(any()))");
        }
        Err(std::env::VarError::NotUnicode(_)) => {
            panic!("FROST_COMPILE_FAIL_EXPECTED_PROBES must be valid UTF-8");
        }
    }
}
