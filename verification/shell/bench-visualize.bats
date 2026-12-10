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
csv_only.spoof_host09.lookup,100,900.0,880.0,920.0,880,890,895,900,905,910,920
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

  # Include hostile path, foreign bare hostname in guardrail, UUID, timestamp, URL, compiler flag, XSS, and untimed REVERT.
  cat >"$work/results.tsv" <<'TSV'
iter	hyp_id	bead_id	base_sha	cand_sha	decision	bench_target	primary_case	rounds	aa_noise_pct	before_ns	after_ns	speedup_ratio	allocs_before_after	bytes_before_after	worst_guardrail_and_delta	notes
1	H-N3a	frost-9fn.2	1111111111111111111111111111111111111111	2222222222222222222222222222222222222222	KEEP	hashed_collections	normal.ordered_map.n4096.frost.lookup.hit_50	3	1.2	4864.0	2432.0	2.000	1/1	16384/16384	none	clean win
2	H-N9x	frost-9fn.2	2222222222222222222222222222222222222222	none	REVERT	hashed_collections	normal.hash_map.n4096.frost.lookup.hit_50	3	1.2	1640.0	1750.0	0.937	1/2	16384/32768	foreignbox07:+4.2% </script><script>alert(1)</script>	/Users/alice/secret /opt/private/ws build-box.corp.local 550e8400-e29b-41d4-a716-446655440000 2026-12-10T01:02:03Z https://evil.example/leak RUSTFLAGS=-Ctarget-cpu=native
3	H-C1b-r1	frost-9fn.5	2222222222222222222222222222222222222222	none	REVERT	exotic_mphf	mphf.random_u64.64b.n16384.hit_100.mphf_map.get	0	4.48	15677.0	NA	NA	0/0	0/0	bpk_0..N_seed13:4.602>4.50	untimed rejection
4	H-C1b-r2	frost-9fn.5	2222222222222222222222222222222222222222	none	REVERT	exotic_mphf	mphf.random_u64.64b.n16384.hit_100.mphf_map.get	0	4.48	15677.0	NA	NA	0/0	0/0	bpk_secretbox07:4.602>4.50	unregistered bpk suffix must be dropped
5	H-C1b-r3	frost-9fn.5	2222222222222222222222222222222222222222	none	REVERT	exotic_mphf	mphf.random_u64.64b.n16384.hit_100.mphf_map.get	0	4.48	15677.0	NA	NA	0/0	0/0	unregistered.host07:+4.2%	unregistered dotted guardrail must be dropped
6	H-C1b-r4	frost-9fn.5	2222222222222222222222222222222222222222	none	REVERT	exotic_mphf	mphf.random_u64.64b.n16384.hit_100.mphf_map.get	0	4.48	15677.0	NA	NA	0/0	0/0	csv_only.spoof_host09.lookup:+4.2%	csv-only case must not self-register as ledger guardrail
7	H-C1b-r5	frost-9fn.5	2222222222222222222222222222222222222222	none	REVERT	exotic_mphf	mphf.random_u64.64b.n16384.hit_100.mphf_map.get	0	4.48	15677.0	NA	NA	0/0	0/0	bpk_random_u64_seed13:4.20<=4.50	multi-underscore allowlisted bpk metric preserved
TSV

  # Real bench-profile.sh observation.json producer schema (top-level bench_pkg + bench_target,
  # string target triple), plus crafted unregistered and legacy-object observations that MUST
  # both fall back to fixed profile-NN labels.
  mkdir -p "$work/profiles/hashed_collections.MkTmp99X" \
    "$work/profiles/unregistered_craft" \
    "$work/profiles/legacy_object_craft" \
    "$work/profiles_renamed/foreignhost-bob-capture" \
    "$work/profiles_renamed/unregistered_craft_alt" \
    "$work/profiles_renamed/legacy_object_craft_alt"
  cat >"$work/profiles/hashed_collections.MkTmp99X/observation.json" <<'JSON'
{"schema":"frost-bench-profile-observation/v1","target":"aarch64-apple-darwin","bench_pkg":"frost-stored","bench_target":"hashed_collections"}
JSON
  cat >"$work/profiles/unregistered_craft/observation.json" <<'JSON'
{"schema":"frost-bench-profile-observation/v1","target":"aarch64-apple-darwin","bench_pkg":"alice-macbook","bench_target":"secret_host_bench"}
JSON
  cat >"$work/profiles/legacy_object_craft/observation.json" <<'JSON'
{"schema":"frost-bench-profile-observation/v1","target":{"package":"carol-laptop","bench":"private_target"}}
JSON
  cp "$work/profiles/hashed_collections.MkTmp99X/observation.json" "$work/profiles_renamed/foreignhost-bob-capture/observation.json"
  cp "$work/profiles/unregistered_craft/observation.json" "$work/profiles_renamed/unregistered_craft_alt/observation.json"
  cp "$work/profiles/legacy_object_craft/observation.json" "$work/profiles_renamed/legacy_object_craft_alt/observation.json"
  cat >"$work/profiles/hashed_collections.MkTmp99X/top-symbols.tsv" <<'TSV'
samples	pct	symbol
42	70.0%	frost::ordered::lookup
18	30.0%	/Users/alice/private/frame
10	10.0%	build-box.corp.local
5	5.0%	550e8400-e29b-41d4-a716-446655440000
TSV
  cat >"$work/profiles/unregistered_craft/top-symbols.tsv" <<'TSV'
samples	pct	symbol
12	100.0%	frost::filter::probe
TSV
  cat >"$work/profiles/legacy_object_craft/top-symbols.tsv" <<'TSV'
samples	pct	symbol
9	100.0%	frost::mphf::probe
TSV
  cp "$work/profiles/hashed_collections.MkTmp99X/top-symbols.tsv" "$work/profiles_renamed/foreignhost-bob-capture/top-symbols.tsv"
  cp "$work/profiles/unregistered_craft/top-symbols.tsv" "$work/profiles_renamed/unregistered_craft_alt/top-symbols.tsv"
  cp "$work/profiles/legacy_object_craft/top-symbols.tsv" "$work/profiles_renamed/legacy_object_craft_alt/top-symbols.tsv"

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

  # Renamed capture dir with foreign host/user basename MUST yield byte-identical output and zero basename leakage.
  mkdir -p "$work/out_renamed/svgs" "$work/out_renamed/html"
  USER=map HOME=/Users/map run "$py" -I "$viz_script" \
    --baseline "$work/base" \
    --candidate "$work/cand" \
    --alloc-input "$work/alloc.json" \
    --results-tsv "$work/results.tsv" \
    --profile-dir "$work/profiles_renamed" \
    --svg-dir "$work/out_renamed/svgs" \
    --html-dir "$work/out_renamed/html"
  [ "$status" -eq 0 ]
  cmp -s "$work/out1/html/index.html" "$work/out_renamed/html/index.html"
  grep -Fq '"label":"frost-stored/hashed_collections"' "$work/out1/html/index.html"
  grep -Fq '"label":"profile-02"' "$work/out1/html/index.html"
  grep -Fq '"label":"profile-03"' "$work/out1/html/index.html"
  grep -Fq 'bpk_0..N_seed13:4.602\u003e4.50' "$work/out1/html/index.html"
  grep -Fq 'bpk_random_u64_seed13:4.20\u003c=4.50' "$work/out1/html/index.html"
  # CSV-only unregistered case MUST NOT self-register as a ledger guardrail display string.
  run grep -Fq 'csv_only.spoof_host09.lookup:+4.2%' "$work/out1/svgs/opt-deltas.svg"
  [ "$status" -ne 0 ]
  run grep -Fq 'csv_only.spoof_host09.lookup:+4.2%' "$work/out1/html/index.html"
  [ "$status" -ne 0 ]

  # Home-root USER redaction and full _ALLOWED_BPK_METRICS (including multi-underscore metrics).
  USER=map run "$py" -I -B -c 'import importlib.util, sys
spec = importlib.util.spec_from_file_location("bv", sys.argv[1])
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
assert mod.sanitize_text("bag/map") == "bag/map", mod.sanitize_text("bag/map")
assert "map" not in mod.sanitize_text("/Users/map/secret")
for metric in sorted(mod._ALLOWED_BPK_METRICS):
    assert mod.parse_guardrail_field(f"{metric}:4.20<=4.50", set())[2] == f"{metric}:4.20<=4.50", metric
    assert mod.parse_guardrail_field(f"{metric}_seed13:4.20<=4.50", set())[2] == f"{metric}_seed13:4.20<=4.50", metric
assert "bpk_random_u64" in mod._ALLOWED_BPK_METRICS
assert "bpk_elias_fano" in mod._ALLOWED_BPK_METRICS
assert mod.parse_guardrail_field("bpk_secretbox07:4.60>4.50", set())[2] == "none"
assert mod.parse_guardrail_field("bpk_secretbox07_seed13:4.60>4.50", set())[2] == "none"' "$viz_script"
  [ "$status" -eq 0 ]

  # Strict PII / path / hostname / UUID / flag / timestamp / XSS / dir-basename absence across ALL outputs.
  local artifact leak
  for artifact in "$work"/out1/svgs/*.svg "$work/out1/html/index.html" "$work/out1/html/profiles/profile-01-top-symbols.tsv"; do
    for leak in '/Users/alice' '/opt/private' 'build-box.corp.local' '550e8400-e29b-41d4-a716-446655440000' \
      '2026-12-10T01:02:03Z' 'https://evil.example' 'RUSTFLAGS' '<script>alert(1)</script>' \
      'MkTmp99X' 'foreignhost' 'foreignbox07' 'alice-macbook' 'secret_host_bench' \
      'carol-laptop' 'private_target' 'bpk_secretbox07' 'unregistered.host07'; do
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

  # Single-directory mixed-revision provenance sidecars MUST be rejected (exit 2), never silently paired.
  mkdir -p "$work/mixed_rev/native" "$work/out_mixed/svgs" "$work/out_mixed/html"
  cat >"$work/mixed_rev/native/frost-stored.a.csv" <<'CSV'
case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns
normal.ordered_map.n64.frost.lookup.hit_50,100,100.0,95.0,105.0,95,98,100,100,102,104,105
CSV
  cat >"$work/mixed_rev/native/frost-stored.a.provenance.json" <<'JSON'
{"schema":"frost-bench-provenance/v1","source_revision":"1111111111111111111111111111111111111111","source_dirty":false,"rustc":"rustc 1.99.1","cpu_model":"Apple M2 Pro"}
JSON
  cat >"$work/mixed_rev/native/frost-stored.b.csv" <<'CSV'
case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns
normal.ordered_map.n64.std.lookup.hit_50,100,500.0,495.0,505.0,495,498,500,500,502,504,505
CSV
  cat >"$work/mixed_rev/native/frost-stored.b.provenance.json" <<'JSON'
{"schema":"frost-bench-provenance/v1","source_revision":"2222222222222222222222222222222222222222","source_dirty":false,"rustc":"rustc 1.99.1","cpu_model":"Apple M2 Pro"}
JSON
  run "$py" -I "$viz_script" \
    --baseline "$work/mixed_rev" \
    --svg-dir "$work/out_mixed/svgs" \
    --html-dir "$work/out_mixed/html"
  [ "$status" -eq 2 ]
  [[ "$output" == *'conflicting source_revision'* ]]

  # Cross-target isolation: Frost in target A and Control in target B at the SAME revision do NOT cross-pair.
  mkdir -p "$work/cross_target/native" "$work/out_cross/svgs" "$work/out_cross/html"
  cp "$work/mixed_rev/native/frost-stored.a.csv" "$work/cross_target/native/frost-stored.a.csv"
  cp "$work/mixed_rev/native/frost-stored.a.provenance.json" "$work/cross_target/native/frost-stored.a.provenance.json"
  cp "$work/mixed_rev/native/frost-stored.b.csv" "$work/cross_target/native/frost-stored.b.csv"
  cp "$work/mixed_rev/native/frost-stored.a.provenance.json" "$work/cross_target/native/frost-stored.b.provenance.json"
  run "$py" -I "$viz_script" \
    --baseline "$work/cross_target" \
    --svg-dir "$work/out_cross/svgs" \
    --html-dir "$work/out_cross/html"
  [ "$status" -eq 0 ]
  grep -Fq 'No same-revision Frost-vs-Control pairs found' "$work/out_cross/svgs/speedup-ratios.svg"

  # Distinct 40-hex commits sharing an identical 8-char prefix MUST still be rejected (exit 2).
  mkdir -p "$work/prefix_collision/native" "$work/out_prefix/svgs" "$work/out_prefix/html"
  cp "$work/mixed_rev/native/frost-stored.a.csv" "$work/prefix_collision/native/frost-stored.a.csv"
  cp "$work/mixed_rev/native/frost-stored.b.csv" "$work/prefix_collision/native/frost-stored.b.csv"
  cat >"$work/prefix_collision/native/frost-stored.a.provenance.json" <<'JSON'
{"schema":"frost-bench-provenance/v1","source_revision":"11111111aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","source_dirty":false,"rustc":"rustc 1.99.1","cpu_model":"Apple M2 Pro"}
JSON
  cat >"$work/prefix_collision/native/frost-stored.b.provenance.json" <<'JSON'
{"schema":"frost-bench-provenance/v1","source_revision":"11111111bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","source_dirty":false,"rustc":"rustc 1.99.1","cpu_model":"Apple M2 Pro"}
JSON
  run "$py" -I "$viz_script" \
    --baseline "$work/prefix_collision" \
    --svg-dir "$work/out_prefix/svgs" \
    --html-dir "$work/out_prefix/html"
  [ "$status" -eq 2 ]
  [[ "$output" == *'conflicting source_revision'* ]]

  # Two separate unknown-revision CSVs resolving to the SAME (package, target) MUST NOT cross-pair.
  mkdir -p "$work/unknown_split/native" "$work/out_unknown_split/svgs" "$work/out_unknown_split/html"
  cat >"$work/unknown_split/native/part1.csv" <<'CSV'
case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns
normal.ordered_map.n64.frost.lookup.hit_50,100,100.0,95.0,105.0,95,98,100,100,102,104,105
CSV
  cat >"$work/unknown_split/native/part2.csv" <<'CSV'
case,iterations,median_ns,min_ns,max_ns,sample_1_ns,sample_2_ns,sample_3_ns,sample_4_ns,sample_5_ns,sample_6_ns,sample_7_ns
normal.ordered_map.n64.std.lookup.hit_50,100,500.0,495.0,505.0,495,498,500,500,502,504,505
CSV
  run "$py" -I "$viz_script" \
    --baseline "$work/unknown_split" \
    --svg-dir "$work/out_unknown_split/svgs" \
    --html-dir "$work/out_unknown_split/html"
  [ "$status" -eq 0 ]
  grep -Fq 'No same-revision Frost-vs-Control pairs found' "$work/out_unknown_split/svgs/speedup-ratios.svg"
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

  # Fault injection for atomic publisher:
  # (1) Mid-write staging failure cleans up the partial temp file immediately.
  # (2) Failed rollback rename preserves the backup copy and logs its recovery path on stderr.
  run "$py" -I -B -c 'import importlib.util, os, pathlib, sys
spec = importlib.util.spec_from_file_location("bv", sys.argv[1])
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
work = pathlib.Path(sys.argv[2])

# Case 1: mid-write staging failure leaves zero stray temp files.
d1 = work / "fi_stage"
d1.mkdir()
dest_a = d1 / "a.svg"
dest_a.write_text("orig-a", encoding="utf-8")
def bad_write(fd, content):
    os.write(fd, b"partial")
    os.close(fd)
    raise OSError("injected ENOSPC")
try:
    mod.publish_bundle_atomically([(dest_a, "new-a")], _write_fn=bad_write)
    raise AssertionError("expected OSError")
except OSError:
    pass
assert dest_a.read_text(encoding="utf-8") == "orig-a"
assert [p.name for p in d1.iterdir()] == ["a.svg"], list(d1.iterdir())

# Case 2: failed rollback rename preserves backup copy and logs recovery path.
d2 = work / "fi_rollback"
d2.mkdir()
f1 = d2 / "first.svg"
f2 = d2 / "second.svg"
f1.write_text("orig-1", encoding="utf-8")
f2.write_text("orig-2", encoding="utf-8")
calls = {"n": 0}
def flaky_replace(src, dst):
    calls["n"] += 1
    if calls["n"] == 1:
        return os.replace(src, dst)
    raise OSError(f"injected replace failure on {dst}")
try:
    mod.publish_bundle_atomically([(f1, "new-1"), (f2, "new-2")], _replace_fn=flaky_replace)
    raise AssertionError("expected OSError")
except OSError:
    pass
baks = sorted(d2.glob(".first.svg.bak.*"))
assert len(baks) == 1, f"expected preserved backup, got {list(d2.iterdir())}"
assert baks[0].read_text(encoding="utf-8") == "orig-1"
' "$viz_script" "$work"
  [ "$status" -eq 0 ]
  [[ "$output" == *'recovery backup preserved'* ]]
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

  # Committed allocation archives match their recorded source_revision rosters, and
  # manifest.json baab_receipts mirror primary_pairs, aa_band_derivation, rustc, and patch flags.
  if git -C "$repo" cat-file -e fcf9e6e0ed1d6c75af251593ea3c16e1da78e31d:crates/frost-collections/verification/metadata/allocation-rosters.json 2>/dev/null; then
    run "${FROST_TEST_BASH:-bash}" "$repo/scripts/check-alloc-roster.sh" \
      --repo-root "$repo" \
      --verify-archive "$repo/verification/benchmarks/perf-wave/alloc/allocation_accounting.json"
    [ "$status" -eq 0 ]
    run "${FROST_TEST_BASH:-bash}" "$repo/scripts/check-alloc-roster.sh" \
      --repo-root "$repo" \
      --verify-archive "$repo/verification/benchmarks/perf-wave/alloc/exotic_alloc_accounting.json"
    [ "$status" -eq 0 ]
  fi

  run "$py" -I -B -c 'import hashlib, json, pathlib, sys
root = pathlib.Path(sys.argv[1])
manifest = json.loads((root / "manifest.json").read_text(encoding="utf-8"))
assert len(manifest["baab_receipts"]) == 8
for entry in manifest["baab_receipts"]:
    p = root / entry["path"]
    doc = json.loads(p.read_text(encoding="utf-8"))
    assert hashlib.sha256(p.read_bytes()).hexdigest() == entry["sha256"], entry["path"]
    for key in ("rustc", "before_arm_patched", "after_arm_patched", "aa_receipt", "primary_pairs", "aa_band_derivation"):
        assert entry[key] == doc[key], (entry["path"], key)
    deriv = doc["aa_band_derivation"]
    assert deriv["method"] in ("verified_aa_receipt", "aa_calibration_run", "manual_threshold")
    if deriv["method"] == "verified_aa_receipt":
        aa_path = root / deriv["aa_receipt"]
        assert hashlib.sha256(aa_path.read_bytes()).hexdigest() == deriv["aa_receipt_sha256"]
        assert deriv["aa_control_case_match"] is True
' "$repo/verification/benchmarks/perf-wave"
  [ "$status" -eq 0 ]
}
