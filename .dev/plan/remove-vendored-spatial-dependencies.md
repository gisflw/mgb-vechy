# Remove vendored spatial dependencies

Status: planned. The dependency and API inventory is complete; this document
does not record implementation of the remaining work. Remove it when the
completion criteria below are satisfied.

## Goal and baseline

Use upstream Terrio, Terrio CRS and FlatGeobuf through published releases or
pinned commits in their upstream repositories. Remove `vendor/`, live local
path dependencies, source-file inclusions from vendored crates, and the local
Terrio CRS patch. A permanently maintained fork or a renamed copy of upstream
source inside MGB does not complete this plan. Small MGB adapters using public
crate interfaces remain appropriate.

The qualified MGB baseline is `ae0bc22`, built on migration base
`eca491c2e088aed42c1b5e4071bb417e4de1fe75`. Preserve the current qualified
executable, independent native comparator and frozen references. Existing
evidence is in [the migration report](../../tests/regression/jacui/rust_spatial_migration.md).
The [shared data contracts](../../docs/shared_data_contracts.md), stage guides
and [execution controls](../../docs/execution.md) remain binding.

This work preserves the current supported input scope and public stage APIs.
Restoring FileGDB or adding other formats is outside this plan. Keep Rust
implementations and the bounded processing, temporary-storage, worker and
memory contracts. Do not change expected products or numerical tolerances to
make the migration pass.

## Existing upstream contributions

Four Terrio PRs were submitted against upstream `1ad9679e` on 2026-11-28:

| PR | Scope | Remaining limitation for MGB |
| --- | --- | --- |
| [#1417](https://github.com/opengeos/terrio/pull/1417) | Native startup worker budget | Does not supply owned execution contexts or scoped serial execution. |
| [#1418](https://github.com/opengeos/terrio/pull/1418) | Preserve coordinate bits through null geographic operations | Does not expose MGB's whole-transform identity query. |
| [#1419](https://github.com/opengeos/terrio/pull/1419) | Packed TIFF mask-chunk cache | Its cache representation and cold-read behavior differ from the local patch. |
| [#1420](https://github.com/opengeos/terrio/pull/1420) | Active-edge polygon rasterization | Does not expose the local borrowed-geometry burn interface. |

Their combined tree passed 5,013 workspace tests, formatting and Clippy, and
all 24 merge orders produced the same tree. These are Terrio integration
results, not qualification of MGB against that tree. Submission or merge also
does not imply that a published crate release contains the changes.

## Required capabilities and implementation routes

Prepare focused upstream PRs exposing general-purpose interfaces. Follow each
repository's guidance, attribution rules and validation requirements; do not
publish MGB-specific modules verbatim. Adapt MGB to accepted interfaces rather
than requiring the existing local names.

| Workstream | Recommended route and acceptance |
| --- | --- |
| Execution control | Add scoped/owned execution or equivalent operation options. Preserve serial scopes, decoder/background inheritance, shared encoder budgets, nesting and restoration, and Terrio's fork safety. Test caller-inclusive limits, concurrent readers/writers and absence of oversubscription or deadlock. The one-shot startup setter alone cannot replace MGB's current contexts. |
| GeoPackage access | Expose bounded scanning and stable row lookup with schema inspection. Preserve signed physical rowids separately from scan ordinals, tables without an INTEGER PRIMARY KEY alias, field types/subtypes, Z/M dimensions, and clear reader-lifetime/snapshot semantics. Sequential rescanning or materialization is acceptable only if resource and performance contracts pass. |
| Raw raster values and validity | Expose raw typed windows with exact nodata metadata or exact validity masks. Cover Int64/UInt64 sentinels beyond 2^53, Float32 comparisons, explicit-mask precedence, alpha and overviews. Preserve raw values and the existing scale/offset convention. The public floating read that turns invalid values into NaN is not automatically interchangeable. Small conversion helpers can live in MGB once public inputs are sufficient. |
| FlatGeobuf spool location | Add a backward-compatible writer constructor accepting a spool file or directory. Existing constructors keep their behavior. Test indexed/unindexed output, staging-filesystem placement, cleanup and errors, including an unusable ambient temporary directory. Do not substitute process-wide environment mutation for per-writer placement. |

If an upstream interface is declined, evaluate another published pure Rust
component or a small adapter over public interfaces. Record that decision and
its resource costs; do not silently replace bounded access with whole-dataset
loading or weaken a documented contract.

## Adapt first; retain optimizations only when needed

The following local changes are not all mandatory upstream ports:

- Try public rasterization with bounded owned input adapters. Request a generic
  borrowed-geometry burn API if geometry copies exceed resource or timing limits.
  Preserve dtype, label order, replace/add behavior, all-touched membership and
  boundary ties.
- Try ordinary typed-window conversion before requesting direct `f64` chunk
  placement. Account for extra allocations and retain validity decisions before
  lossy integer conversion.
- Evaluate upstream's packed mask cache against the local expanded cache. Check
  masks, cache limits, cold whole-mask behavior, reads/fetches and file opens.
- Try upstream Zrip without the bounded Zefiro fast path. Compare framing,
  bounds, corrupt-input behavior, runtime and RSS. Apply the same measurement
  rule to the grouped mask writer and other codec optimizations.
- Evaluate always transforming coordinates instead of calling the private
  identity query. Check coordinate bits, geometry copies, row-area reuse and
  scientific ties. Propose a correct public whole-transform identity predicate
  if the optimization is required; do not infer identity from CRS names or a
  few sampled points.

Only retain or propose optimization work needed to satisfy behavior, resources
or performance. Scientific and resource tests can reject an alternative even
when its average runtime improves.

## Implementation sequence and checkpoints

1. Preserve baseline executables and verify captured-input checksums. Inventory
   all live vendor references, including tests and Cargo patches.
2. Develop the execution, GeoPackage, raster-validity and FlatGeobuf capabilities
   in separate worktrees where independent. Agree compatible dependency/API
   choices as their implementations become concrete.
3. Adapt MGB one capability at a time. Keep each functioning checkpoint
   buildable, run affected checks, and commit it. Keep unrelated contributors'
   work and captured products untouched.
4. Select upstream revisions or releases containing every required capability.
   Resolve Terrio and Terrio CRS from compatible sources; inspect the resolved
   graph rather than assuming the root version declaration wins over a patch.
   Keep Terrio defaults disabled with the required `geotiff`/`sqlite` features
   and FlatGeobuf's optional HTTP features disabled unless separately justified.
5. Replace `tests/zstandard.rs`'s inclusion of private vendored source with
   public-interface codec/TIFF regressions. Remove codec dev-dependencies only
   after checking their remaining users.
6. Remove path dependencies, the local `[patch.crates-io]` entry and unused
   vendor sources. Update the lockfile, backend documentation, attribution and
   current provenance. Historical validation records retain their original
   paths and measurements; they are not live vendor dependencies.
7. Qualify the complete candidate, including a fresh checkout/build without
   `vendor/`, then commit the final removal and evidence. Remove this active
   plan after implementation is complete.

## Validation and completion

- Run `cargo fmt --all -- --check`,
  `cargo clippy --all-targets --locked -- -D warnings`, and
  `cargo test --all-targets --locked`.
- Exercise synthetic topology/rasterization ties, typed nodata and masks,
  dimensional/schema/rowid cases, worker limits, memory admission, temporary
  placement, error cleanup, cache restoration and publication failure behavior.
- Run all five stages for BHAE, TDXHydro and HydroSHEDS, and the six complete
  pipelines covering one and four workers. Missing fixtures must fail explicit
  runs. Candidate outputs go to fresh `runs/` locations, never captured inputs,
  expected products or scratch.
- Use the preserved independent native comparator. Compare scientific values,
  ownership, masks, schemas, units, ordering, CRS and relevant metadata with
  frozen expectations and existing tolerances; do not require identical TIFF
  compression bytes where the contract compares decoded products.
- Run paired release benchmarks on the same host with the same inputs and
  resource settings, using the existing warmup, alternating execution and
  ambient-load rules. Every one of the 15 stage/network cases must remain at
  most 1.10 times the original native baseline for median elapsed time and peak
  RSS. Also compare with the currently qualified Rust implementation to explain
  any change. The 10% allowance does not compound across checkpoints, and
  historical timings from a different environment cannot establish a pass.
- Inspect the resolved enabled features and dependencies for native GIS,
  projection, database and codec bindings. Repeat the fresh native-tools-disabled
  build audit and inspect release linkage. Do not rely on defaults alone or on
  cached artifacts from the former dependency graph.
- Confirm no live dependency, source inclusion or build step needs `vendor/` or
  a custom maintained fork. A fresh checkout must reproduce the locked build
  and ordinary checks from upstream dependencies.

## Scope of the existing MGB migration branch

The comparison here is `eca491c..ae0bc22`, relative to
`refactor/rust-architecture`; it is not the full historical diff against `main`.
The branch changes more than Cargo dependency declarations:

- Adds a private Rust spatial implementation and replaces native geometry,
  CRS, raster/vector I/O, rasterization and compression code.
- Removes ESRI FileGDB support, restricts raster input to GeoTIFF/COG, and
  requires standalone GeoPackages without a nonempty WAL.
- Reads unindexed FlatGeobuf through stored feature offsets instead of making
  temporary indexed copies.
- Changes preparation encoder admission and bounded encoding batches, and
  sampling tile/cache/decoding scheduling. Insufficient encoder budgets now
  fail before processing. Sampling's cache target changes from one quarter to
  one eighth of the memory budget.
- Adds regression fixtures, codec/I/O tests, legacy fixture-root relocation,
  paired benchmarks, documentation and qualification evidence.

Public stage names, CLI flags and declared scientific formulas/output schemas
are intended to remain stable. Recorded comparisons preserve the captured
scientific results, expected products and tolerances; this does not establish
identical behavior for every input or byte-identical output files. No CI or
release configuration changes are present in this migration-base comparison.
