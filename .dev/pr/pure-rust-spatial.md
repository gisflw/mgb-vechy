# Pure Rust spatial migration

Replace GDAL/GEOS across all targets. Keep FlatGeobuf/GeoPackage vector and
GeoTIFF/COG raster inputs; remove FileGDB support. Preserve existing scientific
products and tolerances. The first pass permits at most 10% increase in elapsed
time and peak RSS for each stage on each Jacui network.

Use pinned Terrio 0.10 with narrowly maintained geometry/execution patches,
geo 0.33, rstar 0.14, Rayon 1.12, explicit FlatGeobuf schemas, and the existing
GeographicLib implementation. Preserve bounded processing and existing public
stage APIs. Native database/compression/projection backends are excluded.

Commit functioning checkpoints after formatting, Clippy, and all-target tests.
Preserve native release executables under ignored runs/native-baseline before
replacing the dependencies. Captures live at
/workspace/mgb-hydronet/tests/regression/jacui; their 53 referenced files were
verified against frozen manifest checksums. Never overwrite captured products.

Complete the migration only after full scientific comparisons, paired release
benchmarks, and an audit of all-target dependencies and linked artifacts.
Record validation evidence here while work is active; remove this document
once implementation and validation are complete.

Geometry checkpoint: GEOS was replaced with geo/rstar and floating-coordinate
union kernels. All three captured aggregation outputs pass the original native
comparator. Final timing and RSS qualification remains outstanding.

I/O checkpoint: all-target formatting, Clippy, and tests pass without GDAL or
GEOS. Initial single-stage BHAE products from all five stages pass the preserved
native comparator. GeoPackage CRS, source Z/M dimensions, empty FGB files,
null-datum coordinate identity, cache restoration, masks, and overview tests pass.
Timing qualification is still open: the initial BHAE Rust/native elapsed ratios
were 1.75/2.74/1.52/1.16/1.36 (ROI/aggregate/prepare/terrain/sample).
These measurements are failures, not acceptance evidence. Memory mostly improved.
The paired harness under tests/support/jacui records exact child peak RSS and
compares every output before admitting timing results. Current optimizations
remove geometry serialization, index polygon containment, reuse visited bitmaps,
and propagate the requested COG compression level. Requalify all three networks
and serial/multiple-worker products before completion.
