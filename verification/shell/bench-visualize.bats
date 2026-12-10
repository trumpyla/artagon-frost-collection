#!/usr/bin/env bats
# Target: scripts/bench-visualize.py under python3 -I (pure stdlib, offline,
# strict PII/path/timestamp stripping, HTML escaping, byte-identical SVGs).

@test "bench-visualize emits byte-identical offline SVGs and HTML, escapes hostile text, and shows wins, losses, and REVERTs" {
  local viz_script="$BATS_TEST_DIRNAME/../../scripts/bench-visualize.py"
  local py="${PYTHON:-python3}"
  local work="$BATS_TEST_TMPDIR/viz-fixture"
  mkdir -p "$work/base/native" "$work/cand/native" "$work/profiles/run1" \
    "$work/out1/svgs" "$work/out1/html" "$work/out2/svgs" "$work/out2/html"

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

  cat >"$work/cand/native/frost-stored.hashed_collections.csv" <<'CSV'
case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns
normal.ordered_map.n64.frost.lookup.hit_50,100,900.0,880.0,920.0,880,890,895,900,905,910,920
normal.ordered_map.n4096.frost.lookup.hit_50,100,2432.0,2400.0,2500.0,2400,2410,2420,2432,2450,2480,2500
normal.hash_map.n4096.frost.lookup.hit_50,100,1750.0,1700.0,1800.0,1700,1710,1730,1750,1770,1790,1800
CSV

  cat >"$work/alloc.json" <<'JSON'
{
  "suite": "allocation_accounting",
  "cases": [
    {"case": "build.hash_multimap", "allocs": 1037, "reallocs": 8, "bytes": 155668},
    {"case": "freeze.hash_map", "allocs": 0, "reallocs": 0, "bytes": 0}
  ]
}
JSON

  # Include hostile path, timestamp, URL, and HTML/script payload to verify strict sanitization.
  cat >"$work/results.tsv" <<'TSV'
iter	hyp_id	bead_id	base_sha	cand_sha	decision	bench_target	primary_case	rounds	aa_noise_pct	before_ns	after_ns	speedup_ratio	allocs_before_after	bytes_before_after	worst_guardrail_and_delta	notes
1	H-N3a	frost-9fn.2	aaa	bbb	KEEP	hashed_collections	normal.ordered_map.n4096.frost.lookup.hit_50	3	1.2	4864.0	2432.0	2.000	1->1	16384->16384	none	clean win
2	H-N9x	frost-9fn.2	bbb	ccc	REVERT	hashed_collections	normal.hash_map.n4096.frost.lookup.hit_50	3	1.2	1640.0	1750.0	0.937	1->2	16384->32768	</script><script>alert(1)</script>	/Users/alice/secret 2026-12-10T01:02:03Z https://evil.example/leak
TSV

  cat >"$work/profiles/run1/top-symbols.tsv" <<'TSV'
samples	pct	symbol
42	70.0%	frost::ordered::lookup
18	30.0%	/Users/alice/private/frame
TSV

  run "$py" -I "$viz_script" \
    --baseline "$work/base" \
    --candidate "$work/cand" \
    --alloc-input "$work/alloc.json" \
    --results-tsv "$work/results.tsv" \
    --profile-dir "$work/profiles" \
    --svg-dir "$work/out1/svgs" \
    --html-dir "$work/out1/html"
  [ "$status" -eq 0 ]

  run "$py" -I "$viz_script" \
    --baseline "$work/base" \
    --candidate "$work/cand" \
    --alloc-input "$work/alloc.json" \
    --results-tsv "$work/results.tsv" \
    --profile-dir "$work/profiles" \
    --svg-dir "$work/out2/svgs" \
    --html-dir "$work/out2/html"
  [ "$status" -eq 0 ]

  # Byte-identical deterministic SVGs and HTML across consecutive runs.
  local svg
  for svg in scaling-curves.svg speedup-ratios.svg alloc-scaling.svg opt-deltas.svg; do
    [ -s "$work/out1/svgs/$svg" ]
    cmp -s "$work/out1/svgs/$svg" "$work/out2/svgs/$svg"
  done
  cmp -s "$work/out1/html/index.html" "$work/out2/html/index.html"

  # Every SVG is well-formed XML.
  run "$py" -I -c "import glob, sys, xml.etree.ElementTree as ET
for f in sorted(glob.glob(sys.argv[1] + '/*.svg')):
    ET.parse(f)" "$work/out1/svgs"
  [ "$status" -eq 0 ]

  # Required semantic chart elements: min-max n=7 label, wins (>1x), losses (<1x), REVERT, allocs.
  grep -Fq 'within-run min' "$work/out1/svgs/scaling-curves.svg"
  grep -Fq 'n=7' "$work/out1/svgs/scaling-curves.svg"
  grep -Fq '[REVERT]' "$work/out1/svgs/speedup-ratios.svg"
  grep -Fq '[KEEP]' "$work/out1/svgs/opt-deltas.svg"
  grep -Fq '[REVERT]' "$work/out1/svgs/opt-deltas.svg"
  grep -Fq 'build.hash_multimap' "$work/out1/svgs/alloc-scaling.svg"

  # Strict offline & PII / path / timestamp / XSS sanitization checks across SVGs and HTML.
  local artifact
  for artifact in "$work"/out1/svgs/*.svg "$work/out1/html/index.html"; do
    run grep -Fq '/Users/alice' "$artifact"
    [ "$status" -ne 0 ]
    run grep -Fq '2026-12-10T01:02:03Z' "$artifact"
    [ "$status" -ne 0 ]
    run grep -Fq 'https://evil.example' "$artifact"
    [ "$status" -ne 0 ]
    run grep -Fq '<script>alert(1)</script>' "$artifact"
    [ "$status" -ne 0 ]
    run grep -Eq '(href|src)=["'\'']https?://' "$artifact"
    [ "$status" -ne 0 ]
  done
  # Profiler summary link is relative and included in HTML.
  grep -Fq 'top-symbols.tsv' "$work/out1/html/index.html"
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
}
