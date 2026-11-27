# Pixel-boundary reference

`pixel_ties.json` contains 36 independent GDAL captures, using the version
recorded in the file. Each burns two polygons with values 1 and 2 into an
8-by-8 Byte raster, initially zero. Cases cover polygon centres at 3.5 and its
adjacent floating-point values, holes, horizontal edges, clipping outside the
grid, ADD/REPLACE, and centre/all-touched rules.

`rows` uses the stored affine transform. `stripe_rows` concatenates independent
three-, three-, and two-row rasters with origins at y=8, 5, and 2. These have
separate native expectations: converting coordinates to a different local
pixel origin can round an ULP boundary differently, even in GDAL.

The Rust integration test reads the captured pixels directly; GDAL is not
required to build or run it. Existing Jacui and terrain references are unchanged.
