# Remove vendored spatial dependencies

Status: planned; re-evaluated on 2026-11-30 after all four initial Terrio PRs
merged. The current upstream source/API audit is complete. MGB has not been
switched to that upstream source or requalified against it. Remove this document
when the completion criteria below are satisfied.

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

Four Terrio PRs were submitted against upstream `1ad9679e` on 2026-11-28 and
confirmed merged on 2026-11-30:

| PR | Scope | Remaining limitation for MGB |
| --- | --- | --- |
| [#1417](https://github.com/opengeos/terrio/pull/1417) | Native startup worker budget | Does not supply owned execution contexts or scoped serial execution. |
| [#1418](https://github.com/opengeos/terrio/pull/1418) | Preserve coordinate bits through null geographic operations | Does not expose MGB's whole-transform identity query. |
| [#1419](https://github.com/opengeos/terrio/pull/1419) | Packed TIFF mask-chunk cache | Its cache representation and cold-read behavior differ from the local patch. |
| [#1420](https://github.com/opengeos/terrio/pull/1420) | Active-edge polygon rasterization | Does not expose the local borrowed-geometry burn interface. |

Before upstream review, their local combined tree passed 5,013 workspace tests,
formatting and Clippy, and all 24 merge orders produced the same tree. PRs
#1417, #1419 and #1420 subsequently received review changes (the latency
example, shared-cache test guards and Python comparison documentation). These
earlier results do not qualify MGB against the final merged code or later
upstream changes.

The new audit pins upstream
[`4592b83e6a464908e55ea1ae6f6dbd9d359d62c4`](https://github.com/opengeos/terrio/commit/4592b83e6a464908e55ea1ae6f6dbd9d359d62c4).
All four merge commits are ancestors of that revision:

| PR | Merge commit |
| --- | --- |
| #1417 | `2b8c349477df1a4d641ceb07cb4c30a870c09f5e` |
| #1418 | `9ac97c99b33ef039c49c0d75b33328c077a6c969` |
| #1419 | `1f136d70821138c090320c792c2cf1e6b0cf1f68` |
| #1420 | `e8347844b3c0304301660a5e5c712135ee2d6415` |

The crates.io API still reports Terrio 0.10.0 and Terrio CRS 0.3.0, both
published on 2026-11-25, before these merges. FlatGeobuf's newest published
version remains 6.0.1. A new release or a compatible pin to the official
upstream repository is required to consume the new Terrio code; merely
keeping the existing version declarations does not select it.

## Recommended next upstream batch

The current code supports a narrower batch than the original capability list:
three Terrio contributions, plus the separate FlatGeobuf change. These are
source-based recommendations, not newly implemented or benchmark-qualified
changes. No additional PRs were opened during this evaluation.

### 1. Preserve exact integer nodata in public mask reads

Upstream already has `LazyRaster::read_geotiff_samples`, which returns raw
typed `RasterData` without applying masks. A new raw-window API is therefore
unnecessary for an initial MGB adaptation. `read_band_mask` also already
implements dataset-mask, nodata, alpha and all-valid precedence.

The remaining correctness gap is narrower: `read_band_mask` passes the nodata
value as `f64` to `resampled_read::nodata_mask`, although native TIFF tags can
hold exact Int64/UInt64 sentinels. The private `band_integer_nodata` already
preserves that information and the floating-read path uses it. For example,
integer nodata `9007199254740993` becomes `9007199254740992` through `f64`;
the integer sample comparison then tests the rounded sentinel. This is a
source-level arithmetic diagnosis, not an executed upstream TIFF regression.

Send a focused correctness PR that reuses exact native nodata in the public
mask path, covering ordinary and affected resampled/overview mask paths.
First reproduce the failure against GDAL with neighboring signed/unsigned
values beyond 2^53. Preserve Float32 rounding, NaN, fractional/out-of-range
metadata and explicit-mask precedence. Keep metadata overrides' existing
semantics. MGB can then use raw typed reads plus the corrected public masks,
and keep small conversion adapters locally without exposing private helpers.

### 2. Expose bounded GeoPackage feature lookup

Upstream already exposes streaming layer headers and field types through
`FeatureReader::layer` and `ogr_type`. Its missing public capability is seeking
or looking up a feature after the initial scan, plus skipping geometry during
attribute-only scans. MGB currently retains scan ordinals and physical row
locators for that purpose.

Add a public format-specific reader or equivalent stable locator API over the
existing private SQLite page reader. Preserve signed/sparse rowids separately
from MGB's synthetic ordinal IDs, including tables without a rowid alias.
Expose the declared Z/M information needed for empty as well as populated
layers. Test selective geometry decoding, multiple layers, overflow pages,
bounded memory and reader/snapshot consistency. Existing issue
[#623](https://github.com/opengeos/terrio/issues/623) concerns generic stored
tables rather than this vector lookup interface; coordinate scope without
claiming that this PR would close that whole issue.

### 3. Add scoped native worker control

Issue [#1382](https://github.com/opengeos/terrio/issues/1382) remains open after
#1417. Maintainer review explicitly leaves scoped/per-call control and the
strict default-path no-regression requirement outstanding. The MGB 10% gate
does not replace that upstream acceptance requirement.

Propose serial and limited scopes integrated with Terrio's existing fork-safe
pool, with a documented way for independent COG writers to share a budget if
that is required to preserve MGB admission. The merged startup setter neither
changes between stages nor counts all concurrent application callers. MGB's
`NUM_THREADS` creation string does not configure the direct writer: the local
execution context currently enforces that choice.

Do not port MGB's owned Rayon pool implementation verbatim: it does not
implement Terrio's complete fork and outside-call contention protocol. Define
counting and nesting semantics, propagate the scope to decoder, copier, codec
and background work, restore it after errors/panics, and test shared budgets,
concurrent calls, fork, occupied pools, output equality and default-path cost.
A smaller scoped-call PR followed by shared-budget support may be preferable
to one large execution-context API.

### Separate FlatGeobuf contribution

FlatGeobuf's current upstream Rust writer still creates its private staging
storage internally and has no per-writer spool directory/file argument. The
published 6.0.1 interface has the same limitation. Add an injectable spool or
backward-compatible constructor to preserve MGB's temporary-storage location
contract. This belongs in FlatGeobuf, not another Terrio PR. Scoped searches
found no matching open Rust spool issue; Go issue #321 is not the same API.

### Conditional upstream contributions; evaluations are required

- Borrowed typed rasterization: try bounded owned `Layer` adapters first.
  Include geometry copies and `rasterize_on`'s cloned background in accounting.
  Send a generic borrowed burn API if resource or timing gates fail.
- Public whole-transform identity: always transform conservatively first.
  Upstream's private predicate recognizes fewer cases than the local patch;
  making it public alone would not preserve null-route row-area reuse. Add an
  accessor only if measurements require it, with complete 2D operation semantics.
- Direct raw `f64` placement, Zefiro decoding, grouped mask packing and other
  codec/cache internals: compare upstream behavior and costs before proposing
  ports. The merged mask cache and edge algorithm replace comparable local
  optimizations without having identical implementations.

The recommended order is the localized nodata fix, the GeoPackage reader and
the scoped-execution design, with independent work proceeding in parallel.
Handle FlatGeobuf separately. Follow with an MGB adaptation against pinned
upstream sources and the complete scientific/resource/performance matrix.

## Complete vendor-removal task checklist

This is the complete remaining deliverable, beyond the next upstream PR batch.
Each task needs implementation or a recorded, validated replacement. A merged
upstream PR or a successful intermediate build does not close the MGB migration.
The tasks below remain unchecked because no MGB replacement has been qualified.

Every conditional optimization task must end with either an existing public-API
replacement that passes the gates, or a necessary upstream change integrated
and retested. The evaluation is required; an additional optimization PR is not
automatically required. Keep the decision, selected source and evidence with
that task. Moving private upstream implementation into MGB is not a substitute
for resolving its dependency.

### A. Preserve and inventory the baseline

- [ ] **A1 — Preserve independent executables.** Verify the qualified vendored
  Rust executable and native GDAL/GEOS comparator are available, immutable and
  checksummed, with toolchain, source, feature and resource-setting provenance.
  Recover or rebuild missing executables before promising benchmark coverage.
- [ ] **A2 — Verify the scientific inputs.** Verify captured manifests and all
  required local fixtures; preserve expected products, numerical tolerances and
  earlier qualification reports unchanged.
- [ ] **A3 — Refresh the complete vendor inventory.** Inspect tracked and hidden
  configuration, manifests, lockfiles, source inclusions, tests, examples,
  scripts, documentation and generated build inputs. Map every patch in
  `vendor/README.md` to the disposition table below and capture any new delta.
- [ ] **A4 — Prepare isolated candidates.** Record exact upstream revisions and
  guidance. Use independent worktrees for independent upstream work and a
  separate MGB integration worktree. Temporary development pins may support
  prototypes; final qualification must use accepted official upstream sources.

### B. Complete the upstream capabilities

Use the detailed scopes in the recommended batch above. Design general-purpose
interfaces and retain each upstream repository's fork-safety, attribution,
API-surface, MSRV, WASM, formatting, lint and validation requirements.

- [ ] **B1 — Exact nodata masks in Terrio.** Reproduce the 64-bit sentinel bug
  against GDAL, fix the ordinary and affected resampled/overview mask paths,
  and cover adjacent signed/unsigned values beyond 2^53, Float32 rounding, NaN,
  fractional/out-of-range metadata, metadata overrides and explicit masks.
- [ ] **B2 — Bounded GeoPackage lookup in Terrio.** Supply stable lookup and
  selective geometry decoding, with declared schema/dimensions and documented
  locator/snapshot lifetime. Cover negative/sparse rowids, no rowid alias,
  original scan order, multiple layers, empty layers and overflow pages.
- [ ] **B3 — Scoped execution in Terrio.** Resolve serial/limited scope and
  shared-budget semantics within the existing fork-safe machinery. Cover
  nested scopes, restoration on errors/panics, concurrent callers and writers,
  decoder/copier/codec/background inheritance, fork and occupied pools.
  Measure default-path cost under upstream #1382's own acceptance criteria;
  MGB's 10% allowance does not waive that requirement.
- [ ] **B4 — FlatGeobuf spool placement.** Supply a backward-compatible per-writer
  directory or injectable spool. Verify indexed/unindexed output, staging
  filesystem placement, unusable ambient temporary storage, cleanup and errors.
- [ ] **B5 — Resolve all upstream findings and source availability.** Complete
  required upstream checks/reviews and record the accepted source containing
  each capability. If an API is declined, qualify a public dependency or small
  adapter alternative without weakening contracts or loading datasets whole.
  Record release availability separately from merge status.

### C. Adapt MGB to public interfaces

Keep stage formulas, public entry points, CLI flags, output schemas and supported
input contracts. Keep scientific decisions in their existing stage modules.

- [ ] **C1 — Replace execution-context calls.** Replace every `with_serial`,
  `ExecutionContext`, optional raster decode context and `decode()` use in
  `src/spatial/{crs,raster,vector,dataset}.rs`, preparation and raster I/O.
  Adapt `set_decode_threads`, writer/`finish_cog_in` signatures and both single
  and concurrent COG encoding. Preserve a shared encoder budget across batches,
  the worker-plus-caller ceiling, serial nesting and error/panic restoration.
  Avoid process-global environment mutation and MGB initialization of Rayon's
  global pool. A retained `NUM_THREADS` string is not proof of enforcement.
- [ ] **C2 — Replace GeoPackage reader/locator types.** Map public headers and
  field types into MGB schema, including nullability, width/precision, subtype,
  CRS and declared Z/M information. Preserve feature counts, filters, ordering,
  attribute-only scanning and selected geometry rereads. Keep MGB ordinal IDs
  distinct from physical signed rowids; test empty and multiple layers.
- [ ] **C3 — Replace raw-read and nodata helpers.** Remove calls to private or
  locally exported `stored_nodata_mask`, `converted_nodata_mask`,
  `band_integer_nodata` and `read_geotiff_samples_f64`. Use public typed samples
  and corrected mask reads, with small local conversion adapters as needed.
  Decide validity before lossy integer conversion. Preserve raw valid NaNs for
  generic reads while stage validity rejects them, dataset-mask/nodata/alpha
  precedence, overview selection, dtype casts and scale/offset conventions.
- [ ] **C4 — Adapt raster staging and writing.** Preserve bounded disk-backed
  rasters, single/multiband row writes, internal masks, COG tiling/compression,
  units and metadata. Check allocation failures, close/flush order, admission,
  cleanup and publication rollback with the new writer/execution interfaces.
- [ ] **C5 — Replace both rasterization paths.** Rewire ordinary rasterization
  and `burn_geometries`/`burn_borrowed` use. Account for owned geometry and any
  cloned background. Preserve geometry/label order, dtype, replace/add,
  all-touched membership, clipping, fill arithmetic and scientific boundary ties.
- [ ] **C6 — Replace the private CRS identity query.** Update transform wrappers,
  geometry transformations and geographic row-area reuse. First evaluate the
  conservative always-transform route. Preserve coordinate bits, base
  geographic WKT, angular units, ellipsoid use and 2D/3D operation behavior.
  Use an identity shortcut only when the public predicate and evidence justify it.
- [ ] **C7 — Adapt FlatGeobuf writing and reading.** Replace the local constructor
  with the accepted public spool interface; preserve source ordinates, declared
  dimensions, schema, index choice, feature order and random-offset reads.
  Verify temporary storage stays beside staged outputs without global changes.
- [ ] **C8 — Reconcile cache and resource accounting.** Retain or adapt the
  existing public `block_cache` guard, lock, resizing, poison recovery and
  restoration on success/error/panic. Recalculate temporary raw/conversion
  buffers, packed/expanded cache bytes, codec scratch, geometry copies and
  concurrent encoder reservations before admission. Verify bounded large-strip
  reads, eviction, disabled caches and rejection before processing/publication.

### D. Decide and qualify every optional optimization

Use equivalent workloads, values and resource limits. Only open an additional
upstream PR when the existing-interface replacement fails the scientific,
resource or performance gates; then integrate and rerun the affected gates.

- [ ] **D1 — Borrowed geometry and visited-cell storage.** Measure bounded owned
  adapters against the local borrowed burns and reusable visited bitmaps/sparse
  fallback. Resolve excess copies/allocations through an upstream borrowed API
  or another qualified public-interface implementation.
- [ ] **D2 — Mask cache and expansion.** Compare upstream's packed cache and
  expansion with the local expanded cache/lookup tables. Verify exact masks,
  handle isolation/retirement, partial windows, large strips, cold whole-mask
  behavior, byte/fetch/open counts and memory limits.
- [ ] **D3 — Bounded Zstandard decoding.** Compare upstream Zrip with local Zefiro
  plus its Zrip fallback. Cover frames, streaming prefixes, oversized bounds,
  truncation/corruption, fallback, runtime and peak RSS. Drop the local decoder
  patch only with evidence that the selected replacement meets the gates.
- [ ] **D4 — Direct raw `f64` conversion.** Compare public typed-window conversion
  with direct chunk placement, including the extra raw buffer/copy. Resolve
  excess memory or runtime before removing that local optimization.
- [ ] **D5 — Grouped mask packing and writer work.** Verify output masks exactly
  and measure packing, row-buffer reuse, compression and finalization costs.
  Qualify the ordinary upstream writer or integrate a necessary optimization.
- [ ] **D6 — Whole-transform identity and area reuse.** Measure the conservative
  CRS path's geometry copies, coordinate visits and row-area calculations. If
  needed, expose a correct general 2D identity predicate covering all candidate
  routes, units, axes, meridians and policy behavior; sampling points or matching
  CRS names cannot establish identity.

### E. Resolve dependency sources, tests and repository coupling

- [ ] **E1 — Select compatible official sources atomically.** Replace both
  vendored Cargo paths and the local `terrio-crs` patch with accepted releases
  or official Git pins. Terrio and MGB's direct `terrio-crs` must share the same
  Cargo package/source identity, not merely version numbers: the conversion in
  `src/spatial/crs.rs` crosses that boundary. For Git dependencies, use the same
  upstream URL/revision or another verified unification. Compile that conversion
  and inspect `cargo metadata` and `cargo tree -d` for duplication.
- [ ] **E2 — Resolve feature and generated-type compatibility.** Keep Terrio
  defaults disabled with required `geotiff`/`sqlite` features, and FlatGeobuf's
  optional HTTP features disabled unless separately justified. Check the direct
  `flatbuffers` and `geozero` versions/traits used by the vector adapter against
  selected upstream versions. Resolve FlatGeobuf's local HTTP-only
  `NodeItem::from_bytes`/import gating patch: demonstrate the official minimal
  feature build works, or integrate the required upstream correction.
- [ ] **E3 — Replace private-source tests.** Remove the vendored module inclusion
  in `tests/zstandard.rs`. Preserve useful framing/bounds/corruption and
  differential coverage through public TIFF/codec interfaces. Update synthetic
  spatial tests and Jacui tooling to the new public adapter contracts.
- [ ] **E4 — Remove unused dependencies and temporary scaffolding.** Audit `zrip`,
  `zefiro` and all other direct/dev dependencies after test migration. Remove
  unused ones, temporary pins/patches, compatibility shims, broad allowances and
  trial-only source inclusions. Update and review `Cargo.lock` before locked
  qualification; retain the pure Rust feature selection.
- [ ] **E5 — Record every patch disposition.** Complete the table below with its
  selected public replacement, source revision and validation evidence. No local
  patch may disappear through an unrecorded assumption of equivalence.
- [ ] **E6 — Remove the complete vendor tree.** Delete `vendor/terrio`,
  `vendor/terrio-crs`, `vendor/flatgeobuf`, `vendor/upstream.json`, the vendor
  README and snapshot-local formatter configuration/notices with the snapshots.
  Preserve applicable attribution for any independently retained derived work.
  Recheck hidden configuration, build steps and relative source inclusions for
  live vendor paths or custom-fork dependencies.
- [ ] **E7 — Update durable documentation and provenance.** Update
  `docs/spatial_backend.md`, its version/patch descriptions and vendor link,
  relevant build/reproduction instructions and dependency notices to describe
  selected upstream sources. Preserve historical qualification reports,
  checksums and their historical vendor paths; do not rewrite old evidence.

### Patch-to-disposition coverage

For every row, record the final revision, adapter/decision and evidence before
completing E5. Shared replacements can satisfy several rows; checked upstream
merge status alone is insufficient evidence of MGB equivalence.

| Local patch | Task covering replacement and proof |
| --- | --- |
| Owned execution, scoped serial mode and worker inheritance | B3, C1, C8, F2/F3 |
| GeoPackage page scans, row locators and random/schema access | B2, C2, F2/F3 |
| Borrowed typed burns, visited bitmaps/sparse fallback and active edges | Merged #1420 plus C5, D1, F2/F3 |
| Expanded mask cache, lookup expansion and bounded large-strip reads | Merged #1419 plus C3/C8, D2, F2/F3 |
| Zefiro bounded decoding and Zrip encoding/streaming/fallback | D3, E3/E4, F2/F4 |
| Direct raw double windows and inherited decoder execution | C1/C3/C8, D4, F2/F4 |
| Stored-type nodata helpers and exact integer TIFF metadata | B1, C3, F2/F3 |
| Grouped mask packing and row-buffered writing | C4/C8, D5, F2/F4 |
| Null CRS coordinate-bit preservation | Merged #1418 plus C6, F2/F3 |
| Whole 2D identity optimization and unchanged 3D reporting | C6, D6, F2/F3/F4 |
| FlatGeobuf output-filesystem spool selection | B4, C7, F2/F3 |
| FlatGeobuf HTTP-only helper/import gating | E2, F1/F5/F6 |

### F. Qualify the complete replacement

- [ ] **F1 — Ordinary checks.** Run `cargo fmt --all -- --check`,
  `cargo clippy --all-targets --locked -- -D warnings`, and
  `cargo test --all-targets --locked` on the complete candidate. Complete each
  upstream change's own required checks, applicable bindings/WASM and MSRV
  validation before treating it as an accepted replacement.
- [ ] **F2 — Scientific and operational edge cases.** Pass the synthetic topology,
  rasterization tie, mask/nodata, dtype, dimensions/schema/rowid, CRS and decoder
  cases specified above. Exercise one/many workers, concurrent encoders, nested
  scopes, cache restoration, insufficient memory, temporary-file placement,
  errors/panics, failed overwrite and publication rollback.
- [ ] **F3 — Captured scientific comparisons.** Run all five stages for BHAE,
  TDXHydro and HydroSHEDS and all six complete pipelines with one/four workers.
  Use the preserved independent native comparator and unchanged expected
  products/tolerances. Compare values, ownership, masks, schemas, units, order,
  CRS and relevant metadata, rather than incidental TIFF compression bytes.
  Missing fixtures must fail explicit runs. Candidate outputs use fresh `runs/`
  paths, never captured inputs, expected products or scratch.
- [ ] **F4 — Paired stage performance and resources.** Benchmark release builds
  on the same host with identical inputs and worker/memory/I/O limits, using
  the established warmup, alternating pairs and ambient-load rules. All 15
  stage/network cases must stay within 1.10 times the original native median
  elapsed time and peak RSS. Also compare with the qualified vendored Rust
  baseline to explain changes. The allowance does not compound; historical
  cross-host timings cannot prove a pass. Retain failures/repeats and verify
  products before accepting measurements; finish D1-D6 dispositions.
- [ ] **F5 — Native-free dependency/build audit.** Inspect the enabled dependency
  and feature graph for GDAL/GEOS and native projection/database/codec bindings.
  Repeat the native-tools-disabled build from a fresh target without reuse of
  the former dependency graph, and inspect release linkage. Record toolchain,
  resolved sources/features, dependency graph and resulting binary provenance.
- [ ] **F6 — Fresh-checkout reproducibility.** From a clean checkout of the final
  candidate with no vendor files, local overrides or hidden custom-fork sources,
  reproduce the locked build and ordinary checks in a new target directory.
  Verify the resolved graph, dependency source identity and absence of live
  vendor source imports. Historical reports may retain historical paths.
- [ ] **F7 — Publish final qualification evidence in the repository.** Record
  exact source/binary/fixture hashes, commands, settings, full-precision timing
  and RSS samples, comparison results, every patch disposition and any material
  limitations. Distinguish upstream checks, intermediate checkpoints and the
  final MGB qualification. Do not overwrite frozen scientific references.

### G. Complete and retire the migration work

- [ ] **G1 — Final review.** Confirm every required task and conditional decision
  is resolved, upstream sources contain the selected capabilities, no private
  vendored implementation has been moved elsewhere, and no unfinished shim or
  maintained fork is required. Review the complete dependency and source diff.
- [ ] **G2 — Commit each functioning checkpoint and final removal.** Keep work
  buildable and appropriately checked, preserve other contributors' changes,
  and retain the final evidence. Remove this plan and its dependency-maintenance
  entry in `.dev/plan/README.md` once all completion criteria are met, retaining
  durable behavior and provenance documentation outside `.dev/`.

## Execution order and completion rule

Complete A first. B1/B2/B3/B4 and independent C adapters can proceed in parallel
in separate worktrees; adapter checkpoints must remain buildable with explicit
candidate sources. Resolve D decisions during those trials. Finish E against
accepted official upstream sources, then run F on the exact vendor-free tree.
Any later change to production code, selected features or dependencies requires
the affected qualification to be updated. G closes the work only after the
final checks and evidence match the final source.

Completion means the entire MGB workflow builds and passes its scientific,
resource and performance gates from upstream dependencies in a fresh checkout
without `vendor/`. Landing the four existing PRs, the next three Terrio PRs, or
merely deleting the directory is not completion by itself.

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
