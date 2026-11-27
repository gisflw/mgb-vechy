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
- `ops/rasterize.rs` adds typed borrowed-geometry burns, reuses bounded visited
  bitmaps, and tracks active polygon edges per scanline. Intersection arithmetic,
  clipping, and fill/tie rules are unchanged; sparse sets remain for large grids.
- `tiff_mask.rs` caches expanded validity tiles within the existing process cache
  and expands mask bytes through bounded lookup tables.
  Large strips keep their bounded streaming path.
- `zstandard.rs` uses the pure Rust Zefiro 1.0 decoder for bounded TIFF tiles,
  retaining Zrip for encoding, streaming prefixes, oversized bounds, and fallback.
  Both decoders are exercised by the framing/bounds and differential tests.
- `cog.rs` and `geotiff.rs` expose direct double windows from typed chunk caches,
  without intermediate whole-window copies. Decode threads inherit the caller's
  execution context and keep nested codecs serial.
- `float_read.rs` exposes stored-type nodata masks, including exact 64-bit
  integer sentinels. `drivers/gtiff_write.rs` packs mask bytes in groups of eight.

## Terrio CRS 0.3.0

Source: <https://crates.io/crates/terrio-crs/0.3.0>.

`def.rs` and `lib.rs` cancel matching geographic conversions when the selected
datum operation leaves longitude and latitude exactly unchanged. This matches
PROJ's null operations and avoids adding radians-round-trip coordinate shifts.
Actual datum shifts, coordinate units, axes, and prime meridians still apply.
A two-dimensional identity query also avoids repeated coordinate visits when
every candidate datum operation is null; three-dimensional operation reporting
retains the original route.

## FlatGeobuf 6.0.1

Source: <https://crates.io/crates/flatgeobuf/6.0.1>.

`FgbWriter::create_with_options_in` lets MGB put the feature spool beside staged
outputs. Existing writer entry points retain their upstream behavior. The
HTTP-only `NodeItem::from_bytes` helper/import is gated with its consumers.

Remove individual patches when upstream provides equivalent public interfaces
and the scientific, resource, and performance comparisons pass unchanged.
