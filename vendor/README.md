# Spatial dependencies

Published source snapshots are pinned by the archive checksums in
[`upstream.json`](upstream.json). Upstream source, notices, licenses, and build
scripts are retained. Their examples, development dependencies, and upstream
test/benchmark targets are omitted; MGB exercises the selected interfaces in
its own tests. Formatting is disabled inside snapshots to preserve upstream
source formatting. MGB additions follow the repository's Rust formatting.

Only Terrio's `geotiff` and `sqlite` features are enabled. Its SQLite reader,
projection engine, ZSTD codec, and raster/vector drivers use Rust. Optional
native backends in the upstream package are not enabled. FlatGeobuf's HTTP
features are disabled. The application never initializes Rayon’s global pool.

## Terrio 0.10.0

Source: <https://crates.io/crates/terrio/0.10.0>.

- `mgb_execution.rs`, `par.rs`, and their exports add an owned execution context
  and a scoped serial mode. These let MGB enforce its worker limit for decoding,
  compression, and background tasks without changing environment variables.
- `stream/gpkg_random.rs` adds page-backed GeoPackage row locators, schema
  inspection, and random reads. It retains signed physical rowids separately
  from scan ordinals, including tables without an INTEGER PRIMARY KEY alias.
- `ops/rasterize.rs` replaces hash sets with a bounded bitmap for small raster
  windows, retaining sparse sets for larger grids and the same burn rules.

## Terrio CRS 0.3.0

Source: <https://crates.io/crates/terrio-crs/0.3.0>.

`def.rs` and `lib.rs` cancel matching geographic conversions when the selected
datum operation leaves longitude and latitude exactly unchanged. This matches
PROJ's null operations and avoids adding radians-round-trip coordinate shifts.
Actual datum shifts, coordinate units, axes, and prime meridians still apply.

## FlatGeobuf 6.0.1

Source: <https://crates.io/crates/flatgeobuf/6.0.1>.

`FgbWriter::create_with_options_in` lets MGB put the feature spool beside staged
outputs. Existing writer entry points retain their upstream behavior. The
HTTP-only `NodeItem::from_bytes` helper/import is gated with its consumers.

Remove individual patches when upstream provides equivalent public interfaces
and the scientific, resource, and performance comparisons pass unchanged.
