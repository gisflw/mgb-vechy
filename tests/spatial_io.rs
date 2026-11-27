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
    let path = temp.path().join("empty.fgb");
    let mut dataset = DriverManager::get_driver_by_name("FlatGeobuf")?.create_vector_only(&path)?;
    dataset.create_layer(LayerOptions {
        name: "empty",
        srs: Some(&SpatialRef::from_epsg(4326)?),
        ty: 2,
        options: Some(&["SPATIAL_INDEX=NO"]),
    })?;
    dataset.flush_cache()?;
    assert_eq!(Dataset::open(path)?.layer(0)?.feature_count(), 0);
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
