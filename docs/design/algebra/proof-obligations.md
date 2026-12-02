---
id: FROST-ALG-PROOFS
status: proposed-contract
reviewed_base: 27b14399b0245df2a018fd5eb6f24f47ce7c2dbe
updated: 2026-11-29
implementation: unchanged
---

# Proof and implementation obligations

The specification has 31 named obligations. A proof argument here is
ordinary mathematical reasoning, not a machine-checked theorem. The finite
models enumerate their recorded domains and reproduce counterexamples. Seven
of the 58 Rust cases exercise real Frost types, while 51 test pure reference
models. These checks perform no unsafe-code analysis and establish no
performance advantage. A large assertion count is not a coverage percentage.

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
| `BAGREL-COMP` | [Weighted composition](multimaps.md) | Sum of products counts derivations; cycle convergence is a separate question in [computed sets](execution-and-computed-sets.md) | finite double-sum argument; 2×2 matrices with weights 0..2, cross-checked against Boolean composition |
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
[`crates/frost-collections-core/tests/formal_models`](../../../crates/frost-collections-core/tests/formal_models/main.rs): 58 cases, one
module per chapter, a second for the computed-sets chapter, and one for
operation sequences, run by `make check` and
recorded in the verification catalog under `C-ALGEBRA-FORMAL-MODELS`. Finite
domains come from `exhaust` and `itertools`; sampled domains and operation
sequences from `proptest` and `proptest-state-machine`. Each law checker also
runs on deliberately wrong definitions, which must fail. Seven cases
(`T-FORMAL_MODELS-023`, `-024`, `-028`, `-038`, `-041`, `-044`, and `-045`, in
`frozen.rs`, `maps.rs`, `sets.rs`, and `stateful.rs`) run real Frost types on
the same inputs; the remaining 51 cases test pure reference models. A passing
case covers only its stated finite domain; it is not a proof, a coverage
measure, or a mutation score for Frost.

Twelve of those cases check the four laws added with the prior-art survey
(`BAG-MONUS`, `BIMAP-COMPAT`, `CLOSURE-STABLE`, `CTX-KEY`) and the per-key
reading of `KNOW-BOUNDS`. They assert the survey's eight counterexamples at
the recorded inputs, and they reject its eight wrong definitions. These checks
were first a separate script (its historical validation totals are archived in
git history under `docs/research/formal-models/validation.md`). They do not prove the stability theorem that
`CLOSURE-STABLE` cites, and the cache model is not a model of any engine.

Three obligations have no executable check: `FM-PREFIX` (no stream model
exists), `DOM-EQ` (the model's relations are equivalences by construction),
and `SEQ-EFFECT`. `FM-REFINE`, `FM-OBS`, `DOM-CODE` and `MM-SUPPORT` are
definitions or contracts with at most one counterexample. `FROZEN-DENOTE` is
checked for the ordered and hash set families only.

## Before implementing any public API

Map each obligation to current CRATES test/catalog requirements. Compile borrowed
and non-Clone examples, test returned errors and panics separately, retain
representative/order/callback expectations, check feature isolation and embedded
profiles, and run required ownership/concurrency tools on actual code. A
compile-fail example must fail for the intended semantic restriction, not a
missing proposed import. Current catalog IDs and benchmark workloads are not
changed by this proposal.
