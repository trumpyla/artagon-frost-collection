//! Same-executable, answer-checked comparisons of frozen collections.
#![forbid(unsafe_code)]

mod cases;
mod host;

use std::{
    env,
    fmt::Debug,
    hint::black_box,
    io::{self, Write},
    process::ExitCode,
    time::Instant,
};

use frost_test_support::bench_workloads::ColdEvictor;

use cases::Case;
use host::Host;

const DEFAULT_ROUNDS: &str = "3";
const COLD_QUERIES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Engine {
    Frost,
    Control,
}

impl Engine {
    const fn label(self) -> &'static str {
        match self {
            Self::Frost => "frost",
            Self::Control => "control",
        }
    }
}

const ORDER: [Engine; 4] = [
    Engine::Frost,
    Engine::Control,
    Engine::Control,
    Engine::Frost,
];

fn parse_rounds(value: &str) -> Result<usize, String> {
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("AB_ROUNDS must be an integer >= 3".into());
    }
    match value.parse::<usize>() {
        Ok(rounds) if rounds >= 3 => Ok(rounds),
        _ => Err("AB_ROUNDS must be an integer >= 3".into()),
    }
}

fn env_value(name: &str) -> Result<Option<String>, String> {
    env::var_os(name)
        .map(|value| {
            value
                .into_string()
                .map_err(|_| format!("{name} must be valid UTF-8"))
        })
        .transpose()
}

fn selected_cases(filter: &str) -> Result<Vec<Case>, String> {
    let selected: Vec<_> = cases::ALL
        .iter()
        .copied()
        .filter(|case| case.name().contains(filter))
        .collect();
    if selected.is_empty() {
        return Err(format!("FROST_BENCH_FILTER {filter:?} selected no cases"));
    }
    Ok(selected)
}

fn list_cases(out: &mut impl Write, selected: &[Case]) -> io::Result<()> {
    for case in selected {
        writeln!(out, "case\t{}\t{}", case.name(), case.timing())?;
    }
    Ok(())
}

fn verify<Q: Debug, A: Debug + Eq>(
    name: &str,
    queries: &[Q],
    frost: &impl Fn(&Q) -> A,
    control: &impl Fn(&Q) -> A,
) -> Result<(), String> {
    for (index, query) in queries.iter().enumerate() {
        let actual = frost(query);
        let expected = control(query);
        if actual != expected {
            return Err(format!(
                "{name}: answer mismatch at query {index} ({query:?}): Frost {actual:?}, control {expected:?}"
            ));
        }
    }
    Ok(())
}

fn time_sample<Q, A>(
    queries: &[Q],
    lookup: &impl Fn(&Q) -> A,
    evictor: Option<&mut ColdEvictor>,
) -> u128 {
    if let Some(evictor) = evictor {
        return queries
            .iter()
            .map(|query| {
                evictor.evict();
                let start = Instant::now();
                black_box(lookup(black_box(query)));
                start.elapsed().as_nanos()
            })
            .sum();
    }

    // Warm each engine on exactly the same workload before its timed sample.
    for query in queries {
        black_box(lookup(black_box(query)));
    }
    let start = Instant::now();
    for query in queries {
        black_box(lookup(black_box(query)));
    }
    start.elapsed().as_nanos()
}

struct Runner<'a, W> {
    out: &'a mut W,
    case: Case,
    rounds: usize,
    evictor: Option<&'a mut ColdEvictor>,
}

impl<W: Write> Runner<'_, W> {
    fn compare<Q: Debug, A: Debug + Eq>(
        &mut self,
        queries: &[Q],
        frost: impl Fn(&Q) -> A,
        control: impl Fn(&Q) -> A,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let name = self.case.name();
        verify(name, queries, &frost, &control)?;
        let timed = if self.case.cold {
            &queries[..queries.len().min(COLD_QUERIES)]
        } else {
            queries
        };

        for round in 1..=self.rounds {
            for (index, engine) in ORDER.into_iter().enumerate() {
                let evictor = self.evictor.as_deref_mut();
                let elapsed_ns = match engine {
                    Engine::Frost => time_sample(timed, &frost, evictor),
                    Engine::Control => time_sample(timed, &control, evictor),
                };
                writeln!(
                    self.out,
                    "sample\t{name}\t{round}\t{}\t{}\t{}\t{elapsed_ns}",
                    index + 1,
                    engine.label(),
                    timed.len()
                )?;
            }
        }
        Ok(())
    }
}

fn run(out: &mut impl Write) -> Result<(), Box<dyn std::error::Error>> {
    let rounds = parse_rounds(env_value("AB_ROUNDS")?.as_deref().unwrap_or(DEFAULT_ROUNDS))?;
    let filter = env_value("FROST_BENCH_FILTER")?.unwrap_or_default();
    let selected = selected_cases(filter.trim())?;
    if env_value("FROST_BENCH_LIST")?.as_deref() == Some("1") {
        list_cases(out, &selected)?;
        return Ok(());
    }

    let host = Host::detect(env_value("FROST_BENCH_LLC_BYTES")?.as_deref())?;
    let cold_requested = selected.iter().any(|case| case.cold);
    if host.llc.is_none() && selected.iter().all(|case| case.cold) {
        return Err("cold cases need a known LLC size or FROST_BENCH_LLC_BYTES >= 65536".into());
    }
    let mut evictor = if cold_requested {
        host.llc.as_ref().map(|llc| ColdEvictor::new(llc.bytes))
    } else {
        None
    };
    host.emit(out, rounds, evictor.is_some())?;
    for case in selected {
        if case.cold && evictor.is_none() {
            writeln!(out, "skip\t{}\tunknown_llc", case.name())?;
            continue;
        }
        let mut runner = Runner {
            out,
            case,
            rounds,
            evictor: if case.cold { evictor.as_mut() } else { None },
        };
        cases::compare(&mut runner)?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let mut out = io::BufWriter::new(io::stdout().lock());
    match run(&mut out).and_then(|()| out.flush().map_err(Into::into)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_rounds_alternate_with_equal_query_counts() {
        let mut out = Vec::new();
        Runner {
            out: &mut out,
            case: cases::ALL[0],
            rounds: 3,
            evictor: None,
        }
        .compare(&[1, 2], |key| key + 1, |key| key + 1)
        .unwrap();
        let result = String::from_utf8(out).unwrap();
        let expected: Vec<_> = (1..=3)
            .flat_map(|round| {
                ["frost", "control", "control", "frost"]
                    .into_iter()
                    .enumerate()
                    .map(move |(position, engine)| {
                        format!("{round}\t{}\t{engine}\t2", position + 1)
                    })
            })
            .collect();
        let emitted: Vec<_> = result
            .lines()
            .map(|line| {
                line.split('\t')
                    .skip(2)
                    .take(4)
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect();
        assert_eq!(emitted, expected);
    }

    #[test]
    fn rounds_require_at_least_three() {
        for invalid in ["", "zero", "0", "1", "2", "0002", "-3", "+3", "3.0"] {
            assert!(parse_rounds(invalid).unwrap_err().contains(">= 3"));
        }
        assert_eq!(parse_rounds("3"), Ok(3));
        assert_eq!(parse_rounds("0010"), Ok(10));
    }

    #[test]
    fn listing_is_deterministic_and_filterable() {
        let mut listing = Vec::new();
        list_cases(&mut listing, &selected_cases("").unwrap()).unwrap();
        let expected = concat!(
            "case\tint_set.warm\toperation\n",
            "case\tint_set.cold\tdestructive-with-setup\n",
            "case\tprefix_set.warm\toperation\n",
            "case\tprefix_set.cold\tdestructive-with-setup\n",
            "case\tmphf_map.warm\toperation\n",
            "case\tmphf_map.cold\tdestructive-with-setup\n",
            "case\telias_fano_set.warm\toperation\n",
            "case\telias_fano_set.cold\tdestructive-with-setup\n",
            "case\tlpm_map.warm\toperation\n",
            "case\tlpm_map.cold\tdestructive-with-setup\n",
        );
        assert_eq!(listing, expected.as_bytes());
        let mut filtered = Vec::new();
        list_cases(&mut filtered, &selected_cases("lpm_map.cold").unwrap()).unwrap();
        assert_eq!(filtered, b"case\tlpm_map.cold\tdestructive-with-setup\n");
        assert!(selected_cases("missing").is_err());
    }

    #[test]
    fn exactness_mismatch_stops_before_any_sample() {
        let mut out = Vec::new();
        let error = Runner {
            out: &mut out,
            case: cases::ALL[0],
            rounds: 3,
            evictor: None,
        }
        .compare(&[5, 6], |key| *key, |key| i32::from(*key == 5) + 4)
        .unwrap_err();
        assert!(error.to_string().contains("answer mismatch at query 1"));
        assert!(out.is_empty());
    }
}
