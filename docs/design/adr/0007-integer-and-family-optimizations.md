---
id: FROST-DOC-ADR-0007
kind: adr
status: active
owner_crate: workspace
superseded_by: null
updated: 2026-11-10
---

# ADR-0007: Integer and family optimizations

Decision date: 2026-11-10. Indexed in
[decisions.md](../decisions.md#integer-and-family-optimizations-2026-11-10).

This series changes costs, not contracts. No public item, feature, policy
limit, representation candidate, or Hash event stream changed. The historical
validation record (`crates/frost-collections-integer/docs/integer-optimization-validation.md`,
archived in git history) holds the measurements, their limits, and the gates that ran.

| Area | Decision | Reason and limit |
| --- | --- | --- |
| Planner survey | Stop the Roaring survey at the container boundary where its score reaches the selected candidate's score. | The score only grows, so the selected backend cannot change; a unit test compares the planner with a complete survey. The memory score and the 128-byte Dense preference are unchanged. |
| Partition limit | Bound the partition count from the cached bounds and scan members only when the span exceeds the limit. | The bound is exact for 32-bit words. It replaces a full scan of every Sorted operand before union and symmetric difference. |
| Native statistics | Keep the partition count, container count, and score beside each stored Roaring value. | Storage is immutable, so the cache cannot go stale. Eligibility checks on shared, empty, and equal-result shortcuts were O(containers). The cache takes no part in equality, ordering, or hashing. It enlarges every storage root by 8 bytes for 32-bit words and 16 bytes for 64-bit words, for every representation. The score is stored saturated to 64 bits; a `u128` field raised the root alignment to 16 bytes and cost 32 and 40 bytes. |
| Sorted results | Merge with operation-specific loops, bulk tails, and whole-segment copies when one operand is at most 1/32 of the other. | The 1/32 ratio matches the ordered family's seek ratio. It is a structural allowance, not a measured crossover. |
| Construction | Classify staged codes with early-exit scans: ascending input skips the sort, descending input is reversed, and dense unsorted input is sorted through a temporary bitmap no larger than the staged codes. | The validation pass is unchanged, so error variants and indices equal the baseline on every path; a differential test checks this against a reference. Temporary staging can double for the bitmap path. A first design tracked order per staged code and skipped the validation pass; it measured 7% to 24% slower on ascending input and was replaced. |
| Chunked Array pairs | Unchanged. A direct merge kernel was written, measured, and withdrawn. | In the same-executable comparison it was 17% to 35% slower than the ordered cursors for union, difference, and symmetric difference on three datasets, and no faster elsewhere beyond the control variation. An earlier separate-executable probe had reported a gain for intersection. |
| Roaring builder | Probe for runs once per 32 codes. | A per-code comparison slowed input without runs. Shorter runs may be appended member by member; the built value is the same. |
| Public iterators | Forward `fold` and `count` from `IntSetIter` and `EncodedValues`; add `fold` to the ordered union and difference cursors. | `for` loops and `collect` call `next` and do not gain. A bulk extraction method would be a new public item and is not part of this series. |
| Hash stream | Unchanged. | Hashing a large scattered set costs about 2.5 times a plain `write_u64` loop with SipHash. The one-byte tag before the members leaves every following 8-byte write unaligned in the hasher's buffer, and the hasher state stays behind a reference. A `u64` tag or block writes would be faster but change the event stream, which is a contract decision. |
| Result sharing | Share an equal eligible operand on two paths that returned a new root: the direct merge for a Sorted operand with more partitions than the native limit, and an empty result with an empty operand. | The rustdoc already states the sharing rule; an independent review found 247 deviations in a directed sweep and none after the change. Each shortcut checks result eligibility first. Results stay equal and hash the same. |
| Empty sets | `FrozenIntSet::new` allocates a shared header, as before. An empty result allocates one only when no operand is empty and eligible. | The allocation in `new` is a recorded contract. An allocation-free empty value would add a branch to every storage access. |
| Mutable ordered collection | `from_iter` stages, sorts, and bulk-builds, as the adaptive ordered map already does. | Collection now needs O(n) temporary staging. The duplicate rule is applied by crate code before the tree is built. |
| Emptied adaptive tree | `range` and `range_mut` return an empty range for an empty tree. | A std tree emptied by removal validates bounds; the Sorted form and the documented contract do not. `MutableOrderedMap` and `MutableOrderedSet` keep native behavior, as documented. |
| Not changed | The inline buffer's clone, `from_vec`, and `retain` paths; `MutableOrderedMap::append`; the linear table kept by `thaw`. | The first three are in or beside the crate's only `unsafe` module and need Miri, which was unavailable. The others need a size-ratio gate or a policy decision. The validation record lists the measurements. |
