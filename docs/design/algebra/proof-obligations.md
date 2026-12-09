---
id: FROST-ALG-PROOFS
kind: spec
status: partial
owner_crate: workspace
superseded_by: null
updated: 2026-12-08
---

# Proof and implementation obligations

The catalog tracks 67 registered laws ([catalog.json](catalog.json)): 31
original formal-model obligations in the table below, 21 Phase `E2`
source-backed obligations (`BATCH-PARITY`, `ORD-RANGE-PARITY`,
`BAG-WIDTH-OVERFLOW`, `REJECT-OWNERSHIP`, `PROF-ADDITIVE`, and the 16 interval
laws in [intervals.md](intervals.md)), 9 Phase `E3` source-backed obligations
(3 Allen laws in [intervals.md](intervals.md) and 6 overlapping interval-tree
laws in [interval-trees.md](interval-trees.md)), and 6 Phase `E5` source-backed
exotic obligations (`PREFIX-COMMON`, `EF-SELECT`, `MPHF-EXACT`, `LPM-CANON`,
`LPM-SPECIFICITY`, and `LPM-INTERVAL-PARITY`) and 4 Phase `E6` obligations
(`STATIC-FUNC-DOMAIN`, `FILTER-NO-FN`, `FILTER-NON-SET`, and `PREFILTER-EXACT`)
in [exotic structures](exotic.md). The arguments here are mathematical
reasoning. The 80 Rust finite-model cases (`T-FORMAL_MODELS-001`..`080`)
enumerate their recorded domains and reproduce counterexamples. Twelve cases
enumerate their recorded domains and reproduce counterexamples. In the first
76 cases, twelve exercise real Frost types (`BimapEngine`, `Retain`,
`ExactLen`, and standard set/map/sequence wrappers) and 64 test pure reference
models. `BAGREL-COMP` remains deferred for production engines. The finite
models cover its mathematical definition. These checks establish semantics
within their stated bounds.

| ID | Contract | Argument / obligation | Evidence and limit |
| --- | --- | --- | --- |
| `FM-REFINE` | [Representation refinement](formal-model.md) | Safety implication with typed preconditions; separate progress and error obligations | definition; no generic executable implementation |
| `FM-OBS` | [Observable refinement](formal-model.md) | Allowed-trace sets model unspecified order; equality is stronger than refinement | definition; effect/representation counterexamples |
| `FM-PREFIX` | [Stream prefix soundness](formal-model.md) | Every emitted item justified; completeness must be separately established | definition; not exercised by the finite model |
| `DOM-EQ` | [Stable key equivalence](domains.md) | Equivalence classes require reflexivity, symmetry, transitivity and stability | obligation; the model generates equivalences by construction and does not test this law |
| `DOM-CONGRUENCE` | [Quotient congruence](domains.md) | Key-only operations constant on each equivalence class | finite functions/filters and representative counterexample |
| `DOM-VALID` | [Validation soundness](domains.md) | Successful admission implies predicate; completeness/termination not inferred | table of percentage boundary cases; general obligation |
| `DOM-NORMALIZE` | [Typed normalization](domains.md) | Separate raw meaning from valid-output equivalence; explicit embedding for idempotence | proof obligation; raw-to-integer example and constant-normalizer counterexample |
| `DOM-CODE` | [Code injectivity](domains.md) | Key-code inverse on image; existing IntKey has stronger full-value laws | proof obligation; current source mapping, no codec implementation executed |
| `DOM-IMAGE` | [Conversion homomorphisms](domains.md) | Total direct image preserves union; injection necessary/sufficient for intersection/difference/XOR; inclusion directions otherwise | proof argument plus all functions on three keys, each operation separately; bag pushforward of sum |
| `SET-BOOLEAN` | [Finite set laws](sets.md) | Membership laws, explicit universe and count formulas | bounded exhaustive equations and independent sorted merge |
| `SET-REP` | [Representative refinement](sets.md) | Left union/intersection associate; commutation, XOR reassociation, and two absorption/distribution orientations can fail | pointwise argument, metadata enumeration, pinned left rule |
| `MAP-LIFT` | [Map merge lifting](maps.md) | Lift collision resolver through absence and check totality/definedness | pointwise proof argument; finite overrides/sum/deletion counterexample |
| `BAG-LAWS` | [Count algebras](bags.md) | Natural sum versus max/min/monus/absolute difference | pointwise argument, exhaustive small counts and counterexamples |
| `COUNT-PARTIAL` | [Bounded count addition](bags.md) | Either association succeeds iff total fits; errors/traces separate | nonnegative arithmetic argument and a model with bound M=3 |
| `BAG-SUPPORT` | [Support projection](bags.md) | Preserves sum/max as union and min as intersection; not monus/XOR | pointwise proof and finite model |
| `SEQ-MONOID` | [Free monoid](sequences.md) | Concatenation identity/association, occurrence preservation | word argument and finite words |
| `SEQ-EFFECT` | [Execution effects](sequences.md) | Pure equations do not establish callback/error/drop equivalence | design obligation; future Rust effect/drop tests required |
| `MM-SUPPORT` | [Empty-fiber normalization](multimaps.md) | Canonical proposed multimap absent iff fiber empty; native maps may differ | definition and present-empty counterexample |
| `REL-COMP` | [Boolean relation composition](multimaps.md) | Existential witnesses; associative and union-distributive | witness proof argument and finite Boolean matrices |
| `BAGREL-COMP` | [Weighted composition](multimaps.md) | Sum of products counts derivations; cycle convergence is a separate question in [computed sets](execution-and-computed-sets.md) | finite double-sum argument; 2×2 matrices with weights 0..2, cross-checked against Boolean composition; deferred for production engines (math-only) |
| `BIMAP-CLOSED` | [Partial-bijection closure](bimaps.md) | Subsets/inverse/composition preserve both uniqueness projections | proof argument and all small partial bijections |
| `BIMAP-IDENTITY` | [Local inverse identities](bimaps.md) | Identities on domain/range; global finite identity requires finite universe | proof argument and finite model |
| `BIMAP-PARTIAL` | [Checked operations](bimaps.md) | Union partial definedness associates; checked XOR does not | subset proof argument; enumeration against validity of the three-way union; explicit conflict counterexample |
| `FROZEN-DENOTE` | [Phase transition](frozen.md) | Successful freeze of lawful family preserves denotation, not all representation details | typed contract; set-family freeze and thaw executed in operation sequences |
| `FROZEN-STABLE` | [Structural versus deep stability](frozen.md) | Fixed structure is not fixed heap payload or source revision | abstract heap counterexample; no Rust aliasing proof |
| `KNOW-BOUNDS` | [Incomplete set knowledge](execution-and-computed-sets.md) | Sound lower/upper transfer, exact for independent operands; not correlation-complete or error absorption | inclusion proof; soundness and tightness over all interval realizations on three keys |
| `DELTA-REPLAY` | [Revisioned overlays](execution-and-computed-sets.md) | Exact base plus ordered complete suffix; ordered compaction preserves result | fold decomposition argument; short histories against a last-event-wins reference |
| `BAG-MONUS` | [Difference identities](bags.md) | Ten identities of natural-number monus hold; four set-difference identities fail under the sum and min reading; no finite complete rule set | case argument; counts 0..6 and subsets of three keys in the model tests; non-axiomatizability cited, not proved |
| `BIMAP-COMPAT` | [Compatibility](bimaps.md) | Functional pair union iff both mixed products are partial identities; orthogonal implies compatible; not transitive; composition distributes over compatible union | proof argument; all 34 partial bijections on three keys, all pairs and triples, in the model tests |
| `CLOSURE-STABLE` | [Recursive weighted composition](execution-and-computed-sets.md) | Converges for every program iff the weight semiring is stable; N is not, Booleans are; capping commutes with sum and product | cited theorem, not re-proved; instances for elements 0..4, three-node graphs and caps 1..5 in the model tests |
| `CTX-KEY` | [Context in result keys](execution-and-computed-sets.md) | A reused result is keyed by every context component it depends on; reuse never upgrades a status | argument from `FM-REFINE`; a three-outcome toy model in the model tests; one reported production defect |

## Proof sketches beyond the tables

**Map lift.** Every key independently holds either absence or a payload.
Associativity of the lifted scalar operation gives associativity at every key,
therefore of finite maps. Conversely, singleton maps recover the scalar case.
Deleting/failing resolvers require the same argument over presence and definedness;
checking arithmetic only on successful payloads is insufficient.

**Inner join.** For each common key, both groupings contain exactly the three
input payloads. Their types are `((V,W),X)` and `(V,(W,X))`, so equality requires
an explicit associator. Swapping inputs similarly requires swapping payloads.
Neither isomorphism guarantees equal key representatives or callback traces.

**Relation and weighted composition.** Boolean composition expands to an
existential over two intermediate keys in either grouping. Weighted composition
expands to the same finite sum of products, using natural associativity and
distributivity. Proof/provenance witnesses remain additional observations.

**Positive Boolean recursion.** A monotone transformer on finitely many Boolean
facts iterated from bottom forms an ascending chain. Every strict change adds
a fact, hence the chain stabilizes. This is not a runtime bound on a whole query.
For bags, `x -> 1+x` already has no finite natural fixed point on one key; a
finite key set alone supplies no termination theorem.

**Monus identities.** With a∸b equal to a-b when a ≥ b and 0 otherwise, each
identity of [BAG-MONUS](bags.md) reduces to a case split on the order of its
arguments. For example (a∸b)+b is a when a ≥ b and b otherwise, which is the
maximum. The failed set readings each have a counterexample with counts at
most 2. That no finite list is complete is a cited theorem.

**Compatibility.** The product S∘R⁻¹ contains (l,l') exactly when one left
endpoint reaches l in R and l' in S, so it is inside the identity iff the
union is functional from the left; S⁻¹∘R gives the right side. A uniqueness
conflict in a union of many operands involves two pairs, hence two operands,
which gives the pairwise criterion. Distribution of composition holds for all
relations; the composed sides are compatible because their union is a
composition of partial bijections.

**Stability.** The convergence theorem is cited. The instance for N is direct:
1+1+…+1 with p+1 terms is p+1, which never equals p+2. Capping at M is a
homomorphism because min(M,a+b) and min(M,a·b) depend only on min(M,a) and
min(M,b) for naturals; that general argument is not written out and the check
covers values 0..20.

**Observational caveat.** A logical equation does not prove equality of all
possible implementation traces. Representation diagnostics, emitted prefixes,
first error, suppressed read, callback order, retained allocations and borrowed
lifetimes require their own contract. Existing safe semantic trait failures must
not cause memory unsafety, regardless of the mathematical assumption.

## Current executable evidence

The finite models are the Rust test target
[`crates/frost-core/tests/formal_models`](../../../crates/frost-core/tests/formal_models/main.rs):
76 curated cases (`T-FORMAL_MODELS-001`..`076`), covering every chapter
including intervals, overlapping interval trees, Phase `E5` exotic structures,
computed sets, and operation sequences, run by `make check` and recorded in
the verification catalog under `C-ALGEBRA-FORMAL-MODELS`. Finite domains come
from `exhaust` and `itertools`; sampled domains and operation sequences from
`proptest` and `proptest-state-machine`. Each law checker also runs on
deliberately wrong definitions, which must fail. Twelve cases
(`T-FORMAL_MODELS-023`, `-024`, `-028`, `-038`, `-041`, `-044`, `-045`, `-060`,
`-061`, `-062`, `-069`, and `-070`) exercise real Frost core types
(`BimapEngine`, `Retain`, `ExactLen`, and core set/map/sequence wrappers) on
the same inputs; the remaining 64 cases test pure reference models. A passing
case covers only its stated finite domain; it is not a proof, a coverage
measure, or a mutation score for Frost.

Twelve Phase `E4` (`T44`) cases (`T-FORMAL_MODELS-059`..`070`) consolidate
finite-model and wrong-definition coverage across the `E0`–`E3` families (with
`BAGREL-COMP` kept deferred for production engines, math-only):

| Case | Laws verified |
| --- | --- |
| `T-FORMAL_MODELS-059` | `BAG-SUPPORT`, `BAG-WIDTH-OVERFLOW` |
| `T-FORMAL_MODELS-060` | `BIMAP-CLOSED`, `BIMAP-PARTIAL`, `BIMAP-COMPAT` |
| `T-FORMAL_MODELS-061` | `BIMAP-PARTIAL`, `BIMAP-COMPAT` |
| `T-FORMAL_MODELS-062` | `REJECT-OWNERSHIP` |
| `T-FORMAL_MODELS-063` | `ITREE-BAG`, `ITREE-QUERY`, `ITREE-DEPTH` |
| `T-FORMAL_MODELS-064` | `ITREE-BAG`, `ITREE-ID-PHASE` |
| `T-FORMAL_MODELS-065` | `IV-CANON`, `ISET-MINIMAL`, `ISET-BOOLEAN` |
| `T-FORMAL_MODELS-066` | `ALLEN-PARTITION`, `ALLEN-CONVERSE` |
| `T-FORMAL_MODELS-067` | `MAP-LIFT` |
| `T-FORMAL_MODELS-068` | `MM-SUPPORT`, `REL-COMP` |
| `T-FORMAL_MODELS-069` | `SEQ-MONOID`, `FROZEN-DENOTE`, `FROZEN-STABLE` |
| `T-FORMAL_MODELS-070` | `SET-BOOLEAN`, `FROZEN-DENOTE` |

Six Phase `E5` exotic finite-model cases (`T-FORMAL_MODELS-071`..`076`) verify
the six source-backed exotic laws with paired wrong-definition controls:

| Case | Law verified | Reference model selector |
| --- | --- | --- |
| `T-FORMAL_MODELS-071` | `PREFIX-COMMON` | `prefix::prefix_queries_match_byte_prefix_oracle_and_preserve_utf8_boundaries` |
| `T-FORMAL_MODELS-072` | `EF-SELECT` | `elias_fano::rank_select_and_elias_fano_match_ordered_set_within_probe_and_u32_caps` |
| `T-FORMAL_MODELS-073` | `MPHF-EXACT` | `mphf::mphf_bijection_and_key_verification_match_exact_hash_collections` |
| `T-FORMAL_MODELS-074` | `LPM-CANON` | `lpm::bit_prefix_constructors_enforce_length_bounds_and_zero_host_bits` |
| `T-FORMAL_MODELS-075` | `LPM-SPECIFICITY` | `lpm::overlapping_prefix_hierarchies_preserve_specificity_and_relatives` |
| `T-FORMAL_MODELS-076` | `LPM-INTERVAL-PARITY` | `lpm::compiled_disjoint_intervals_match_longest_prefix_oracle_exhaustively` |

### Phase E6 exotic models

These four cases bring the exotic law registration to 10 of 10. Each model
checks a deliberately wrong definition with the same oracle.

| Case | Law | Exact selector |
| --- | --- | --- |
| `T-FORMAL_MODELS-077` | `STATIC-FUNC-DOMAIN` | `test:static_func::keyless_evaluation_obeys_build_domain_and_batch_preflight` |
| `T-FORMAL_MODELS-078` | `FILTER-NO-FN` | `test:filters::inserted_keys_survive_digest_collisions_and_duplicates` |
| `T-FORMAL_MODELS-079` | `FILTER-NON-SET` | `test:filters::false_positives_separate_filter_observations_from_exact_set_algebra` |
| `T-FORMAL_MODELS-080` | `PREFILTER-EXACT` | `test:prefiltered::verified_pairs_preserve_exact_owned_borrowed_and_batch_reads` |


Twelve of those cases check the four laws added with the prior-art survey
(`BAG-MONUS`, `BIMAP-COMPAT`, `CLOSURE-STABLE`, `CTX-KEY`) and the per-key
reading of `KNOW-BOUNDS`. They assert the survey's eight counterexamples at
the recorded inputs, and they reject its eight wrong definitions. These checks
were first a separate script (its historical validation totals are archived in
git history under `docs/research/formal-models/validation.md`). They do not prove the stability theorem that
`CLOSURE-STABLE` cites, and the cache model is not a model of any engine.

Three obligations in the finite-model layer have no executable check:
`FM-PREFIX` (no stream model exists), `DOM-EQ` (the model's relations are
equivalences by construction), and `SEQ-EFFECT`. `FM-REFINE`, `FM-OBS`,
`DOM-CODE` and `MM-SUPPORT` are definitions or contracts with at most one
counterexample. `FROZEN-DENOTE` is checked for the ordered and hash set
families only in `formal_models`.

### Phase E2, E3, and E5 source-backed evidence

Package-level integration tests, isolated Kani harnesses, and property models
supply executable evidence for the 36 source-backed laws added across Phases
`E2`, `E3`, and `E5` (exact case lists live in [catalog.json](catalog.json)):

- **Phase `E2` core, bag, multimap, bimap, and disjoint intervals (21 laws):**
  verified by `frost-stored`, `frost-interval`, and `frost-collections`
  integration catalogs (`T-BAG_OPS-*`, `T-MULTIMAP_OPS-*`,
  `T-BIMAP_CONFORMANCE-*`, `T-ORDERED_RANGE_PARITY-*`,
  `T-STORED_E2_CONTRACTS-*`, `T-PROFILE_GAT_JOIN-*`, `T-DOMAINS-*`,
  `T-DISJOINT-*`, `T-REGION_OPS-*`, `T-INT_BRIDGE-001`).
- **Allen 13-relation algebra (`ALLEN-PARTITION`, `ALLEN-CONVERSE`, `ALLEN-COMPOSE`):**
  verified in `frost-domain` (`T-DOMAINS_AND_INTERVALS-007`, `-019`..`-022`,
  `T-LIB-066`, `T-LIB-072`, tagged `"allen"` under `CR-META-7`) using an
  independent carrier-membership oracle over discrete, dense, and covered
  carriers, 6-slot (`3,375` placements / `409` normalized weak orders) and
  7-slot (`9,261` placements / `409` normalized weak orders) abstract oracles,
  all `169 × 13 = 2,197` per-cell single-bit flip controls, full
  relation-algebra axioms (`2,197` triples), a `Continuum` compile-fail `E0277`
  doctest, and a bounded `u8` Kani harness.
- **Overlapping interval trees (`ITREE-BAG`, `ITREE-QUERY`, `ITREE-DEPTH`,
  `ITREE-ID-PHASE`, `ITREE-ATOMIC`, `ITREE-SNAP`):** verified in
  `frost-interval` (`T-OVERLAP_TREE-001`..`012`) and facade `frost::interval`
  zero-allocation / `profile-downstream` probes across dense/empty query
  cases, tied-event `depth()` sweeps, move-only limit recovery, planning and
  deferred-drop panic sweeps, `EntryId` high-water preservation across empty
  freeze/thaw cycles, proptest linear and identity-map oracles, `stats_alloc`
  zero-allocation checks, logarithmic stab/overlap comparison ceilings at
  `N = 1,000` and `10,000` with linear negative controls, and `SnapshotValue`
  admission/rejection checks.
- **Encoded ranked storage and families (`frost-integer` and facade `frost`):**
  verified by `T-RANKED_STORAGE-001`..`020`, `T-RANKED_MAP-001`..`014`,
  `T-RANKED_BAG-001`..`018`, `T-RANKED_MULTIMAP-001`..`017`, `T-LIB-098`..`102`,
  `T-ENCODED_GAT_JOIN-001`..`002`, `T-ENCODED_BIMAP_CONFORMANCE-001`..`002`,
  fuzz replay target `T-ENCODED_RANKED_FAMILIES-001`
  (`crates/frost-integer/fuzz/fuzz_targets/encoded_ranked_families.rs`), and
  isolated Kani package `crates/frost-integer/verification/kani/`
  (`T-LIB-081`..`097`, wired into `make kani` and `make bounded`). Native Rust
  tests and Kani proofs are graded separately. `IntRankedPolicy::auto()`
  crossover thresholds remain provisional (`[spike-required]`) until dual-host
  native `aarch64` + `x86_64` `T33` calibration measurements land for
  `PROBE-RANKED-01` (`B-RANKED_CALIBRATION-001`) and `PROBE-PACKED-06`
  (`B-PACKED_CALIBRATION-001`).
- **Phase `E5` exotic frozen structures (`PREFIX-COMMON`, `EF-SELECT`,
  `MPHF-EXACT`, `LPM-CANON`, `LPM-SPECIFICITY`, `LPM-INTERVAL-PARITY`):**
  - `frost-trie`: `T-PREFIX-001`..`016`, `T-BIMAP-001`..`004`,
    `T-ZERO_ALLOC-001`, and `B-EXOTIC_PREFIX-001` (`exotic_prefix`, 66 cases)
    checking byte/UTF-8 oracle parity, exhaustive 2-byte and 3-byte UTF-8
    boundaries, zero-allocation hot paths, `!Clone` `Rejected` recovery, and
    `<= 0.55x` `Box<[String]>` space on `hierarchical_urn_8k`.
  - `frost-integer` (`succinct`): `T-ELIAS_FANO-001`..`016`,
    `T-RANK_SELECT-001`..`010`, `T-LIB-113`..`116`, and
    `B-EXOTIC_ELIAS_FANO-001` (`exotic_elias_fano`, 75 cases) checking
    `BTreeSet`/`BTreeMap` parity across all `MachineWord` widths and
    `{0, u64::MAX}`, `<= 9` rank and `<= 20` select probe bounds with linear
    control, `u32::MAX` vs `u32::MAX + 1` cap enforcement, and calibrated
    bits/key bounds.
  - `frost-mphf`: `T-MPHF_CONFORMANCE-001`..`011` and `B-EXOTIC_MPHF-001`
    (`exotic_mphf`, 172 cases) checking `0..n` bijection, `0` false positives
    against `HashSet`/`HashMap`, `<= 4.5` (`n = 1,000`) and `<= 3.8`
    (`n = 100,000`) bits/key index bounds, `!Clone` duplicate/retry-exhaustion
    zero-drop recovery, zero-copy `keys_set()`/`map_values()`, and bimap
    conformance.
  - `frost-interval` (`lpm`): `T-LPM-001`..`008`, `T-LPM_ZERO_ALLOC-001`, and
    `B-EXOTIC_LPM-001` (`exotic_lpm`, 234 cases) checking canonical `BitPrefix`
    validation, exhaustive `BitNet<u8>` 4-bit and IPv4/IPv6 BGP-style oracles,
    interval compilation parity, `ipnet-2`/`cidr-0_3` interop, and
    zero-allocation lookup paths. `LpmPolicy::fast_ipv4()` remains deferred
    `[spike-required]`, and Phase `E6` (`crates/frost-filter`,
    `FrozenStaticFunc`, `Prefiltered`) remains unimplemented.

## Before implementing any public API

Map each obligation to current CRATES test/catalog requirements. Compile borrowed
and non-Clone examples, test returned errors and panics separately, retain
representative/order/callback expectations, check feature isolation and embedded
profiles, and run required ownership/concurrency tools on actual code. A
compile-fail example must fail for the intended semantic restriction, not a
missing proposed import. Current catalog IDs and benchmark workloads are not
changed by this proposal.
