//! Shared raster windows, geometry-independent CRS transforms, and cell areas.
use super::super::model::{Grid, Window};
use crate::spatial::{
    Dataset, DriverManager,
    raster::{Buffer, GdalType, RasterCreationOptions},
    spatial_ref::{AxisMappingStrategy, CoordTransform, SpatialRef},
};
use anyhow::{Context, Result, bail, ensure};
use geographiclib_rs::{Geodesic, PolygonArea, Winding};
use std::path::Path;
pub(crate) const BLOCK: usize = 512;

pub(crate) fn spatial_ref(wkt: &str) -> Result<SpatialRef> {
    let mut crs = SpatialRef::from_wkt(wkt)?;
    crs.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
    Ok(crs)
}

pub(crate) fn windows(bounds: Window) -> impl Iterator<Item = Window> {
    windows_sized(bounds, BLOCK)
}
pub(crate) fn windows_sized(bounds: Window, size: usize) -> impl Iterator<Item = Window> {
    (bounds.y..bounds.y + bounds.height)
        .step_by(size)
        .flat_map(move |y| {
            (bounds.x..bounds.x + bounds.width)
                .step_by(size)
                .map(move |x| Window {
                    x,
                    y,
                    width: size.min(bounds.x + bounds.width - x),
                    height: size.min(bounds.y + bounds.height - y),
                })
        })
}

pub(crate) struct RasterBlock {
    pub values: Buffer<f64>,
    pub mask: Buffer<u8>,
}
impl RasterBlock {
    pub fn value(&self, index: usize) -> Option<f64> {
        let value = self.values.data()[index];
        (self.mask.data()[index] != 0 && !value.is_nan()).then_some(value)
    }
}

pub(crate) fn read(source: &Dataset, window: Window) -> Result<RasterBlock> {
    let band = source.rasterband(1)?;
    let position = (window.x as isize, window.y as isize);
    let size = (window.width, window.height);
    let values = band.read_as::<f64>(position, size, size, None)?;
    let flags = band.mask_flags()?;
    // All of these stored types are represented exactly in the f64 read buffer.
    // Retain typed source-mask reads for 64-bit integer sentinels.
    let mask = if flags.is_nodata()
        && !matches!(
            band.band_type(),
            crate::spatial::raster::GdalDataType::Int64
                | crate::spatial::raster::GdalDataType::UInt64
        )
        && let Some(nodata) = band.no_data_value()
    {
        Buffer::new(
            size,
            terrio::converted_nodata_mask(values.data(), band.band_type().terrio(), nodata)?
                .unwrap_or_else(|| vec![255; size.0 * size.1]),
        )
    } else {
        band.open_mask_band()?.read_as(position, size, size, None)?
    };
    Ok(RasterBlock { values, mask })
}

pub(crate) struct CellAreas {
    transform: CoordTransform,
    geodesic: Geodesic,
    affine: [f64; 6],
    geographic: bool,
}
impl CellAreas {
    pub fn new(grid: &Grid) -> Result<Self> {
        let source = spatial_ref(&grid.wkt)?;
        let mut target = source.geog_cs()?;
        // Geodesic polygon coordinates must be degrees, even for source CRSs in grads.
        target.normalize_to_degrees()?;
        target.set_axis_mapping_strategy(AxisMappingStrategy::TraditionalGisOrder);
        let a = source.semi_major()?;
        let b = source.semi_minor()?;
        ensure!(
            a.is_finite() && b.is_finite() && a > 0. && b > 0.,
            "Source CRS lacks a usable ellipsoid"
        );
        Ok(Self {
            transform: CoordTransform::new(&source, &target)?,
            geodesic: Geodesic::new(a, (a - b) / a),
            affine: grid.transform,
            geographic: source.is_geographic(),
        })
    }
    pub fn is_geographic(&self) -> bool {
        self.geographic
    }
    /// Equal compensated longitude differences yield identical geographic cell
    /// areas within a row. Other coordinate transformations retain direct reads.
    pub fn row_area_key(&self, column: usize) -> Option<(u64, u64)> {
        if !self.geographic || !self.transform.is_identity() {
            return None;
        }
        let x0 = self.affine[0] + column as f64 * self.affine[1];
        let x1 = x0 + self.affine[1];
        if x0.abs() >= 180. || x1.abs() >= 180. {
            return None;
        }
        // Error-free TwoDiff, preserving the low part used by geodesic angles.
        let difference = x1 - x0;
        let b_virtual = x1 - difference;
        let a_virtual = difference + b_virtual;
        let error = (x1 - a_virtual) + (b_virtual - x0);
        Some((difference.to_bits(), error.to_bits()))
    }
    pub fn area(&self, column: usize, row: usize) -> Result<f64> {
        let t = self.affine;
        let x0 = t[0] + column as f64 * t[1];
        let x1 = x0 + t[1];
        let y0 = t[3] + row as f64 * t[5];
        let y1 = y0 + t[5];
        let mut x = [x0, x1, x1, x0];
        let mut y = [y0, y0, y1, y1];
        self.transform.transform_coords(&mut x, &mut y, &mut [])?;
        let mut polygon = PolygonArea::new(&self.geodesic, Winding::CounterClockwise);
        for i in 0..4 {
            polygon.add_point(y[i], x[i]);
        }
        let (_, area, _) = polygon.compute(true);
        let area = area.abs() / 1e6;
        if !area.is_finite() || area <= 0. {
            bail!("Raster grid produced invalid geodesic cell area");
        }
        Ok(area)
    }
}

pub(crate) fn canonical_grid(dem: &Dataset) -> Result<Grid> {
    let transform = dem.geo_transform()?;
    ensure!(
        transform.iter().all(|v| v.is_finite())
            && transform[1] > 0.
            && transform[5] < 0.
            && transform[2] == 0.
            && transform[4] == 0.,
        "DEM must have a north-up, unrotated grid"
    );
    let (width, height) = dem.raster_size();
    let crs = dem.spatial_ref().context("DEM must declare a CRS")?;
    let grid = Grid {
        transform,
        width,
        height,
        wkt: crs.to_wkt()?,
    };
    Ok(grid)
}

pub(crate) fn validate_raster(
    source: &Dataset,
    path: &Path,
    grid: &Grid,
    dtype: &str,
    metres: bool,
) -> Result<()> {
    let band = source.rasterband(1)?;
    ensure!(
        source.raster_count() == 1 && source.raster_size() == (grid.width, grid.height),
        "Raster grid/CRS mismatch (dimensions): {}",
        path.display()
    );
    let actual_transform = source.geo_transform()?;
    ensure!(
        actual_transform == grid.transform,
        "Raster grid/CRS mismatch (transform {actual_transform:?}, expected {:?}): {}",
        grid.transform,
        path.display()
    );
    ensure!(
        source.spatial_ref()? == spatial_ref(&grid.wkt)?,
        "Raster grid/CRS mismatch (CRS): {}",
        path.display()
    );
    ensure!(
        source.metadata_item("LAYOUT", "IMAGE_STRUCTURE").as_deref() == Some("COG")
            && band.block_size() == (BLOCK, BLOCK),
        "Raster must be a COG with 512-pixel tiles: {}",
        path.display()
    );
    let mask = band.mask_flags()?;
    ensure!(
        mask.is_per_dataset()
            && !mask.is_nodata()
            && !mask.is_alpha()
            && !mask.is_all_valid()
            && band.no_data_value().is_none()
            && !Path::new(&format!("{}.msk", path.display())).exists(),
        "Raster must have an internal per-dataset mask and no nodata sentinel: {}",
        path.display()
    );
    ensure!(
        band.band_type().name() == dtype,
        "Raster dtype must be {dtype}: {}",
        path.display()
    );
    if metres {
        ensure!(
            source.metadata_item("units", "").as_deref() == Some("m") && band.unit() == "m",
            "Raster must declare metre units: {}",
            path.display()
        );
    }
    Ok(())
}

pub(crate) fn mini_windows(source: &Dataset, grid: &Grid) -> Result<Vec<(i64, Window)>> {
    let raw = source
        .metadata_item("mini_index", "")
        .context("Catchment grid lacks mini_index")?;
    let index: Vec<(i64, f64, f64, f64, f64)> =
        serde_json::from_str(&raw).context("Invalid mini_index")?;
    ensure!(!index.is_empty(), "mini_index is empty");
    let mut previous = 0;
    index
        .into_iter()
        .map(|(id, minx, miny, maxx, maxy)| {
            ensure!(
                id > previous && id <= i32::MAX as i64,
                "mini_index IDs must be positive, unique, ascending int32 IDs"
            );
            previous = id;
            ensure!(
                [minx, miny, maxx, maxy].iter().all(|v| v.is_finite())
                    && minx < maxx
                    && miny < maxy,
                "Mini {id} has invalid bounds"
            );
            let t = grid.transform;
            let pixel = |coordinate: f64, origin: f64, scale: f64, limit: usize| -> Result<usize> {
                let rounded = ((coordinate - origin) / scale).round();
                ensure!(
                    rounded >= 0.
                        && rounded <= limit as f64
                        && (coordinate - (origin + rounded * scale)).abs() <= 1e-12,
                    "Mini {id} bounds are outside the grid or not pixel edges"
                );
                Ok(rounded as usize)
            };
            let x = pixel(minx, t[0], t[1], grid.width)?;
            let right = pixel(maxx, t[0], t[1], grid.width)?;
            let y = pixel(maxy, t[3], t[5], grid.height)?;
            let bottom = pixel(miny, t[3], t[5], grid.height)?;
            ensure!(right > x && bottom > y, "Mini {id} has empty pixel bounds");
            Ok((
                id,
                Window {
                    x,
                    y,
                    width: right - x,
                    height: bottom - y,
                },
            ))
        })
        .collect()
}

pub(crate) fn staging_raster<T: GdalType>(
    directory: &Path,
    name: &str,
    grid: &Grid,
) -> Result<Dataset> {
    let mut ds = DriverManager::get_driver_by_name("GTiff")?
        .create_with_band_type_with_options::<T, _>(
            directory.join(format!("work-{name}")),
            grid.width,
            grid.height,
            1,
            &RasterCreationOptions::from_iter([
                "TILED=YES",
                "SPARSE_OK=YES",
                "BLOCKXSIZE=512",
                "BLOCKYSIZE=512",
                "BIGTIFF=IF_SAFER",
            ]),
        )?;
    ds.set_geo_transform(&grid.transform)?;
    ds.set_spatial_ref(&spatial_ref(&grid.wkt)?)?;
    Ok(ds)
}
pub(crate) fn attach_mask(ds: &mut Dataset, validity: &Dataset, grid: &Grid) -> Result<()> {
    let mut band = ds.rasterband(1)?;
    band.create_mask_band(true)?;
    let mut mask = band.open_mask_band()?;
    let source = validity.rasterband(1)?;
    for window in windows(Window {
        x: 0,
        y: 0,
        width: grid.width,
        height: grid.height,
    }) {
        let position = (window.x as isize, window.y as isize);
        let size = (window.width, window.height);
        let mut values = source.read_as::<u8>(position, size, size, None)?;
        mask.write(position, size, &mut values)?;
    }
    ds.flush_cache()?;
    Ok(())
}
pub(crate) fn finish_cog(
    source: &Dataset,
    path: &Path,
    workers: usize,
    resampling: Option<&str>,
) -> Result<()> {
    let options = cog_options(workers, resampling);
    let mut output =
        source.create_copy(&DriverManager::get_driver_by_name("COG")?, path, &options)?;
    output.flush_cache()?;
    Ok(())
}
pub(crate) fn finish_cog_in(
    source: &Dataset,
    path: &Path,
    workers: usize,
    resampling: Option<&str>,
    context: &terrio::ExecutionContext,
) -> Result<()> {
    let options = cog_options(workers, resampling);
    let mut output = source.create_copy_in(
        &DriverManager::get_driver_by_name("COG")?,
        path,
        &options,
        context,
    )?;
    output.flush_cache()?;
    Ok(())
}
fn cog_options(workers: usize, resampling: Option<&str>) -> RasterCreationOptions {
    let mut options = vec![
        "BLOCKSIZE=512".to_owned(),
        "COMPRESS=ZSTD".to_owned(),
        "LEVEL=1".to_owned(),
        "PREDICTOR=STANDARD".to_owned(),
        "BIGTIFF=IF_SAFER".to_owned(),
        format!("NUM_THREADS={workers}"),
    ];
    if let Some(resampling) = resampling {
        options.push(format!("OVERVIEW_RESAMPLING={resampling}"));
    }
    RasterCreationOptions::from_iter(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geographic_row_cache_keys_preserve_geodesic_area_bits() -> Result<()> {
        for origin in [-179., -54.5505549542716, -0.1, 0., 31.9, 63.9, 179.] {
            let grid = Grid {
                transform: [
                    origin,
                    0.00026949458523585647,
                    0.,
                    -28.13792964447578,
                    0.,
                    -0.00026949458523585647,
                ],
                width: 17107,
                height: 9905,
                wkt: SpatialRef::from_epsg(4326)?.to_wkt()?,
            };
            let areas = CellAreas::new(&grid)?;
            for row in [0, 511, 512, 9904] {
                let mut values = std::collections::HashMap::new();
                for column in [0, 1, 255, 511, 512, 1023, 17000] {
                    if let Some(key) = areas.row_area_key(column) {
                        let bits = areas.area(column, row)?.to_bits();
                        if let Some(previous) = values.insert(key, bits) {
                            assert_eq!(
                                bits, previous,
                                "origin={origin}, row={row}, column={column}"
                            );
                        }
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn cog_helper_preserves_gdal_default_overviews_and_supports_explicit_resampling() -> Result<()>
    {
        let temp = tempfile::tempdir()?;
        let mut source = DriverManager::get_driver_by_name("MEM")?
            .create_with_band_type::<f32, _>("", 1025, 513, 1)?;
        source.set_geo_transform(&[0., 1., 0., 513., 0., -1.])?;
        source.set_spatial_ref(&SpatialRef::from_epsg(3857)?)?;
        let values = (0..1025 * 513)
            .map(|i| ((i % 1025) * (i % 1025) + i / 1025) as f32)
            .collect();
        source
            .rasterband(1)?
            .write((0, 0), (1025, 513), &mut Buffer::new((1025, 513), values))?;
        source.rasterband(1)?.create_mask_band(true)?;
        source.rasterband(1)?.open_mask_band()?.fill(255., None)?;
        let mut reference = source.create_copy(
            &DriverManager::get_driver_by_name("COG")?,
            temp.path().join("reference.tif"),
            &RasterCreationOptions::from_iter(["BLOCKSIZE=512"]),
        )?;
        reference.flush_cache()?;
        finish_cog(&source, &temp.path().join("default.tif"), 1, None)?;
        finish_cog(
            &source,
            &temp.path().join("nearest.tif"),
            1,
            Some("NEAREST"),
        )?;
        let overview = |ds: &Dataset| -> Result<Vec<f32>> {
            let band = ds.rasterband(1)?.overview(0)?;
            let size = band.size();
            Ok(band
                .read_as::<f32>((0, 0), size, size, None)?
                .data()
                .to_vec())
        };
        let expected = overview(&reference)?;
        assert_eq!(
            overview(&Dataset::open(temp.path().join("default.tif"))?)?,
            expected
        );
        assert_ne!(
            overview(&Dataset::open(temp.path().join("nearest.tif"))?)?,
            expected
        );
        Ok(())
    }
}
