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

Optimization checkpoint: source geometry validation uses an adaptive sweep,
polygon rasterization uses active edges, TIFF reads convert directly from typed
chunk caches, and temporary raster pixels use tile-local disk storage. Shared
decode contexts follow stage CPU admission. Nodata masks compare stored types;
exact integer tags, temporal ID rejection, indexed empty FGBs, overlapping edge
tiles, and 36 native pixel-tie captures are covered by tests. The latest BHAE
five-stage pipeline passes all 15 native scientific comparisons. Formatting,
Clippy, all-target tests, and the C/compiler-disabled all-target build audit pass.
A three-pair exploratory terrain/sample run passes, but external build activity
caused timing spikes and sampling needs a better quiet-machine margin. The
sampling cache is now three sixteenths of its memory budget. Full five-pair,
three-network qualification and serial pipeline comparison remain outstanding.

Sampling correction: controlled BHAE measurements exposed a real >10% runtime
and RSS regression in 1024-pixel windows. Sampling now uses 512-pixel windows
and serial decodes inside admitted readers, reserving one CPU token per read so
cached reads overlap other workers' statistics. Mask buffers avoid redundant
copies. Three clean paired runs pass the native comparator, with elapsed ratio
1.064 and RSS ratio 0.980. Formatting, Clippy, and all-target tests pass. The
independent full serial BHAE pipeline and final five-pair matrix are next.

Three-network qualification found remaining runtime failures in TDXHydro ROI,
preparation, and sampling, and HydroSHEDS ROI. TDXHydro aggregation/terrain and
all BHAE stages pass. No scientific mismatch was found. A later unchecked
HydroSHEDS `.aux.xml` statistics sidecar caused the native baseline itself to
fail strict metadata comparison; setting GDAL_PAM_ENABLED=NO makes the baseline
compare its checksummed standalone products successfully, without editing any
expected files or tolerances. The harness records that oracle environment.

Indexed hole/part validity, borrowed geodesic traversal, arithmetic WKB sizing,
and logical sparse staging tiles now pass all-target checks and native TDXHydro
ROI/preparation comparisons. Sparse staging reduces physical output writes by
about one third, but targeted timing still fails. Direct profiling is next;
these measurements do not constitute performance acceptance.

Direct profiling found full polygon relationships dominated TDXHydro validity
(1.3 seconds versus 0.19 for ring validation). Boundary summaries now use the
same robust intersections and exact single-point contacts to select containment
probes, retaining full DE-9IM for crossings, arcs, multiple contacts, or numeric
ambiguity. Connected-interior contact graphs remain. Independent review found
no counterexample with valid simple rings and holes; captured TDX ROI/sample
products and all-target checks pass. Three paired TDX timings pass at
0.973/1.075/1.027 for ROI/prepare/sample, and HydroSHEDS ROI passes at 1.059.

HydroSHEDS preparation exposed a one-ULP north-up origin reconstruction shift.
The adapter now preserves original affine bits when opening and setting grids,
with an exact round-trip test. Its four prepared products pass the native
comparator with PAM disabled. Formatting, Clippy, and all-target tests pass.
Final all-network five-pair qualification, full serial/multiple-worker pipeline
checks, and the final dependency audit remain outstanding.

Raster memory/performance checkpoint: encoding reuses typed staging slabs;
sampling uses a one-eighth-budget read cache and bounded tile-row area keys
(compensated longitude differences, validated against exact geodesic area bits).
Three paired BHAE/TDX prepare/sample checks pass; Hydro sample now passes both
metrics. Reusing Zrip encoder contexts was evaluated (independent byte equality
passed) but provided no stage gain and was removed. Preparation now batches
independent COGs through one shared pool, constrained by I/O slots, conservative
slab memory, and the previous worker+caller CPU ceiling. Three paired Hydro
prepare runs pass at elapsed ratio 0.912 and RSS ratio 0.783, with strict native
comparisons. Formatting, Clippy and all-target tests pass. Every previously
failing stage now has a passing targeted gate; the final complete matrix and
whole-pipeline verification are next.
