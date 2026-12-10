## Purpose

Define the Wave W1 supply-chain, registry, and isolated comparison foundations (`frost-wou.13`) required by [ADR-0033](../../../../../docs/design/adr/0033-high-performance-external-crate-backends.md) and [ADR-0034](../../../../../docs/design/adr/0034-additive-features-and-adaptive-policy-builders.md) before Wave W3 admits any external high-performance crate backend.

## ADDED Requirements

### Requirement: Supply-chain license and advisory gate (`deny.toml` and `make deny`)
The repository SHALL provide a root `deny.toml` and `make deny` gate permitting `MIT`, `Apache-2.0`, `Unlicense`, explicitly approved `Zlib` (for `foldhash`), and quarantined `MPL-2.0+` exclusively for existing `frost-adapters/imbl-7`, rejecting copyleft/unlicensed crates and open RustSec advisories across root and isolated lockfiles while preserving `imbl-sized-chunks >= 0.2.0` (`RUSTSEC-2026-0292`).

#### Scenario: Supply-chain gate passes on the workspace and rejects forbidden licenses
- GIVEN root `deny.toml`, `Cargo.lock`, and `make deny`
- WHEN `make deny` validates licenses, advisories, and bans
- THEN the clean workspace passes with zero open RustSec advisories and zero unapproved copyleft or unlicensed crates

### Requirement: Structured external backend registry and isolated spike workspace
The repository SHALL maintain `verification/backend-features.json` and a standalone isolated `[workspace]` under `verification/backend-comparisons/` (`frost-backend-comparisons`, registered in `Makefile` `forbidden_isolated`) so external backend candidates undergo paired two-host A/B benchmarks (`>= 12` alternating rounds with exact oracle checks) before any dependency enters root `Cargo.toml` or `Cargo.lock`.

#### Scenario: Isolated backend comparison workspace never leaks into the root dependency graph
- GIVEN `verification/backend-comparisons/Cargo.toml`, `verification/backend-features.json`, and `Makefile` `forbidden_isolated`
- WHEN `make feature-isolation` and `make isolated-harnesses` execute
- THEN `frost-backend-comparisons` and comparison-only crates remain absent from root `Cargo.toml`, root `Cargo.lock`, and all workspace `--all-features` dependency trees
