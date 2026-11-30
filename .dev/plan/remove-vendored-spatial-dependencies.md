# Remove vendored spatial dependencies from MGB

Status: decided approach; implementation pending. This file covers changes in
MGB. Contributions to dependency repositories are listed separately in
[upstream spatial contributions](../pr/upstream-spatial-contributions.md).

The result is a fresh, locked MGB build using official upstream dependencies,
with no `vendor/`, local dependency patches, private-source inclusions or
maintained custom fork. Terrio owns both FlatGeobuf and GeoPackage I/O;
FlatGeobuf remains a transitive dependency, not an MGB production interface.
Keep current public APIs, CLI flags, input support, scientific contracts,
output schemas and temporary-storage/resource guarantees.

## Decisions

| Area | Decision for MGB |
| --- | --- |
| Execution | Use `with_serial_execution` and shared `ThreadBudget::run`. Budgets count callers as well as helpers; map MGB's total admission rather than copying the old codec-worker count. Keep stage scheduling in MGB. |
| Vector reads | Use `vector::cursor::FeatureCursor`, attribute-only `read_batch` and locator `reread` with `GeometryRead::Decode`. Keep MGB's ordinal map; Terrio owns offsets, signed rowids, schema and stored dimensions. |
| Raster values and masks | Use public raw typed windows and corrected band-mask reads. Convert buffers locally after exact validity decisions; preserve raw values, alpha/mask precedence, overviews and scale/offset conventions. |
| Rasterization | Use public rasterization with bounded owned `Layer` inputs. Remove the private borrowed burner and visited-cell implementation; preserve dtype, label order, replace/add and boundary ties. |
| CRS | Use public transforms and remove the private identity-query dependency. Retain geodesic calculations and only cache areas where the replacement can establish the existing exact reuse conditions. |
| Caches and codecs | Use upstream's packed mask cache, Zrip decoding and ordinary row/mask writer. Remove expanded-mask caching, the Zefiro fast path, direct raw `f64` placement and grouped mask-packing patches. Keep bounded disk staging and row-buffer reuse through public interfaces. |
| FlatGeobuf writes | Use `FeatureWriter::create_flatgeobuf` with `DeclaredSchema`; choose `FlatGeobufIndex::Required` for ROI and `Disabled` for minis. Its unique spool sits beside the output. Remove MGB's FGB parser, writer, property/geometry decoders and direct FlatGeobuf helper patch. |
| Dependency sources | Use pinned official Git revisions containing the required capabilities, then published releases when available. Terrio and the direct `terrio-crs` dependency must resolve to the same Cargo source identity. Enable Terrio `geotiff`, `sqlite` and `flatgeobuf`; keep defaults, HTTP and native backends disabled. |

These choices define the implementation. No separate exploratory optimization
projects are planned. If a choice fails a scientific, resource or performance
gate, fix that specific regression before removal. An upstream correction is
required only when public interfaces cannot support that fix; record its scope
in the upstream plan. Never relax a gate or copy private dependency code into MGB
as the workaround.

## MGB implementation

- [ ] **Preserve the baseline.** Retain checksummed qualified Rust and independent
  native executables, toolchain/settings and captured fixture checksums. The
  qualified source is `ae0bc22`; its native comparison base is
  `eca491c2e088aed42c1b5e4071bb417e4de1fe75`. Recover missing artifacts before
  running comparisons. Keep historical evidence and frozen references unchanged.
- [ ] **Migrate execution and vector adapters.** Replace all local `with_serial`,
  `ExecutionContext`, decode-context and shared encoder-context calls across
  `src/spatial/`, preparation and raster I/O. Connect upstream scopes to MGB's
  worker-plus-caller admission without global environment changes or Rayon
  global-pool initialization. Replace both format-specific reader implementations
  with Terrio's common public cursor/locator interface. Keep exact schema, Z/M,
  CRS, counts, filters, original order, attribute-only scans and selected geometry
  rereads; preserve stored coordinates, including polygon closing ordinates.
  Flatten `ThreadBudget::run`'s admission result explicitly. Project GeoPackage
  declarations onto the representable FGB schema deliberately: clear SQL-only
  type/column hints, keep IDs as ordinary attributes where required, and preserve
  the existing date and dimension conversion policy. Unsupported declaration
  errors must not silently drop metadata or alter values.
- [ ] **Migrate raster and CRS adapters.** Replace private nodata helpers, exact-tag
  access and direct `f64` reads with the public typed-read/mask combination.
  Preserve NaN handling, integer precision, casts and overview behavior. Rewire
  both rasterization paths and the CRS wrapper. Preserve bounded staging,
  single/multiband writes, masks, COG tiling/compression, units and metadata;
  update flush/close and error paths for the public writer interfaces.
  Resolve the scoped JPEG fallback limitation identified in the upstream plan
  before claiming codec equivalence; an opt-in unsupported error is not a
  completed replacement for an input that MGB previously decoded.
- [ ] **Migrate vector writing and memory accounting.** Use Terrio's FGB writer
  on staged output paths; request indexed ROI and unindexed mini outputs with
  fixed schema and declared Z/M. Preserve order, spool placement and cleanup.
  Count index/offset arrays, finalization and any schema-reencoding buffers.
  Retain the block-cache lock, resizing, poison recovery and restoration. Account
  for raw and converted buffers, owned geometries/backgrounds, decoder scratch and
  concurrent encoders; preserve admission before processing and publication.
- [ ] **Switch dependencies and tests.** Select official Terrio/Terrio CRS sources
  and update `Cargo.lock`, including transitive FlatGeobuf. Compile the cross-crate
  CRS conversion and inspect source identity/duplication. Remove direct production
  `flatgeobuf`, `flatbuffers` and `geozero` dependencies and the FGB-only processor
  bridge.
  Retain official dev dependencies only for independent fixture inspection.
  Replace `tests/zstandard.rs`'s private-source inclusion with public
  TIFF/codec framing, bounds and corrupt-input tests. Update spatial fixtures
  and Jacui adapters. Remove unused codec/dev dependencies, shims and trial pins.
- [ ] **Delete and document.** Remove all three vendor snapshots, their source
  manifest, README and formatter configuration. Remove live path/patch/build/test
  references, including hidden configuration. Update `docs/spatial_backend.md`,
  current dependency provenance, notices and build instructions. Retain applicable
  attribution and historical reports/checksums, including their historical paths.

Commit each buildable migration checkpoint with its affected checks. Upstream
work and independent adapters can proceed in separate worktrees once their API
contracts are agreed. Baseline/fixture preparation can start immediately. Final
dependency selection, vendor deletion and complete qualification follow combined
integration using accepted official sources containing all required changes.

## Acceptance and completion

- [ ] **Behavior and resource checks:** cover typed nodata/alpha/masks and large
  strips; geometry ties, ordering and dimensions; CRS bits, units, ellipsoid,
  area reuse and 3D reporting; vector schema, ring closure, declared M/Z, index
  choice and ordering, rowids and empty/multiple layers; codec bounds,
  corruption and fallback; one/many workers, concurrent writers, nesting/fork
  where applicable, errors/panics, cache retirement/restoration, low-memory
  rejection, temporary placement, overwrite cleanup and publication rollback.
- [ ] **Scientific and performance qualification:** all 15 stage/network cases
  and six complete pipelines (BHAE, TDXHydro, HydroSHEDS; one/four workers), using
  the independent native comparator and unchanged expected products/tolerances.
  Benchmark release binaries on the same host with identical inputs/resources,
  warmup, alternating pairs and ambient-load rules. Each case's median elapsed
  time and peak RSS must stay within 1.10 times the original native baseline;
  compare the qualified Rust baseline too. The allowance never compounds.
  Missing fixtures fail explicit runs; candidate outputs use fresh `runs/` paths.
- [ ] **Fresh-build checks:** from the exact vendor-free checkout and a new target,
  run formatting, locked all-target Clippy/tests and a locked build. Inspect the
  resolved enabled dependency/features and release linkage; repeat the native-
  tools-disabled audit without former build artifacts. Confirm compatible CRS
  source identity and no local override, private-source inclusion or maintained
  fork is required.
- [ ] **Finish:** record final source/binary/fixture hashes, commands, dependency
  graph, patch replacements and comparison/timing/RSS evidence. Resolve every
  failed gate before committing final removal. Move durable provenance to docs
  and remove both completed plans and their index entries.

Use the existing [migration report](../../tests/regression/jacui/rust_spatial_migration.md),
[shared data contracts](../../docs/shared_data_contracts.md) and
[execution controls](../../docs/execution.md). Standard checks are
`cargo fmt --all -- --check`,
`cargo clippy --all-targets --locked -- -D warnings` and
`cargo test --all-targets --locked`.
