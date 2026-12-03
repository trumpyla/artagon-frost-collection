#![forbid(unsafe_code)]

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=FROST_COMPILE_FAIL_EXPECTED_PROBES");
    match std::env::var("FROST_COMPILE_FAIL_EXPECTED_PROBES") {
        Ok(raw) => {
            let values = raw
                .split('\n')
                .map(|s| s.trim_end_matches('\r'))
                .filter(|s| !s.is_empty())
                .map(|s| format!("{s:?}"))
                .collect::<Vec<_>>()
                .join(", ");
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
