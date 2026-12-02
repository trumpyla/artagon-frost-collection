# Benchmark Evidence: Core Architecture Ranked Storage & Selector Benchmarks

**Change:** `@change:unify-profiles-domains-intervals`  
**Linked Capabilities:** `@spec:encoded-collections`, `@spec:verification-and-benchmarking`  
**Status:** `[verified]` single-host `--release` prototype measurements (`rustc 1.99.1`, LLVM `23.1.1`, Edition `2024`, Apple M2 Pro `Darwin arm64`, `#![forbid(unsafe_code)]`); dual-architecture (`aarch64` + `x86_64`) cold-cache calibration and final production `IntRankedPolicy::auto()` constants remain `[spike-required]` (`T33`).

---

## 1. Methodology, Exact Hit-Rate Assertions & Errata Transparency

- **Environment & Build Flags:** `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, LLVM `23.1.1`, `--offline --release` (`opt-level = 3`), `Darwin arm64` (`Apple M2 Pro`), steady-state warm cache (no LLC eviction thrash buffer; cold-cache sweeps deferred to `T33`).
- **Branch-Predictor De-biasing & Pre-Timing Verification:**
  - Every query run cycles **16 independent shuffled query batches** (`512` queries/batch) to eliminate single-trace branch-predictor warmth.
  - Every row enforces **exact runtime hit-count assertions** before timing: `0 / 512` (`0%` all-miss), `256 / 512` (`50%` mixed), and `512 / 512` (`100%` all-hit).
  - **`scalar_ns`**: typed `map.get(&q)`. **`batch_out_ns`**: public output-writing `BatchValueRef::get_batch(&queries, &mut out_slots)` + slot consumption. **`fold_ns`**: hit-only hoisted fold.
  - **`build_only_us`** and **`drop_us`**: measured independently with input cloning (`rows.to_vec()`) excluded from timing.
- **Historical Measurement Errata & Single-Host Noise Disclosed Honestly:**
  - Early Stage 2 multi-scale runs (`n = 64..1,000,000`, summarized in §4) contained two benchmark harness bugs fixed in the `74`-row hardened run (§3): (a) Stage 2 `cluster` `0%` miss saturated with hits (fixed in §3 to exact `0/512`: `ForceSorted = 8.36 ns`, `ForceDense = 3.78 ns` [`2.21x`], `ForceChunked` *(Array)* `= 27.85 ns`), and (b) Stage 2 `two_clusters` had actual per-size hit rates of `62.54%` (`8k`), `62.61%` (`250k`), and `62.39%` (`1M`) rather than `50.0%` (fixed in §3 to exact `256/512`). Also, Stage 2's composite `4.70 ns` projection timing was replaced in §2 by pure `O(1)` `Arc` handle clone + `cardinality()` measurements (`4.17–4.52 ns`).
  - **Single-host warm-cache run-to-run variance:** Compare Row `4` (`dense`, `64 B`, `ForceDense -> dense`: `7.69 ns` `get_batch`) and Row `10` (`dense`, `64 B`, `Auto -> dense`: `15.51 ns` `get_batch`, a `2.02x` gap on the identical physical layout). This single-host macOS scheduling/frequency noise illustrates why single-host warm timings remain advisory only and why quiet-host paired dual-architecture (`aarch64` + `x86_64`) cold-cache calibration is required in `T33`.

---

## 2. Headline Verified Results (`n = 8,192`, Exact Hit-Rate Asserted, `[verified]`)

- **Pure `O(1)` `Arc` Key/Support Projections (zero container scan, `Arc::ptr_eq` verified):**
  - `FrozenIntMap::keys_set()` -> **`4.17 ns`**
  - `FrozenIntBag::support()` -> **`4.37 ns`**
  - `FrozenIntBimap::left_set()` -> **`4.52 ns`**
- **Eligibility-First, `u128`-Computed, `B_sorted`-Anchored `IntRankedPolicy::auto()` (`n = 8,192`):**
  - `dense` (`4 B`): selects **`dense`** (`7.11 ns` `get_batch`, `2,176 B` index vs `65,536 B` sorted).
  - `random16` (`4 B`): selects **`dense`** (`0.99 ns` `0%` hit (`100%` miss) / `7.53 ns` `50%` mixed / `7.62 ns` `100%` hit vs `7.88 / 25.01 / 9.27 ns` sorted — **`7.96x`** on `0%` hit (`100%` miss) and **`3.32x`** on `50%` mixed; no longer displaced by `Array`-only `Chunked`).
  - `cluster`: selects **`sorted`** at `4 B` (`24.72 ns`, avoiding `137 KB` dense overhead) and **`dense`** at `64 B` (`7.73 ns`, amortized against `524 KB` payload).
  - `two_clusters` (`n = 8,192`, 4,096 keys/cluster -> `Array` chunks): selects **`sorted`** (`24.57 ns`), avoiding `Array`-chunk overhead (`31.04 ns`).
  - `outlier` (`Bitmap` chunk): selects **`chunked`** (`16.49 ns` vs `25.13 ns` sorted, `8,546 B` vs `65,536 B` — **`7.67x` smaller index**).

---

## 3. Complete `74`-Row Exact-Hit-Rate `--release` Table (`n = 8,192`, `[verified]`)

| # | `n` | Shape | Val B | Policy | Selected Layout | Set B | Rank B | Index B | Payload B | Hit % | Scalar ns | `get_batch` ns | Fold ns | Build µs | Drop µs |
|---:|---:|---|---:|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 8,192 | `dense` | 4 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 50 | 40.40 | 40.93 | 37.19 | 247.8 | 0.2 |
| 2 | 8,192 | `dense` | 64 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 524,288 | 50 | 40.97 | 40.35 | 38.24 | 422.9 | 0.4 |
| 3 | 8,192 | `dense` | 4 | `ForceDense` | `dense` | 2,048 | 128 | 2,176 | 32,768 | 50 | 14.01 | 9.85 | 9.41 | 322.8 | 0.5 |
| 4 | 8,192 | `dense` | 64 | `ForceDense` | `dense` | 2,048 | 128 | 2,176 | 524,288 | 50 | 8.96 | 7.69 | 6.73 | 203.4 | 0.1 |
| 5 | 8,192 | `dense` | 4 | `ForceChunked` | `chunked` | 8,224 | 272 | 8,496 | 32,768 | 50 | 9.43 | 10.72 | 6.90 | 176.0 | 0.2 |
| 6 | 8,192 | `dense` | 64 | `ForceChunked` | `chunked` | 8,224 | 272 | 8,496 | 524,288 | 50 | 10.49 | 10.48 | 7.43 | 270.1 | 0.4 |
| 7 | 8,192 | `dense` | 4 | `ForcePaged256` | `paged256` | 2,560 | 256 | 2,816 | 32,768 | 50 | 18.54 | 20.28 | 17.53 | 176.9 | 0.2 |
| 8 | 8,192 | `dense` | 64 | `ForcePaged256` | `paged256` | 2,560 | 256 | 2,816 | 524,288 | 50 | 20.01 | 18.95 | 16.72 | 466.7 | 0.6 |
| 9 | 8,192 | `dense` | 4 | `Auto` | **`dense`** | 2,048 | 128 | 2,176 | 32,768 | 50 | 7.64 | **7.11** | 7.15 | 177.2 | 0.1 |
| 10 | 8,192 | `dense` | 64 | `Auto` | **`dense`** | 2,048 | 128 | 2,176 | 524,288 | 50 | 14.58 | 15.51 | 11.94 | 434.6 | 0.4 |
| 11 | 8,192 | `cluster` | 4 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 0 | 27.12 | 8.36 | 12.59 | 341.3 | 0.7 |
| 12 | 8,192 | `cluster` | 4 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 50 | 23.78 | 22.78 | 21.68 | 341.3 | 0.7 |
| 13 | 8,192 | `cluster` | 4 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 100 | 8.80 | 8.92 | 8.20 | 341.3 | 0.7 |
| 14 | 8,192 | `cluster` | 64 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 524,288 | 50 | 24.71 | 24.52 | 22.43 | 189.3 | 0.2 |
| 15 | 8,192 | `cluster` | 4 | `ForceDense` | `dense` | 129,056 | 8,068 | 137,124 | 32,768 | 0 | 5.91 | **3.78** | 2.94 | 246.0 | 0.8 |
| 16 | 8,192 | `cluster` | 4 | `ForceDense` | `dense` | 129,056 | 8,068 | 137,124 | 32,768 | 50 | 13.24 | 14.37 | 10.09 | 246.0 | 0.8 |
| 17 | 8,192 | `cluster` | 4 | `ForceDense` | `dense` | 129,056 | 8,068 | 137,124 | 32,768 | 100 | 12.86 | 11.62 | 10.32 | 246.0 | 0.8 |
| 18 | 8,192 | `cluster` | 64 | `ForceDense` | `dense` | 129,056 | 8,068 | 137,124 | 524,288 | 50 | 13.77 | 13.95 | 10.28 | 552.0 | 1.2 |
| 19 | 8,192 | `cluster` | 4 | `ForceChunked` | `chunked` | 16,896 | 256 | 17,152 | 32,768 | 0 | 28.35 | 27.85 | 24.82 | 328.5 | 1.6 |
| 20 | 8,192 | `cluster` | 4 | `ForceChunked` | `chunked` | 16,896 | 256 | 17,152 | 32,768 | 50 | 28.08 | 27.66 | 24.52 | 328.5 | 1.6 |
| 21 | 8,192 | `cluster` | 4 | `ForceChunked` | `chunked` | 16,896 | 256 | 17,152 | 32,768 | 100 | 11.61 | 11.74 | 10.87 | 328.5 | 1.6 |
| 22 | 8,192 | `cluster` | 64 | `ForceChunked` | `chunked` | 16,896 | 256 | 17,152 | 524,288 | 50 | 26.19 | 25.64 | 23.31 | 192.0 | 0.8 |
| 23 | 8,192 | `cluster` | 4 | `ForcePaged256` | `paged256` | 2,560 | 256 | 2,816 | 32,768 | 0 | 15.39 | 14.20 | 13.29 | 183.4 | 0.1 |
| 24 | 8,192 | `cluster` | 4 | `ForcePaged256` | `paged256` | 2,560 | 256 | 2,816 | 32,768 | 50 | 19.34 | 18.67 | 17.64 | 183.4 | 0.1 |
| 25 | 8,192 | `cluster` | 4 | `ForcePaged256` | `paged256` | 2,560 | 256 | 2,816 | 32,768 | 100 | 16.86 | 15.56 | 14.94 | 183.4 | 0.1 |
| 26 | 8,192 | `cluster` | 64 | `ForcePaged256` | `paged256` | 2,560 | 256 | 2,816 | 524,288 | 50 | 21.28 | 19.32 | 17.24 | 209.9 | 0.1 |
| 27 | 8,192 | `cluster` | 4 | `Auto` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 0 | 9.59 | 8.78 | 8.38 | 154.6 | 0.1 |
| 28 | 8,192 | `cluster` | 4 | `Auto` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 50 | 25.59 | 24.72 | 23.88 | 154.6 | 0.1 |
| 29 | 8,192 | `cluster` | 4 | `Auto` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 100 | 9.32 | 9.53 | 8.61 | 154.6 | 0.1 |
| 30 | 8,192 | `cluster` | 64 | `Auto` | **`dense`** | 129,056 | 8,068 | 137,124 | 524,288 | 50 | 8.78 | **7.73** | 5.29 | 234.7 | 0.2 |
| 31 | 8,192 | `random16` | 4 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 0 | 8.33 | 7.88 | 7.45 | 145.8 | 0.1 |
| 32 | 8,192 | `random16` | 4 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 50 | 25.82 | 25.01 | 23.48 | 145.8 | 0.1 |
| 33 | 8,192 | `random16` | 4 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 100 | 9.27 | 9.27 | 8.72 | 145.8 | 0.1 |
| 34 | 8,192 | `random16` | 64 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 524,288 | 50 | 24.82 | 22.97 | 24.02 | 184.9 | 0.1 |
| 35 | 8,192 | `random16` | 4 | `ForceDense` | `dense` | 32,760 | 2,048 | 34,808 | 32,768 | 0 | 1.77 | **0.95** | 0.61 | 162.9 | 0.1 |
| 36 | 8,192 | `random16` | 4 | `ForceDense` | `dense` | 32,760 | 2,048 | 34,808 | 32,768 | 50 | 8.88 | 9.17 | 8.03 | 162.9 | 0.1 |
| 37 | 8,192 | `random16` | 4 | `ForceDense` | `dense` | 32,760 | 2,048 | 34,808 | 32,768 | 100 | 9.65 | 7.91 | 8.51 | 162.9 | 0.1 |
| 38 | 8,192 | `random16` | 64 | `ForceDense` | `dense` | 32,760 | 2,048 | 34,808 | 524,288 | 50 | 9.81 | 8.34 | 6.99 | 214.3 | 0.1 |
| 39 | 8,192 | `random16` | 4 | `ForceChunked` | `chunked` | 16,512 | 64 | 16,576 | 32,768 | 0 | 17.45 | 17.20 | 15.05 | 180.4 | 0.2 |
| 40 | 8,192 | `random16` | 4 | `ForceChunked` | `chunked` | 16,512 | 64 | 16,576 | 32,768 | 50 | 28.93 | 30.05 | 25.12 | 180.4 | 0.2 |
| 41 | 8,192 | `random16` | 4 | `ForceChunked` | `chunked` | 16,512 | 64 | 16,576 | 32,768 | 100 | 17.29 | 16.92 | 15.29 | 180.4 | 0.2 |
| 42 | 8,192 | `random16` | 64 | `ForceChunked` | `chunked` | 16,512 | 64 | 16,576 | 524,288 | 50 | 28.92 | 29.97 | 24.75 | 208.8 | 0.2 |
| 43 | 8,192 | `random16` | 4 | `ForcePaged256` | `paged256` | 40,960 | 4,096 | 45,056 | 32,768 | 0 | 7.56 | 7.04 | 6.55 | 188.9 | 0.2 |
| 44 | 8,192 | `random16` | 4 | `ForcePaged256` | `paged256` | 40,960 | 4,096 | 45,056 | 32,768 | 50 | 25.98 | 24.48 | 23.72 | 188.9 | 0.2 |
| 45 | 8,192 | `random16` | 4 | `ForcePaged256` | `paged256` | 40,960 | 4,096 | 45,056 | 32,768 | 100 | 22.86 | 20.49 | 20.26 | 188.9 | 0.2 |
| 46 | 8,192 | `random16` | 64 | `ForcePaged256` | `paged256` | 40,960 | 4,096 | 45,056 | 524,288 | 50 | 27.41 | 24.06 | 24.31 | 219.5 | 0.2 |
| 47 | 8,192 | `random16` | 4 | `Auto` | **`dense`** | 32,760 | 2,048 | 34,808 | 32,768 | 0 | 1.91 | **0.99** | 0.63 | 185.3 | 0.1 |
| 48 | 8,192 | `random16` | 4 | `Auto` | **`dense`** | 32,760 | 2,048 | 34,808 | 32,768 | 50 | 8.11 | **7.53** | 7.09 | 185.3 | 0.1 |
| 49 | 8,192 | `random16` | 4 | `Auto` | **`dense`** | 32,760 | 2,048 | 34,808 | 32,768 | 100 | 9.16 | **7.62** | 8.30 | 185.3 | 0.1 |
| 50 | 8,192 | `random16` | 64 | `Auto` | **`dense`** | 32,760 | 2,048 | 34,808 | 524,288 | 50 | 10.05 | **8.54** | 7.45 | 209.1 | 0.1 |
| 51 | 8,192 | `two_clusters` | 4 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 0 | 9.33 | 8.85 | 8.33 | 171.4 | 0.2 |
| 52 | 8,192 | `two_clusters` | 4 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 50 | 25.63 | 25.48 | 23.87 | 171.4 | 0.2 |
| 53 | 8,192 | `two_clusters` | 4 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 100 | 9.44 | 9.45 | 8.89 | 171.4 | 0.2 |
| 54 | 8,192 | `two_clusters` | 64 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 524,288 | 50 | 25.06 | 24.52 | 23.34 | 198.0 | 0.2 |
| 55 | 8,192 | `two_clusters` | 4 | `ForceChunked` | `chunked` | 16,448 | 32 | 16,480 | 32,768 | 0 | 12.42 | 11.60 | 8.94 | 173.8 | 0.2 |
| 56 | 8,192 | `two_clusters` | 4 | `ForceChunked` | `chunked` | 16,448 | 32 | 16,480 | 32,768 | 50 | 30.98 | 31.04 | 25.93 | 173.8 | 0.2 |
| 57 | 8,192 | `two_clusters` | 4 | `ForceChunked` | `chunked` | 16,448 | 32 | 16,480 | 32,768 | 100 | 13.30 | 13.80 | 10.60 | 173.8 | 0.2 |
| 58 | 8,192 | `two_clusters` | 64 | `ForceChunked` | `chunked` | 16,448 | 32 | 16,480 | 524,288 | 50 | 27.05 | 27.26 | 24.55 | 208.3 | 0.2 |
| 59 | 8,192 | `two_clusters` | 4 | `ForcePaged256` | `paged256` | 2,600 | 260 | 2,860 | 32,768 | 0 | 10.33 | 9.58 | 9.12 | 187.7 | 0.4 |
| 60 | 8,192 | `two_clusters` | 4 | `ForcePaged256` | `paged256` | 2,600 | 260 | 2,860 | 32,768 | 50 | 21.00 | 18.94 | 19.01 | 187.7 | 0.4 |
| 61 | 8,192 | `two_clusters` | 4 | `ForcePaged256` | `paged256` | 2,600 | 260 | 2,860 | 32,768 | 100 | 17.70 | 16.24 | 15.33 | 187.7 | 0.4 |
| 62 | 8,192 | `two_clusters` | 64 | `ForcePaged256` | `paged256` | 2,600 | 260 | 2,860 | 524,288 | 50 | 21.38 | 19.11 | 18.22 | 232.9 | 0.2 |
| 63 | 8,192 | `two_clusters` | 4 | `Auto` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 0 | 9.18 | 8.80 | 8.23 | 161.5 | 0.1 |
| 64 | 8,192 | `two_clusters` | 4 | `Auto` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 50 | 25.00 | 24.57 | 23.86 | 161.5 | 0.1 |
| 65 | 8,192 | `two_clusters` | 4 | `Auto` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 100 | 9.03 | 9.10 | 8.24 | 161.5 | 0.1 |
| 66 | 8,192 | `two_clusters` | 64 | `Auto` | `sorted` | 65,536 | 0 | 65,536 | 524,288 | 50 | 25.14 | 24.44 | 24.09 | 197.8 | 0.2 |
| 67 | 8,192 | `outlier` | 4 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 32,768 | 50 | 26.02 | 25.13 | 23.68 | 169.7 | 0.1 |
| 68 | 8,192 | `outlier` | 64 | `ForceSorted` | `sorted` | 65,536 | 0 | 65,536 | 524,288 | 50 | 25.50 | 24.85 | 23.85 | 196.2 | 0.2 |
| 69 | 8,192 | `outlier` | 4 | `ForceChunked` | `chunked` | 8,258 | 288 | 8,546 | 32,768 | 50 | 15.08 | 15.72 | 9.32 | 179.5 | 0.2 |
| 70 | 8,192 | `outlier` | 64 | `ForceChunked` | `chunked` | 8,258 | 288 | 8,546 | 524,288 | 50 | 13.55 | 13.21 | 9.52 | 256.6 | 0.3 |
| 71 | 8,192 | `outlier` | 4 | `ForcePaged256` | `paged256` | 2,600 | 260 | 2,860 | 32,768 | 50 | 19.23 | 16.78 | 17.29 | 179.5 | 0.2 |
| 72 | 8,192 | `outlier` | 64 | `ForcePaged256` | `paged256` | 2,600 | 260 | 2,860 | 524,288 | 50 | 19.13 | 16.74 | 15.81 | 199.7 | 0.1 |
| 73 | 8,192 | `outlier` | 4 | `Auto` | **`chunked`** | 8,258 | 288 | **8,546** | 32,768 | 50 | 15.05 | **16.49** | 9.69 | 199.5 | 0.2 |
| 74 | 8,192 | `outlier` | 64 | `Auto` | **`chunked`** | 8,258 | 288 | **8,546** | 524,288 | 50 | 14.11 | **14.21** | 10.67 | 212.2 | 0.2 |

---

## 4. Multi-Scale Context (`n = 64` to `1,000,000`, `4 B` Values, `[verified]` Steady-State)

Key scaling checkpoints from the 351-row multi-size sweep on the same host (noting `two_clusters` actual hit rates `62.61%` at `250k` and `62.39%` at `1M`):

| `n` | Shape | Layout | Index B (`set + rank`) | `0%` Hit (`100%` Miss) `get_batch` ns | Mixed `get_batch` ns | `100%` Hit `get_batch` ns | Build µs | Drop µs |
|---:|---|---|---:|---:|---:|---:|---:|---:|
| 64 | `random16` | `sorted` / **`dense`** | `512` / **`272`** | — | `9.60` / **`3.02`** | — | `0.8` / `1.2` | `0.0` / `0.1` |
| 250,000 | `random16` | `sorted` / **`dense`** | `2,000,000` / **`1,062,500`** | `17.47` / **`2.38`** (`7.34x`) | `38.04` / **`11.42`** (`3.33x`) | `19.93` / **`9.07`** (`2.20x`) | `6,300.8` / `6,358.0` | `0.2` / `0.2` |
| 250,000 | `two_clusters` | `sorted` / `paged256` / **`chunked`** *(Bitmap)* | `2.00M` / `86.0K` / **`68.0K`** | — | `31.87` / `27.26` / **`18.39`** | — | `6,035` / `6,574` / `6,706` | `0.2` / `0.3` / `0.5` |
| 1,000,000 | `random16` | `sorted` / **`dense`** / `chunked` *(Array)* | `8.00M` / **`4.25M`** / `2.02M` | — | `44.00` / **`11.39`** (`3.86x`) / `44.99` | — | `28,308` / `29,249` / `28,900` | `0.4` / `0.9` / `14.7` |
| 1,000,000 | `two_clusters` | `sorted` / `paged256` / **`chunked`** *(Bitmap)* | `8.00M` / `343.8K` / **`271.9K`** | — | `37.68` / `31.85` / **`23.89`** | — | `28,391` / `30,207` / `32,065` | `0.7` / `1.2` / `2.8` |
