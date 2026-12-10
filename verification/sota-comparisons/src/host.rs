use std::{
    env, fs,
    io::{self, Write},
    path::Path,
    process::Command,
};

use frost_test_support::bench_workloads::MIN_LLC_BYTES;

const UNKNOWN: &str = "unknown";

pub(super) struct Llc {
    pub(super) bytes: usize,
    source: &'static str,
}

pub(super) struct Host {
    os: &'static str,
    arch: &'static str,
    kernel: Option<String>,
    model: Option<String>,
    cpu: Option<String>,
    parallelism: Option<usize>,
    affinity: Option<String>,
    pub(super) llc: Option<Llc>,
}

impl Host {
    pub(super) fn detect(override_bytes: Option<&str>) -> Result<Self, String> {
        let (model, cpu, detected_llc) = match env::consts::OS {
            "macos" => (
                output("sysctl", &["-n", "hw.model"]),
                output("sysctl", &["-n", "machdep.cpu.brand_string"]),
                output("sysctl", &["-n", "hw.l3cachesize"])
                    .and_then(|raw| raw.parse().ok())
                    .map(|bytes| Llc {
                        bytes,
                        source: "sysctl:hw.l3cachesize",
                    }),
            ),
            "linux" => (
                fs::read_to_string("/sys/devices/virtual/dmi/id/product_name").ok(),
                linux_cpu(),
                linux_llc(Path::new("/sys/devices/system/cpu/cpu0/cache")),
            ),
            _ => (None, None, None),
        };
        let llc = match override_bytes {
            Some(raw) => Some(Llc {
                bytes: raw
                    .trim()
                    .parse()
                    .ok()
                    .filter(|bytes| valid_llc(*bytes))
                    .ok_or("FROST_BENCH_LLC_BYTES must be a representable LLC size >= 65536")?,
                source: "operator:FROST_BENCH_LLC_BYTES",
            }),
            None => detected_llc.filter(|llc| valid_llc(llc.bytes)),
        };
        Ok(Self {
            os: env::consts::OS,
            arch: env::consts::ARCH,
            kernel: output("uname", &["-r"]),
            model,
            cpu,
            parallelism: std::thread::available_parallelism().ok().map(|n| n.get()),
            affinity: env::var("FROST_BENCH_CPU_AFFINITY").ok(),
            llc,
        })
    }

    pub(super) fn emit(
        &self,
        out: &mut impl Write,
        rounds: usize,
        evicting: bool,
    ) -> io::Result<()> {
        let parallelism = self.parallelism.map(|n| n.to_string());
        let llc_bytes = self.llc.as_ref().map(|llc| llc.bytes.to_string());
        let eviction_bytes = self.llc.as_ref().filter(|_| evicting).map(|llc| {
            (llc.bytes * 2)
                .next_multiple_of(size_of::<u64>())
                .to_string()
        });
        for (key, value) in [
            ("schema", Some("frost-sota/1")),
            ("os", Some(self.os)),
            ("arch", Some(self.arch)),
            ("kernel", self.kernel.as_deref()),
            ("host_model", self.model.as_deref()),
            ("cpu", self.cpu.as_deref()),
            ("parallelism", parallelism.as_deref()),
            ("cpu_affinity", self.affinity.as_deref()),
            ("llc_bytes", llc_bytes.as_deref()),
            ("llc_source", self.llc.as_ref().map(|llc| llc.source)),
            ("eviction_bytes", eviction_bytes.as_deref()),
        ] {
            let value = value
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(UNKNOWN);
            let escaped: String = value
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            writeln!(out, "meta\t{key}\t{escaped}")?;
        }
        writeln!(out, "meta\trounds\t{rounds}")?;
        for (env_var, key) in [
            ("FROST_SOTA_SOURCE_REVISION", "source_revision"),
            ("FROST_SOTA_SOURCE_DIRTY", "source_dirty"),
            ("FROST_SOTA_RUSTC", "rustc"),
            ("FROST_SOTA_COMMAND", "command"),
        ] {
            if let Ok(raw) = std::env::var(env_var) {
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    let escaped: String = trimmed
                        .chars()
                        .map(|c| if c.is_control() { ' ' } else { c })
                        .collect();
                    writeln!(out, "meta\t{key}\t{escaped}")?;
                }
            }
        }
        Ok(())
    }
}

fn valid_llc(bytes: usize) -> bool {
    (MIN_LLC_BYTES..=(isize::MAX as usize - size_of::<u64>()) / 2).contains(&bytes)
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8(output.stdout).ok()?.trim().to_owned())
}

fn linux_cpu() -> Option<String> {
    let info = fs::read_to_string("/proc/cpuinfo").ok()?;
    ["model name", "Hardware", "Processor"]
        .into_iter()
        .find_map(|field| {
            info.lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(key, _)| key.trim() == field)
                .map(|(_, value)| value.trim().to_owned())
        })
}

fn linux_llc(root: &Path) -> Option<Llc> {
    fs::read_dir(root)
        .ok()?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let kind = fs::read_to_string(path.join("type")).ok()?;
            if !matches!(kind.trim(), "Data" | "Unified") {
                return None;
            }
            let level = fs::read_to_string(path.join("level"))
                .ok()?
                .trim()
                .parse::<u8>()
                .ok()?;
            let size = fs::read_to_string(path.join("size")).ok()?;
            let (value, scale) = match size.trim().as_bytes().last()? {
                b'K' | b'k' => (size.trim().strip_suffix(['K', 'k'])?, 1024),
                b'M' | b'm' => (size.trim().strip_suffix(['M', 'm'])?, 1024 * 1024),
                _ => (size.trim(), 1),
            };
            Some((level, value.parse::<usize>().ok()?.checked_mul(scale)?))
        })
        .max()
        .map(|(_, bytes)| Llc {
            bytes,
            source: "sysfs:cpu0/cache",
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_has_stable_fields_and_unknown_fallbacks() {
        let host = Host {
            os: "example-os",
            arch: "example-arch",
            kernel: None,
            model: None,
            cpu: Some("example\tcpu".into()),
            parallelism: Some(4),
            affinity: None,
            llc: Some(Llc {
                bytes: 65_536,
                source: "test",
            }),
        };
        let mut out = Vec::new();
        host.emit(&mut out, 3, true).unwrap();
        let output = String::from_utf8(out).unwrap();
        for line in [
            "meta\tschema\tfrost-sota/1",
            "meta\tos\texample-os",
            "meta\tarch\texample-arch",
            "meta\tkernel\tunknown",
            "meta\thost_model\tunknown",
            "meta\tcpu\texample cpu",
            "meta\tllc_bytes\t65536",
            "meta\tllc_source\ttest",
            "meta\teviction_bytes\t131072",
            "meta\tparallelism\t4",
            "meta\tcpu_affinity\tunknown",
            "meta\trounds\t3",
        ] {
            assert!(output.lines().any(|row| row == line), "missing {line}");
        }
    }
}
