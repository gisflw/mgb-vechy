# Pure Rust spatial migration validation

All 15 stage/network cases pass the first-pass limit of at most 10% additional
median elapsed time and peak RSS. All scientific comparisons pass with the
frozen expected products and tolerances unchanged. Qualification date: 2026-11-27.

[Full-precision measurements and provenance](rust_spatial_migration.json) retain
individual samples, binary hashes, fixture-manifest hashes, build-audit details,
and the final pipeline results. [Backend evaluation](../../../docs/spatial_backend.md)
explains the selected Terrio, geo, Rayon, and rstar roles and maintained patches.

## Comparison method

The [paired Linux harness](../../support/jacui/benchmark.py) snapshots both
release binaries, performs one warmup pair, then measures five alternating pairs
for each case. Timings include the child CLI's input checksums, computation,
compression, and publication; comparison runs are outside the timed interval.
Exact child peak RSS comes from `wait4`. Reported ratios divide the candidate
median by the native median, independently for elapsed time and RSS.
Workers=4, memory=4096 MiB, I/O slots=2. This is a warmed-filesystem measurement,
not a cold-storage throughput test.

Each run's products pass the preserved native comparator, or their data-file
checksums exactly match a previously compared run of that executable. Integer
values, ownership, masks, schema, ordering, metadata, and scientific decisions
retain their contracts. Existing floating-point tolerances are unchanged.
Other-process CPU use is sampled; measurements consuming more than 0.5 external
cores on average are repeated equally for either executable. The complete matrix
needed no such repeats. Historical manifest timings are not used as a baseline.

The complete matrix contains 150 timed runs at `1090d5afd103cfb14e0bbcd10f3e16b0e802e485`.
The final change, `4a266194a3255168c20f5f6413f9008470b30a69`, rejects preparation
budgets that cannot admit one COG encoder, before creating outputs or processing.
Its default concurrency remains two encoders sharing three codec workers.
Preparation was requalified with another five pairs on each network (30 timed
runs); those final preparation values replace the earlier ones in the table.
The other twelve cases retain their complete-matrix measurements.

The native executable is from `eca491c2e088aed42c1b5e4071bb417e4de1fe75`.
Its independent native Jacui oracle includes the captured-root relocation fix.
All 53 files referenced by the 15 frozen manifests were SHA-256 verified.
The historical scientific source/tests remain at
`0e29ede1d2fbb729cbdffebb2eb5b13bebf231c0`; HydroSHEDS retains its documented
later capture provenance. No expected file was refreshed for this migration.

The native oracle uses `GDAL_PAM_ENABLED=NO`. Later desktop GIS `.aux.xml`
statistics beside the HydroSHEDS DEM are outside the capture's checksums and
otherwise make even the native baseline fail metadata comparison. Reading the
checksummed standalone TIFF passes; embedded metadata is still compared strictly.
No product or tolerance was altered to accommodate those sidecars.

## Results

Seconds and MiB columns show native / Rust medians. Every row passes both limits.

| Network | Stage | Seconds | Time change | Peak RSS MiB | RSS change |
| --- | --- | --- | --- | --- | --- |
| bhae | define-roi | 1.213 / 1.093 | -9.87% | 152.9 / 33.1 | -78.32% |
| bhae | aggregate | 1.365 / 0.968 | -29.07% | 84.3 / 81.8 | -3.01% |
| bhae | prepare | 10.267 / 8.320 | -18.96% | 2462.2 / 1911.1 | -22.38% |
| bhae | terrain-products | 12.173 / 11.555 | -5.08% | 2036.1 / 1501.5 | -26.26% |
| bhae | sample-minis | 6.232 / 6.546 | +5.04% | 1624.4 / 1412.6 | -13.04% |
| tdxhydro | define-roi | 1.298 / 1.245 | -4.06% | 158.5 / 35.6 | -77.55% |
| tdxhydro | aggregate | 3.589 / 1.451 | -59.56% | 93.8 / 83.6 | -10.88% |
| tdxhydro | prepare | 10.794 / 9.130 | -15.41% | 2506.3 / 1991.8 | -20.53% |
| tdxhydro | terrain-products | 12.017 / 12.229 | +1.76% | 2094.0 / 1515.4 | -27.63% |
| tdxhydro | sample-minis | 6.773 / 6.987 | +3.16% | 1597.8 / 1035.5 | -35.19% |
| hydrosheds | define-roi | 1.693 / 1.799 | +6.24% | 174.4 / 50.1 | -71.24% |
| hydrosheds | aggregate | 4.621 / 1.257 | -72.80% | 101.0 / 107.6 | +6.59% |
| hydrosheds | prepare | 9.276 / 8.421 | -9.22% | 2528.5 / 1954.4 | -22.71% |
| hydrosheds | terrain-products | 12.130 / 12.064 | -0.54% | 2082.7 / 1584.0 | -23.94% |
| hydrosheds | sample-minis | 6.275 / 6.573 | +4.75% | 1605.4 / 1326.4 | -17.38% |

The largest elapsed increase is 6.24%
(hydrosheds/define-roi); the largest RSS increase is
6.59% (hydrosheds/aggregate).
These measurements establish the captured cases on this host, rather than a
performance bound for every possible dataset or storage device.

Host: Linux 7.0.0-43-generic x86_64, Intel Xeon w3-2535, 10 physical/20 logical
cores, 128,759,436 KiB RAM; Rust 1.100.0 (`0ef1bc386`, 2026-11-09), release profile.

## Scientific and dependency checks

All five stages chained through candidate upstream products pass the native
comparison on all three networks with both one and four workers (six complete
pipelines) on the final executable. Parallel validation wall times are retained
only as diagnostics, not as performance measurements. The all-target suite also
covers the 26 frozen terrain cases, 36 independent GDAL rasterization boundary
captures, projected/geographic transforms, masks and exact nodata, dimensional
vector storage, topology contacts, bounded staging, and failure cleanup.

The final source passed:

- `cargo fmt --all -- --check`.
- `cargo clippy --all-targets --locked -- -D warnings`.
- `cargo test --all-targets --locked`: 200 passed, zero failed; one opt-in
  scientific test ignored by default. The explicit pipelines above exercise
  that opt-in scientific workflow with local fixtures.
- A fresh `cargo check --all-targets --locked` target directory with `CC`, `CXX`,
  `PKG_CONFIG`, `GDAL_CONFIG`, and `GEOS_CONFIG` all set to `/bin/false`, followed
  by an incremental check of the final admission change in the same directory.
- Enabled dependencies across all targets/features contain no GDAL, GEOS, native
  projection, database, or codec bindings. Release linkage is limited to the
  Linux loader/vDSO, libc, libm, and libgcc_s. Optional upstream native features
  remain disabled. The full enabled tree is retained in the JSON evidence.

## Reproduction

Keep the independently preserved native executables and obtain the original
large local fixtures; absent fixtures must fail explicit runs. Build the locked
release candidate, then use a new output directory beneath `runs/`:

```bash
cargo build --release --locked --bin mgb --example jacui
python3 tests/support/jacui/benchmark.py \
  --fixture /path/to/jacui --oracle /path/to/native/jacui \
  --baseline /path/to/native/mgb --candidate target/release/mgb \
  --output runs/rust-spatial-recheck --pairs 5 --workers 4
```

For each network, run the complete pipeline with `--workers 1` and `--workers 4`
using the preserved oracle's `run` and `compare` commands as described in the
[Jacui guide](README.md), with `GDAL_PAM_ENABLED=NO` and fresh output paths.
The benchmark harness removes only successfully compared data products to bound
storage use; logs, manifests, measurements, and executable snapshots remain.
