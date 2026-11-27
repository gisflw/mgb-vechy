#[path = "../src/spatial/mod.rs"]
mod spatial;

use anyhow::Result;
use spatial::{
    Dataset, DriverManager,
    crs::{CoordTransform, SpatialRef},
    vector::{Feature, FieldDefn, Geometry, LayerOptions, OGRFieldType},
};

#[test]
fn flatgeobuf_preserves_source_ordinates_and_declared_dimensions() -> Result<()> {
    let temp = tempfile::tempdir()?;
    for (dimension, tag, extras) in [(1, "Z", " 3"), (2, "M", " 4"), (3, "ZM", " 3 4")] {
        for indexed in [false, true] {
            let path = temp.path().join(format!("{dimension}-{indexed}.fgb"));
            let mut dataset =
                DriverManager::get_driver_by_name("FlatGeobuf")?.create_vector_only(&path)?;
            let source = SpatialRef::from_epsg(4326)?;
            let target = SpatialRef::from_epsg(3857)?;
            let layer = dataset.create_layer(LayerOptions {
                name: "source",
                srs: Some(&target),
                ty: 1000 * dimension + 2,
                options: Some(&[if indexed {
                    "SPATIAL_INDEX=YES"
                } else {
                    "SPATIAL_INDEX=NO"
                }]),
            })?;
            let original =
                Geometry::from_wkt(&format!("LINESTRING {tag} (1 2{extras},5 6{extras})"))?;
            let projected = original.transform(&CoordTransform::new(&source, &target)?)?;
            let mut feature = Feature::new(layer.defn())?;
            feature.set_geometry(projected)?;
            feature.create(&layer)?;
            dataset.flush_cache()?;
            // Inspect headers and ordinate vectors independently of our vector adapter.
            let bytes = std::fs::read(&path)?;
            let header = flatgeobuf::size_prefixed_root_as_header(&bytes[8..])?;
            assert_eq!(header.has_z(), dimension != 2);
            assert_eq!(header.has_m(), dimension != 1);
            let opened = Dataset::open(&path)?;
            let layer = opened.layer(0)?;
            assert_eq!(layer.defn().geometry_type(), dimension * 1000 + 2);
            let feature = layer.feature(0).unwrap();
            let decoded = wbvector::Geometry::from_wkb(&feature.geometry().unwrap().wkb()?)?;
            let wbvector::Geometry::LineString(points) = decoded else {
                panic!("line expected")
            };
            assert_eq!(points[0].z, (dimension != 2).then_some(3.));
            assert_eq!(points[0].m, (dimension != 1).then_some(4.));
            assert!((points[0].x - 111319.49079327357).abs() < 1e-8);
        }
    }
    Ok(())
}

#[test]
fn geopackage_epsg_crs_and_null_integer_fields_are_retained() -> Result<()> {
    let temp = tempfile::tempdir()?;
    for epsg in [4326, 3857] {
        let path = temp.path().join(format!("source-{epsg}.gpkg"));
        let mut dataset = DriverManager::get_driver_by_name("GPKG")?.create_vector_only(&path)?;
        let crs = SpatialRef::from_epsg(epsg)?;
        let layer = dataset.create_layer(LayerOptions {
            name: "network",
            srs: Some(&crs),
            ty: 2,
            options: None,
        })?;
        FieldDefn::new("id", OGRFieldType::OFTInteger64)?.add_to_layer(&layer)?;
        FieldDefn::new("down", OGRFieldType::OFTInteger64)?.add_to_layer(&layer)?;
        let mut feature = Feature::new(layer.defn())?;
        feature.set_field_integer64(0, 9_007_199_254_740_993)?;
        feature.set_field_null(1)?;
        feature.set_geometry(Geometry::from_wkt("LINESTRING (0 0, 1 1)")?)?;
        feature.create(&layer)?;
        dataset.flush_cache()?;
        let opened = Dataset::open(&path)?;
        let layer = opened.layer_by_name("network")?;
        assert_eq!(layer.spatial_ref(), Some(crs));
        let row = layer.feature(0).unwrap();
        assert_eq!(row.field_as_integer64(0)?, Some(9_007_199_254_740_993));
        assert_eq!(row.field(1)?, None);
    }
    Ok(())
}

#[test]
fn empty_flatgeobuf_remains_a_valid_dataset() -> Result<()> {
    let temp = tempfile::tempdir()?;
    for indexed in ["NO", "YES"] {
        let path = temp.path().join(format!("empty-{indexed}.fgb"));
        let mut dataset =
            DriverManager::get_driver_by_name("FlatGeobuf")?.create_vector_only(&path)?;
        dataset.create_layer(LayerOptions {
            name: "empty",
            srs: Some(&SpatialRef::from_epsg(4326)?),
            ty: 2,
            options: Some(&[&format!("SPATIAL_INDEX={indexed}")]),
        })?;
        dataset.flush_cache()?;
        assert_eq!(Dataset::open(path)?.layer(0)?.feature_count(), 0);
    }
    Ok(())
}

#[test]
fn null_datum_operations_preserve_coordinates_exactly() -> Result<()> {
    let transform =
        CoordTransform::new(&SpatialRef::from_epsg(4674)?, &SpatialRef::from_epsg(4326)?)?;
    let mut x = [-52.4937196, -52.4907294, -52.490430599999996];
    let mut y = [-28.937041400000002, -28.93534589999999, -28.9354654];
    let original = (x, y);
    transform.transform_coords(&mut x, &mut y, &mut [])?;
    assert_eq!((x, y), original);
    let shifted =
        CoordTransform::new(&SpatialRef::from_epsg(4230)?, &SpatialRef::from_epsg(4326)?)?;
    let mut x = [10.];
    let mut y = [45.];
    shifted.transform_coords(&mut x, &mut y, &mut [])?;
    assert!((x[0] - 9.99897347903267).abs() < 1e-10);
    assert!((y[0] - 44.9990669286146).abs() < 1e-10);
    Ok(())
}

#[test]
fn direct_double_windows_match_stored_sample_conversions() -> Result<()> {
    use spatial::raster::Buffer;
    let temp = tempfile::tempdir()?;
    macro_rules! check {
        ($t:ty) => {{
            let path = temp.path().join(concat!(stringify!($t), ".tif"));
            let mut source = DriverManager::get_driver_by_name("GTiff")?
                .create_with_band_type::<$t, _>(&path, 24, 19, 1)?;
            let values: Vec<$t> = (0..24 * 19).map(|i| (i as f64 / 3.1) as $t).collect();
            source
                .rasterband(1)?
                .write((0, 0), (24, 19), &mut Buffer::new((24, 19), values))?;
            source.flush_cache()?;
            drop(source);
            let source = Dataset::open(&path)?;
            let band = source.rasterband(1)?;
            let typed = band.read_as::<$t>((3, 2), (16, 17), (16, 17), None)?;
            let doubles = band.read_as::<f64>((3, 2), (16, 17), (16, 17), None)?;
            assert_eq!(
                doubles.data(),
                &typed.data().iter().map(|&v| v as f64).collect::<Vec<_>>()
            );
        }};
    }
    check!(u8);
    check!(i8);
    check!(u16);
    check!(i16);
    check!(u32);
    check!(i32);
    check!(u64);
    check!(i64);
    check!(f32);
    check!(f64);
    Ok(())
}

#[test]
fn nodata_masks_compare_in_the_stored_type() -> Result<()> {
    use spatial::raster::Buffer;
    let temp = tempfile::tempdir()?;
    for nodata in [0.1, 1e39, f64::NAN, f64::INFINITY] {
        let path = temp.path().join(format!("nodata-{nodata}.tif"));
        let mut source = DriverManager::get_driver_by_name("GTiff")?
            .create_with_band_type::<f32, _>(&path, 4, 1, 1)?;
        let values = vec![
            0.1f32,
            f32::from_bits(0.1f32.to_bits() + 1),
            f32::NAN,
            f32::INFINITY,
        ];
        source.rasterband(1)?.set_no_data_value(Some(nodata))?;
        source
            .rasterband(1)?
            .write((0, 0), (4, 1), &mut Buffer::new((4, 1), values))?;
        source.flush_cache()?;
        drop(source);
        let source = Dataset::open(&path)?;
        let band = source.rasterband(1)?;
        let mask = band
            .open_mask_band()?
            .read_as::<u8>((0, 0), (4, 1), (4, 1), None)?;
        let expected = if nodata == 0.1 {
            vec![0, 0, 255, 255]
        } else if nodata.is_nan() {
            vec![255, 255, 0, 255]
        } else if nodata.is_infinite() || nodata > f32::MAX as f64 {
            vec![255, 255, 255, 0]
        } else {
            vec![255; 4]
        };
        assert_eq!(mask.data(), &expected, "nodata {nodata}");
        let doubles = band.read_as::<f64>((0, 0), (4, 1), (4, 1), None)?;
        assert_eq!(
            terrio::converted_nodata_mask(
                doubles.data(),
                terrio::DataType::F32,
                band.no_data_value().unwrap()
            )?
            .unwrap_or_else(|| vec![255; 4]),
            expected
        );
    }
    Ok(())
}

#[test]
fn exact_integer_tiff_nodata_does_not_mask_adjacent_large_values() -> Result<()> {
    use std::io::Cursor;
    use tiff::{
        encoder::{TiffEncoder, colortype},
        tags::Tag,
    };
    let temp = tempfile::tempdir()?;
    let mut files = Vec::new();
    let mut bytes = Cursor::new(Vec::new());
    {
        let mut encoder = TiffEncoder::new(&mut bytes)?;
        let mut image = encoder.new_image::<colortype::Gray64>(2, 1)?;
        image
            .encoder()
            .write_tag(Tag::Unknown(42113), "18446744073709551614")?;
        image.write_data(&[u64::MAX - 1, u64::MAX])?;
    }
    files.push(bytes.into_inner());
    for nodata in [9_007_199_254_740_993i64, -9_007_199_254_740_993] {
        let mut bytes = Cursor::new(Vec::new());
        {
            let mut encoder = TiffEncoder::new(&mut bytes)?;
            let mut image = encoder.new_image::<colortype::GrayI64>(2, 1)?;
            image
                .encoder()
                .write_tag(Tag::Unknown(42113), nodata.to_string().as_str())?;
            image.write_data(&[nodata, nodata - 1])?;
        }
        files.push(bytes.into_inner());
    }
    for (i, bytes) in files.into_iter().enumerate() {
        let path = temp.path().join(format!("integer-{i}.tif"));
        std::fs::write(&path, bytes)?;
        let source = Dataset::open(&path)?;
        let mask =
            source
                .rasterband(1)?
                .open_mask_band()?
                .read_as::<u8>((0, 0), (2, 1), (2, 1), None)?;
        assert_eq!(mask.data(), &[0, 255]);
    }
    Ok(())
}

#[test]
fn tiled_staging_preserves_overlapping_windows_and_edge_padding() -> Result<()> {
    use spatial::raster::{Buffer, RasterCreationOptions};
    let temp = tempfile::tempdir()?;
    let mut source = DriverManager::get_driver_by_name("GTiff")?
        .create_with_band_type_with_options::<i32, _>(
            temp.path().join("staging.tif"),
            1031,
            519,
            2,
            &RasterCreationOptions::from_iter([
                "TILED=YES",
                "BLOCKXSIZE=512",
                "BLOCKYSIZE=512",
                "SPARSE_OK=YES",
            ]),
        )?;
    let mut expected = vec![vec![0i32; 1031 * 519]; 2];
    for (band, x, y, w, h, value) in [
        (1, 507, 509, 23, 10, 7),
        (2, 0, 0, 1031, 519, -3),
        (1, 511, 511, 520, 8, 19),
        (2, 1020, 510, 11, 9, 42),
        (1, 0, 0, 512, 512, 0),
        (2, 0, 0, 1031, 519, 0),
        (2, 510, 510, 521, 9, -11),
    ] {
        source.rasterband(band)?.write(
            (x, y),
            (w, h),
            &mut Buffer::new((w, h), vec![value; w * h]),
        )?;
        for row in y as usize..y as usize + h {
            expected[band - 1][row * 1031 + x as usize..row * 1031 + x as usize + w].fill(value);
        }
    }
    let mut mask = source.rasterband(1)?;
    mask.create_mask_band(true)?;
    mask.open_mask_band()?.write(
        (510, 510),
        (521, 9),
        &mut Buffer::new((521, 9), vec![255u8; 521 * 9]),
    )?;
    let output = temp.path().join("encoded.tif");
    source.create_copy(
        &DriverManager::get_driver_by_name("GTiff")?,
        &output,
        &RasterCreationOptions::default(),
    )?;
    for dataset in [&source, &Dataset::open(output)?] {
        for band in 1..=2 {
            let values =
                dataset
                    .rasterband(band)?
                    .read_as::<i32>((0, 0), (1031, 519), (1031, 519), None)?;
            assert_eq!(values.data(), &expected[band - 1]);
        }
        let mask = dataset.rasterband(1)?.open_mask_band()?.read_as::<u8>(
            (508, 508),
            (523, 11),
            (523, 11),
            None,
        )?;
        for y in 0..11 {
            for x in 0..523 {
                assert_eq!(
                    mask.data()[y * 523 + x],
                    if x >= 2 && y >= 2 { 255 } else { 0 }
                );
            }
        }
    }
    source.flush_cache()?;
    Ok(())
}

#[test]
fn rasterization_matches_native_pixel_ties_holes_and_clipped_stripes() -> Result<()> {
    let reference: serde_json::Value =
        serde_json::from_str(include_str!("regression/rasterize/pixel_ties.json"))?;
    for (case, fixture) in reference["cases"].as_array().unwrap().iter().enumerate() {
        let geometries: Vec<_> = fixture["wkt"]
            .as_array()
            .unwrap()
            .iter()
            .map(|wkt| Geometry::from_wkt(wkt.as_str().unwrap()))
            .collect::<Result<_>>()?;
        let geometries: Vec<_> = geometries.iter().collect();
        let expected: Vec<u8> = fixture["rows"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|row| row.as_str().unwrap().bytes().map(|b| b - b'0'))
            .collect();
        let touched = fixture["touched"].as_bool().unwrap();
        let add = fixture["add"].as_bool().unwrap();
        let full = spatial::raster::burn_geometries::<u8>(
            &geometries,
            &[1., 2.],
            [0., 1., 0., 8., 0., -1.],
            8,
            8,
            touched,
            add,
        )?;
        assert_eq!(full, expected, "native case {case}");
        let mut stripes = Vec::new();
        for (row, height) in [(0, 3), (3, 3), (6, 2)] {
            stripes.extend(spatial::raster::burn_geometries::<u8>(
                &geometries,
                &[1., 2.],
                [0., 1., 0., 8. - row as f64, 0., -1.],
                8,
                height,
                touched,
                add,
            )?);
        }
        let expected: Vec<u8> = fixture["stripe_rows"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|row| row.as_str().unwrap().bytes().map(|b| b - b'0'))
            .collect();
        assert_eq!(stripes, expected, "clipped native case {case}");
    }
    Ok(())
}

#[test]
fn north_up_transforms_preserve_original_origin_bits() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let transform = [
        -54.5505549542716,
        0.00026949458523585647,
        0.,
        -28.13792964447578,
        0.,
        -0.00026949458523585647,
    ];
    let mut source = DriverManager::get_driver_by_name("GTiff")?.create_with_band_type::<f32, _>(
        temp.path().join("origin.tif"),
        2,
        9905,
        1,
    )?;
    source.set_geo_transform(&transform)?;
    source.set_spatial_ref(&SpatialRef::from_epsg(4326)?)?;
    assert_eq!(source.geo_transform()?, transform);
    source.flush_cache()?;
    let reopened = Dataset::open(temp.path().join("origin.tif"))?;
    assert_eq!(reopened.geo_transform()?, transform);
    Ok(())
}
