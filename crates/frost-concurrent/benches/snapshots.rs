//! Snapshot read throughput with persistent, synchronized reader threads.
//!
//! Run `cargo bench --bench snapshots --features arc-swap-1 --locked`.
//! Worker creation/join and snapshot construction are excluded. A batch
//! includes its start barrier and result-channel rendezvous. Reported ns/read
//! is elapsed batch time divided by all readers' operations (aggregate
//! throughput), not an individual read's latency. This workload has no writer.
#![forbid(unsafe_code)]

// The package under test, under the name its users import.
extern crate frost_concurrent as frost;

use frost_test_support::bench as support;

use frost::SealExt;
use frost::concurrent::SnapshotStore;
use std::hint::black_box;
use std::sync::{Barrier, mpsc};
use std::time::Instant;

fn readers(name: &str, reader_count: usize, read: impl Fn() -> u64 + Sync) {
    let per_reader: u32 = if support::quick_mode() {
        20_000
    } else {
        200_000
    };
    let operations = per_reader * u32::try_from(reader_count).expect("reader count fits u32");
    let expected = u64::from(operations) * 3;
    let case = format!("snapshot.{name}.{reader_count}_readers.aggregate_ns_per_read");
    // Inventory mode: validate one read per reader on this thread and skip
    // worker creation, barriers, and the timed batches entirely.
    if support::listing() {
        let checksum: u64 = (0..reader_count).map(|_| read()).sum();
        assert_eq!(
            checksum,
            3 * u64::try_from(reader_count).expect("reader count fits u64"),
            "benchmark answer: {name}"
        );
        let _ = support::list_case(&case, "aggregate-readers");
        return;
    }
    if support::list_case(&case, "aggregate-readers") {
        return;
    }
    let start = Barrier::new(reader_count + 1);
    let (send, receive) = mpsc::sync_channel(reader_count);
    let mut samples = [0.0; support::SAMPLE_COUNT];

    std::thread::scope(|scope| {
        for _ in 0..reader_count {
            let send = send.clone();
            let read = &read;
            let start = &start;
            scope.spawn(move || {
                // The first batch warms the worker's ArcSwap fast-path state.
                for _ in 0..=support::SAMPLE_COUNT {
                    start.wait();
                    let mut sum = 0_u64;
                    for _ in 0..per_reader {
                        sum += black_box(read());
                    }
                    send.send(sum).expect("benchmark coordinator exists");
                }
            });
        }
        drop(send);
        for round in 0..=support::SAMPLE_COUNT {
            let started = Instant::now();
            start.wait();
            let checksum = (0..reader_count)
                .map(|_| receive.recv().expect("reader completed its batch"))
                .sum::<u64>();
            let elapsed = started.elapsed();
            assert_eq!(checksum, expected, "benchmark answer: {name}");
            if round > 0 {
                samples[round - 1] = elapsed.as_secs_f64() * 1e9 / f64::from(operations);
            }
        }
    });
    support::report(&case, operations, samples);
}

fn main() {
    support::header();
    let available = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let mut reader_counts = if support::listing() {
        (1..=4).collect()
    } else if support::quick_mode() {
        vec![1]
    } else {
        vec![1, available.min(4)]
    };
    reader_counts.dedup();
    eprintln!("available_parallelism={available}; readers={reader_counts:?}; writer=none");
    let store = SnapshotStore::new((0..64_u64).collect::<Box<[u64]>>().seal());
    let raw = arc_swap::ArcSwap::from_pointee((0..64_u64).collect::<Box<[u64]>>().seal());
    for count in reader_counts {
        readers("owned_load", count, || {
            black_box(&store).load()[black_box(3)]
        });
        readers("guard_load", count, || {
            black_box(&store).load_guard()[black_box(3)]
        });
        readers("peek", count, || {
            black_box(&store).peek(|snapshot| snapshot[black_box(3)])
        });
        readers("raw_arc_swap_guard", count, || {
            black_box(&raw).load()[black_box(3)]
        });
    }
    support::finish();
}
