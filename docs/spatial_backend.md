# Rust spatial backend

The preprocessing library, CLI, tests, and Jacui tools use Rust implementations
for geometry, coordinate transforms, vector/raster storage, and compression.
The enabled dependency graph requires no native GIS, projection, database, or
codec library. Operating-system bindings used by Rust and file handling remain.

## Evaluated libraries

| Library | Selected use | Evaluation in MGB |
| --- | --- | --- |
| [Terrio 0.10](https://docs.rs/terrio/0.10.0/terrio/) | Lazy GeoTIFF/COG reads and writes, GeoPackage pages, CRS transforms, rasterization | Supplies the broad I/O coverage. Defaults are disabled; only `geotiff` and `sqlite` are enabled. The maintained source patches preserve bounded reads, explicit worker limits, and the frozen rasterization conventions. |
| [geo 0.33](https://docs.rs/geo/0.33.1/geo/) | Planar predicates, intersections, centroids, geometry types | Replaces GEOS predicates. MGB retains floating-coordinate union kernels because quantized overlay changed captured topology and source vertices in evaluation. Geodesic measures retain GeographicLib and the source ellipsoid. |
| [Rayon 1.12](https://docs.rs/rayon/1.12.0/rayon/) | Owned worker pools for geometry batches and codecs | Scoped execution follows the stage's worker budget. Sampling reads decode serially inside admitted workers, allowing cached reads and statistics to overlap; parallel chunk codecs avoid nested pools. The application does not configure the global pool. |
| [rstar 0.14](https://docs.rs/rstar/0.14.0/rstar/) | Bounding-box candidate queries for topology and line noding | Avoids all-pairs geometry work. Exact predicates decide results after candidate filtering; processing order and scientific ties remain explicit. |

FlatGeobuf has an explicit schema adapter and record offsets for bounded random
access. GeoPackage reads retain signed physical rowids separately from scan
ordinals. The vector adapter preserves source Z/M ordinates; planar scientific
operations use XY. Temporary raster pixels use bounded tile buffers and sparse
files, then stream through the COG writer.

Preparation encodes independent COGs in bounded batches using one shared pool.
The I/O limit and a conservative slab-memory estimate bound each batch. A
budget that cannot admit one encoder fails before processing. Codec
workers decrease as I/O coordinators increase, retaining the previous
worker-plus-caller ceiling. Staging reads reuse typed row buffers. Sampling
caches geographic row areas only when compensated longitude differences match,
preserving the geodesic calculation's floating-point inputs.

## Supported files

Vector inputs are FlatGeobuf and standalone GeoPackage files. A nonempty SQLite
WAL must be checkpointed before using a GeoPackage, so the named input file and
its checksum describe the complete dataset. FileGDB support was removed.
Raster inputs are GeoTIFF/COG. The stage guides specify the stricter alignment,
mask, units, and COG requirements for prepared and terrain inputs.

Stored sample types determine nodata masks before lossy numeric conversion.
Float32 nodata follows Float32 rounding and comparison rules; 64-bit integer
nodata retains the exact TIFF integer tag. Explicit masks take precedence.
Scale and offset metadata are not implicitly applied to stored samples.

## Maintaining the adapters

[Vendor provenance and patches](../vendor/README.md) describe pinned source
snapshots and their archive checksums. Changes must pass the synthetic fixtures
and captured Jacui comparisons without changing expected products or tolerances.
The preserved native comparator remains the independent migration oracle.
The [migration validation report](../tests/regression/jacui/rust_spatial_migration.md)
records scientific comparisons, stage timings, peak RSS, and dependency audits.

The paired [benchmark harness](../tests/support/jacui/benchmark.py) snapshots
both release executables, warms each stage, alternates execution order, records
elapsed time and exact child peak RSS, and validates products before admitting
measurements. This first migration allows at most a 10% increase in median
elapsed time and peak RSS for each stage on each captured network. Historical
manifest timings are not a substitute for measurements on the same machine.
The Linux harness samples other processes' CPU use and repeats a measurement
when they consume more than half a core on average. This rule applies equally
to both executables and is independent of their measured speed; rejected runs
retain their measurements and comparison logs.
The native oracle runs with `GDAL_PAM_ENABLED=NO`: frozen manifests checksum
the standalone products, while later desktop GIS statistics in `.aux.xml`
sidecars are outside those checksums. Embedded metadata remains compared
strictly, and expected files and numerical tolerances are unchanged.
