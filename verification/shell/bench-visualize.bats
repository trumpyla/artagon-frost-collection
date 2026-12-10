#!/usr/bin/env bats
# Target: scripts/bench-visualize.py under python3 -I (pure stdlib, offline,
# strict PII/path/hostname/UUID/timestamp stripping, whole-segment env redaction,
# same-revision pairing, provenance footers, control-shift flagging, union explorer,
# atomic staging with rollback, and byte-identical SVGs).

@test "bench-visualize emits byte-identical offline SVGs and HTML with provenance, honest losses, control-shift flags, union explorer, and strict sanitization" {
  local viz_script="$BATS_TEST_DIRNAME/../../scripts/bench-visualize.py"
  local py="${PYTHON:-python3}"
  local work="$BATS_TEST_TMPDIR/viz-fixture"
  mkdir -p "$work/base/native" "$work/cand/native" "$work/profiles/run1" \
    "$work/out1/svgs" "$work/out1/html" "$work/out2/svgs" "$work/out2/html" \
    "$work/out_frost_user/svgs" "$work/out_frost_user/html"

  cat >"$work/base/native/frost-stored.hashed_collections.csv" <<'CSV'
case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns
normal.ordered_map.n64.frost.lookup.hit_50,100,1024.0,980.0,1100.0,980,1000,1010,1024,1040,1080,1100
normal.ordered_map.n64.std.lookup.hit_50,100,1536.0,1500.0,1600.0,1500,1510,1520,1536,1550,1580,1600
normal.ordered_map.n4096.frost.lookup.hit_50,100,4864.0,4700.0,5100.0,4700,4750,4800,4864,4900,5000,5100
normal.ordered_map.n4096.std.lookup.hit_50,100,3072.0,3000.0,3200.0,3000,3020,3050,3072,3100,3150,3200
normal.hash_map.n64.frost.lookup.hit_50,100,1600.0,1550.0,1650.0,1550,1570,1580,1600,1610,1630,1650
normal.hash_map.n64.std.lookup.hit_50,100,1600.0,1550.0,1650.0,1550,1570,1580,1600,1610,1630,1650
normal.hash_map.n4096.frost.lookup.hit_50,100,1640.0,1600.0,1700.0,1600,1610,1620,1640,1660,1680,1700
normal.hash_map.n4096.std.lookup.hit_50,100,1620.0,1590.0,1660.0,1590,1600,1610,1620,1630,1650,1660
CSV

  # Candidate includes same-revision controls (including a >20% shifted control), a win, a loss, and a candidate-only scaling case.
  cat >"$work/cand/native/frost-stored.hashed_collections.csv" <<'CSV'
case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns
normal.ordered_map.n64.frost.lookup.hit_50,100,900.0,880.0,920.0,880,890,895,900,905,910,920
normal.ordered_map.n64.std.lookup.hit_50,100,1800.0,1750.0,1850.0,1750,1770,1790,1800,1810,1830,1850
normal.ordered_map.n4096.frost.lookup.hit_50,100,2432.0,2400.0,2500.0,2400,2410,2420,2432,2450,2480,2500
normal.ordered_map.n4096.std.lookup.hit_50,100,1216.0,1200.0,1250.0,1200,1205,1210,1216,1225,1240,1250
normal.hash_map.n64.frost.lookup.hit_50,100,1600.0,1550.0,1650.0,1550,1570,1580,1600,1610,1630,1650
normal.hash_map.n64.std.lookup.hit_50,100,4000.0,3950.0,4050.0,3950,3970,3990,4000,4010,4030,4050
normal.hash_map.n4096.frost.lookup.hit_50,100,1750.0,1700.0,1800.0,1700,1710,1730,1750,1770,1790,1800
normal.hash_map.n4096.std.lookup.hit_50,100,1620.0,1590.0,1660.0,1590,1600,1610,1620,1630,1650,1660
scaling.ordered_map.n1000.frost.lookup.hit_50,100,1900.0,1850.0,1950.0,1850,1870,1890,1900,1910,1930,1950
CSV

  # Allowlisted provenance sidecar (no timestamps or RUSTFLAGS).
  cat >"$work/cand/native/frost-stored.hashed_collections.provenance.json" <<'JSON'
{
  "schema": "frost-bench-provenance/v1",
  "source_revision": "833aff32f3e2814a05fdb001d88e9c83820c3af4",
  "source_dirty": false,
  "rustc": "rustc 1.99.1",
  "target": "aarch64-apple-darwin",
  "os": "Darwin arm64",
  "cpu_model": "Apple M2 Pro",
  "profile": "bench",
  "bench_pkg": "frost-stored",
  "bench_target": "hashed_collections"
}
JSON

  cat >"$work/alloc.json" <<'JSON'
{
  "suite": "allocation_accounting",
  "cases": [
    {"case": "build.hash_multimap", "allocs": 1037, "reallocs": 8, "bytes": 155668},
    {"case": "freeze.hash_map", "allocs": 0, "reallocs": 0, "bytes": 0}
  ]
}
JSON

  # Include hostile path, foreign hostname, UUID, timestamp, URL, compiler flag, XSS, and an untimed REVERT row.
  cat >"$work/results.tsv" <<'TSV'
iter	hyp_id	bead_id	base_sha	cand_sha	decision	bench_target	primary_case	rounds	aa_noise_pct	before_ns	after_ns	speedup_ratio	allocs_before_after	bytes_before_after	worst_guardrail_and_delta	notes
1	H-N3a	frost-9fn.2	1111111111111111111111111111111111111111	2222222222222222222222222222222222222222	KEEP	hashed_collections	normal.ordered_map.n4096.frost.lookup.hit_50	3	1.2	4864.0	2432.0	2.000	1/1	16384/16384	none	clean win
2	H-N9x	frost-9fn.2	2222222222222222222222222222222222222222	none	REVERT	hashed_collections	normal.hash_map.n4096.frost.lookup.hit_50	3	1.2	1640.0	1750.0	0.937	1/2	16384/32768	</script><script>alert(1)</script>	/Users/alice/secret /opt/private/ws build-box.corp.local 550e8400-e29b-41d4-a716-446655440000 2026-12-10T01:02:03Z https://evil.example/leak RUSTFLAGS=-Ctarget-cpu=native
3	H-C1b-r1	frost-9fn.5	2222222222222222222222222222222222222222	none	REVERT	exotic_mphf	mphf.random_u64.64b.n16384.hit_100.mphf_map.get	0	4.48	15677.0	NA	NA	0/0	0/0	bpk_seed13:4.602>4.50	untimed rejection
TSV

  cat >"$work/profiles/run1/top-symbols.tsv" <<'TSV'
samples	pct	symbol
42	70.0%	frost::ordered::lookup
18	30.0%	/Users/alice/private/frame
10	10.0%	build-box.corp.local
5	5.0%	550e8400-e29b-41d4-a716-446655440000
TSV

  USER=alice HOME=/Users/alice run "$py" -I "$viz_script" \
    --baseline "$work/base" \
    --candidate "$work/cand" \
    --alloc-input "$work/alloc.json" \
    --results-tsv "$work/results.tsv" \
    --profile-dir "$work/profiles" \
    --svg-dir "$work/out1/svgs" \
    --html-dir "$work/out1/html"
  [ "$status" -eq 0 ]
  [[ "$output" == *'control shifts'* ]]

  USER=alice HOME=/Users/alice run "$py" -I "$viz_script" \
    --baseline "$work/base" \
    --candidate "$work/cand" \
    --alloc-input "$work/alloc.json" \
    --results-tsv "$work/results.tsv" \
    --profile-dir "$work/profiles" \
    --svg-dir "$work/out2/svgs" \
    --html-dir "$work/out2/html"
  [ "$status" -eq 0 ]

  # Whole-segment env redaction: USER=frost or USER=std must produce byte-identical outputs!
  USER=frost HOME=/Users/frost run "$py" -I "$viz_script" \
    --baseline "$work/base" \
    --candidate "$work/cand" \
    --alloc-input "$work/alloc.json" \
    --results-tsv "$work/results.tsv" \
    --profile-dir "$work/profiles" \
    --svg-dir "$work/out_frost_user/svgs" \
    --html-dir "$work/out_frost_user/html"
  [ "$status" -eq 0 ]

  local svg
  for svg in scaling-curves.svg speedup-ratios.svg alloc-scaling.svg opt-deltas.svg; do
    [ -s "$work/out1/svgs/$svg" ]
    cmp -s "$work/out1/svgs/$svg" "$work/out2/svgs/$svg"
    cmp -s "$work/out1/svgs/$svg" "$work/out_frost_user/svgs/$svg"
    # Byte-stable provenance footer on every SVG.
    grep -Fq 'Provenance: rev=833aff32 dirty=false | rustc 1.99.1 | Apple M2 Pro' "$work/out1/svgs/$svg"
  done
  cmp -s "$work/out1/html/index.html" "$work/out2/html/index.html"
  cmp -s "$work/out1/html/index.html" "$work/out_frost_user/html/index.html"

  # Every SVG is well-formed XML.
  run "$py" -I -c "import glob, sys, xml.etree.ElementTree as ET
for f in sorted(glob.glob(sys.argv[1] + '/*.svg')):
    ET.parse(f)" "$work/out1/svgs"
  [ "$status" -eq 0 ]

  # Semantic checks: min-max n=7, same-revision wins & losses in speedup-ratios (ZERO REVERTs),
  # REVERT + untimed 'not timed' strictly in opt-deltas.svg, allocs, control-shift warning, union explorer.
  grep -Fq 'within-run min' "$work/out1/svgs/scaling-curves.svg"
  grep -Fq 'n=7' "$work/out1/svgs/scaling-curves.svg"
  grep -Fq 'Rule: highest and lowest Control/Frost ratio per family' "$work/out1/svgs/speedup-ratios.svg"
  grep -Fq '2.00x' "$work/out1/svgs/speedup-ratios.svg"
  grep -Fq '0.50x' "$work/out1/svgs/speedup-ratios.svg"
  run grep -Fq '[REVERT]' "$work/out1/svgs/speedup-ratios.svg"
  [ "$status" -ne 0 ]
  grep -Fq '[KEEP]' "$work/out1/svgs/opt-deltas.svg"
  grep -Fq '[REVERT]' "$work/out1/svgs/opt-deltas.svg"
  grep -Fq 'not timed [REVERT]' "$work/out1/svgs/opt-deltas.svg"
  grep -Fq 'build.hash_multimap' "$work/out1/svgs/alloc-scaling.svg"
  grep -Fq 'Control Shift Warnings' "$work/out1/html/index.html"
  grep -Fq 'normal.hash_map.n64.std.lookup.hit_50' "$work/out1/html/index.html"
  # Candidate-only scaling case appears in the union explorer JSON payload with baseline_ns=null.
  grep -Fq '"case":"scaling.ordered_map.n1000.frost.lookup.hit_50"' "$work/out1/html/index.html"
  grep -Fq '"baseline_ns":null' "$work/out1/html/index.html"

  # Safe locally staged profile summary (zero external '../' relative paths).
  [ -f "$work/out1/html/profiles/profile-01-top-symbols.tsv" ]
  grep -Fq 'href="profiles/profile-01-top-symbols.tsv"' "$work/out1/html/index.html"
  run grep -Fq '../profiles' "$work/out1/html/index.html"
  [ "$status" -ne 0 ]

  # Strict PII / path / hostname / UUID / flag / timestamp / XSS absence across ALL outputs.
  local artifact leak
  for artifact in "$work"/out1/svgs/*.svg "$work/out1/html/index.html" "$work/out1/html/profiles/profile-01-top-symbols.tsv"; do
    for leak in '/Users/alice' '/opt/private' 'build-box.corp.local' '550e8400-e29b-41d4-a716-446655440000' \
      '2026-12-10T01:02:03Z' 'https://evil.example' 'RUSTFLAGS' '<script>alert(1)</script>'; do
      run grep -Fq "$leak" "$artifact"
      [ "$status" -ne 0 ]
    done
    run grep -Eq '(href|src)=["'\'']https?://' "$artifact"
    [ "$status" -ne 0 ]
  done
}

@test "bench-visualize keeps speedup-ratios strictly same-revision under partial candidate input" {
  local viz_script="$BATS_TEST_DIRNAME/../../scripts/bench-visualize.py"
  local py="${PYTHON:-python3}"
  local work="$BATS_TEST_TMPDIR/viz-partial"
  mkdir -p "$work/base/native" "$work/cand_no_ctrl/native" "$work/cand_one_pair/native" \
    "$work/out1/svgs" "$work/out1/html" "$work/out2/svgs" "$work/out2/html"

  cat >"$work/base/native/frost-stored.hashed_collections.csv" <<'CSV'
case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns
normal.ordered_map.n64.frost.lookup.hit_50,100,1000.0,990.0,1010.0,990,995,1000,1000,1005,1008,1010
normal.ordered_map.n64.std.lookup.hit_50,100,500.0,495.0,505.0,495,498,500,500,502,504,505
normal.hash_map.n64.frost.lookup.hit_50,100,1000.0,990.0,1010.0,990,995,1000,1000,1005,1008,1010
normal.hash_map.n64.std.lookup.hit_50,100,500.0,495.0,505.0,495,498,500,500,502,504,505
CSV

  # Candidate contains ONLY Frost rows (zero controls): must NOT divide baseline 500 by candidate 200 -> 2.50x!
  cat >"$work/cand_no_ctrl/native/frost-stored.hashed_collections.csv" <<'CSV'
case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns
normal.ordered_map.n64.frost.lookup.hit_50,100,200.0,195.0,205.0,195,198,200,200,202,204,205
CSV

  run "$py" -I "$viz_script" \
    --baseline "$work/base" \
    --candidate "$work/cand_no_ctrl" \
    --svg-dir "$work/out1/svgs" \
    --html-dir "$work/out1/html"
  [ "$status" -eq 0 ]
  grep -Fq 'No same-revision Frost-vs-Control pairs found' "$work/out1/svgs/speedup-ratios.svg"
  run grep -Fq '2.50x' "$work/out1/svgs/speedup-ratios.svg"
  [ "$status" -ne 0 ]

  # Candidate has one matched pair (3.00x) and one unmatched Frost case: only the matched candidate pair is plotted.
  cat >"$work/cand_one_pair/native/frost-stored.hashed_collections.csv" <<'CSV'
case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns
normal.ordered_map.n64.frost.lookup.hit_50,100,100.0,95.0,105.0,95,98,100,100,102,104,105
normal.ordered_map.n64.std.lookup.hit_50,100,300.0,295.0,305.0,295,298,300,300,302,304,305
normal.hash_map.n64.frost.lookup.hit_50,100,200.0,195.0,205.0,195,198,200,200,202,204,205
CSV

  run "$py" -I "$viz_script" \
    --baseline "$work/base" \
    --candidate "$work/cand_one_pair" \
    --svg-dir "$work/out2/svgs" \
    --html-dir "$work/out2/html"
  [ "$status" -eq 0 ]
  grep -Fq '3.00x' "$work/out2/svgs/speedup-ratios.svg"
  grep -Fq '1 Frost case(s) without a same-revision control were omitted' "$work/out2/svgs/speedup-ratios.svg"
  run grep -Fq '2.50x' "$work/out2/svgs/speedup-ratios.svg"
  [ "$status" -ne 0 ]
}

@test "bench-visualize rejects quick-mode and malformed CSVs, blocks profile symlink escapes, and preserves prior bytes atomically on failure" {
  local viz_script="$BATS_TEST_DIRNAME/../../scripts/bench-visualize.py"
  local py="${PYTHON:-python3}"
  local work="$BATS_TEST_TMPDIR/viz-atomic"
  mkdir -p "$work/good/native" "$work/quick/native" "$work/bad_width/native" \
    "$work/svgs" "$work/html" "$work/snap/svgs" "$work/snap/html" \
    "$work/outside" "$work/profiles/escaped"

  cat >"$work/good/native/frost-stored.hashed_collections.csv" <<'CSV'
case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns
normal.ordered_map.n64.frost.lookup.hit_50,100,1000.0,990.0,1010.0,990,995,1000,1000,1005,1008,1010
normal.ordered_map.n64.std.lookup.hit_50,100,1500.0,1490.0,1510.0,1490,1495,1500,1500,1505,1508,1510
CSV

  cat >"$work/quick/native/frost-stored.hashed_collections.csv" <<'CSV'
# frost-bench mode=quick publishable=false
case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns
normal.ordered_map.n64.frost.lookup.hit_50,100,900.0,890.0,910.0,890,895,900,900,905,908,910
CSV

  cat >"$work/bad_width/native/frost-stored.hashed_collections.csv" <<'CSV'
case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns
normal.ordered_map.n64.frost.lookup.hit_50,100,900.0
CSV

  # Initial valid render + snapshot of prior bytes.
  run "$py" -I "$viz_script" --baseline "$work/good" --svg-dir "$work/svgs" --html-dir "$work/html"
  [ "$status" -eq 0 ]
  cp "$work"/svgs/*.svg "$work/snap/svgs/"
  cp "$work/html/index.html" "$work/snap/html/index.html"

  # Quick-mode CSV rejected with exit 2; prior bytes preserved untouched.
  run "$py" -I "$viz_script" --baseline "$work/quick" --svg-dir "$work/svgs" --html-dir "$work/html"
  [ "$status" -eq 2 ]
  [[ "$output" == *'non-publishable'* ]]
  local svg
  for svg in scaling-curves.svg speedup-ratios.svg alloc-scaling.svg opt-deltas.svg; do
    cmp -s "$work/snap/svgs/$svg" "$work/svgs/$svg"
  done
  cmp -s "$work/snap/html/index.html" "$work/html/index.html"

  # Malformed width CSV rejected with exit 2; prior bytes preserved untouched.
  run "$py" -I "$viz_script" --baseline "$work/bad_width" --svg-dir "$work/svgs" --html-dir "$work/html"
  [ "$status" -eq 2 ]
  for svg in scaling-curves.svg speedup-ratios.svg alloc-scaling.svg opt-deltas.svg; do
    cmp -s "$work/snap/svgs/$svg" "$work/svgs/$svg"
  done
  cmp -s "$work/snap/html/index.html" "$work/html/index.html"

  # Mid-publish failure (destination index.html blocked by a directory) rolls back ALL 4 SVGs to exact prior bytes.
  cat >"$work/good2.csv" <<'CSV'
case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns
normal.ordered_map.n64.frost.lookup.hit_50,100,500.0,490.0,510.0,490,495,500,500,505,508,510
normal.ordered_map.n64.std.lookup.hit_50,100,1500.0,1490.0,1510.0,1490,1495,1500,1500,1505,1508,1510
CSV
  mkdir -p "$work/blocked_html/index.html"
  run "$py" -I "$viz_script" --baseline "$work/good2.csv" --svg-dir "$work/svgs" --html-dir "$work/blocked_html"
  [ "$status" -ne 0 ]
  for svg in scaling-curves.svg speedup-ratios.svg alloc-scaling.svg opt-deltas.svg; do
    cmp -s "$work/snap/svgs/$svg" "$work/svgs/$svg"
  done

  # Symlink escaping --profile-dir is ignored and never published.
  printf 'samples\tpct\tsymbol\n10\t100.0%%\tsecret_outside_symbol\n' >"$work/outside/top-symbols.tsv"
  ln -s "$work/outside/top-symbols.tsv" "$work/profiles/escaped/top-symbols.tsv"
  run "$py" -I "$viz_script" --baseline "$work/good" --profile-dir "$work/profiles" \
    --svg-dir "$work/out_esc/svgs" --html-dir "$work/out_esc/html"
  [ "$status" -eq 0 ]
  run grep -Fq 'secret_outside_symbol' "$work/out_esc/html/index.html"
  [ "$status" -ne 0 ]
}

@test "bench-visualize matches committed perf-wave docs/benchmark-assets SVGs byte-for-byte" {
  local repo="$BATS_TEST_DIRNAME/../.."
  local py="${PYTHON:-python3}"
  local out_dir="$BATS_TEST_TMPDIR/perf-wave-viz"
  mkdir -p "$out_dir/svgs" "$out_dir/html"

  run "$py" -I "$repo/scripts/bench-visualize.py" \
    --baseline "$repo/verification/benchmarks/w1-baseline" \
    --candidate "$repo/verification/benchmarks/perf-wave" \
    --alloc-input "$repo/verification/benchmarks/perf-wave/alloc" \
    --results-tsv "$repo/verification/benchmarks/perf-wave/results-ledger.tsv" \
    --tags-root "$repo" \
    --svg-dir "$out_dir/svgs" \
    --html-dir "$out_dir/html"
  [ "$status" -eq 0 ]

  local svg
  for svg in scaling-curves.svg speedup-ratios.svg alloc-scaling.svg opt-deltas.svg; do
    cmp -s "$repo/docs/benchmark-assets/$svg" "$out_dir/svgs/$svg"
  done

  # Committed perf-wave ledger enforces normalized 17-column 40-hex / NA / none grammar
  # and committed native sidecars are allowlisted provenance.json (no raw host.json).
  run find "$repo/verification/benchmarks/perf-wave/native" -name '*.host.json'
  [ "$status" -eq 0 ]
  [ -z "$output" ]
  # shellcheck disable=SC2016
  jq -Rs -e '
    (split("\n") | map(select(length > 0))) as $lines |
    ($lines[0] == "iter\thyp_id\tbead_id\tbase_sha\tcand_sha\tdecision\tbench_target\tprimary_case\trounds\taa_noise_pct\tbefore_ns\tafter_ns\tspeedup_ratio\tallocs_before_after\tbytes_before_after\tworst_guardrail_and_delta\tnotes") and
    all($lines[1:][];
      (split("\t")) as $c |
      ($c | length == 17) and
      ($c[0] | test("^[0-9]+$")) and
      ($c[3] | test("^[0-9a-f]{40}$")) and
      (if ($c[5] == "REVERT" or $c[5] == "BLOCKED") then ($c[4] == "none") else ($c[4] | test("^[0-9a-f]{40}$")) end) and
      ($c[5] | test("^(KEEP|KEEP_ALLOC_UNVERIFIED|REVERT|BLOCKED)$")) and
      ($c[8] | test("^[0-9]+$")) and
      ($c[9] | test("^[0-9]+(\\.[0-9]+)?$")) and
      ($c[10] | test("^([0-9]+(\\.[0-9]+)?|NA)$")) and
      ($c[11] | test("^([1-9][0-9]*(\\.[0-9]+)?|0\\.[0-9]*[1-9][0-9]*|NA)$")) and
      ($c[12] | test("^([1-9][0-9]*(\\.[0-9]+)?|0\\.[0-9]*[1-9][0-9]*|NA)$")) and
      ($c[13] | test("^([0-9]+/[0-9]+|NA)$")) and
      ($c[14] | test("^([0-9]+/[0-9]+|NA)$"))
    )
  ' "$repo/verification/benchmarks/perf-wave/results-ledger.tsv"
}
