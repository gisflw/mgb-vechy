//! Explicit vector schemas and bounded, random-access FlatGeobuf records.
use super::{
    crs::{CoordTransform, SpatialRef},
    geometry::to_geo,
};
use anyhow::{Context, Result, bail, ensure};
use flatgeobuf::{ColumnType, GeometryType as FgbType};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, SeekFrom},
    marker::PhantomData,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use wbvector::Geometry as WGeometry;

#[allow(non_snake_case, non_upper_case_globals)]
pub mod OGRFieldType {
    pub const OFTInteger: u32 = 0;
    pub const OFTReal: u32 = 2;
    pub const OFTString: u32 = 4;
    pub const OFTInteger64: u32 = 12;
    pub const OFTBinary: u32 = 8;
    pub const OFTDate: u32 = 9;
    pub const OFTTime: u32 = 10;
    pub const OFTDateTime: u32 = 11;
}
#[allow(non_snake_case, non_upper_case_globals)]
pub mod OGRwkbGeometryType {
    pub const wkbUnknown: u32 = 0;
    pub const wkbPoint: u32 = 1;
    pub const wkbLineString: u32 = 2;
    pub const wkbPolygon: u32 = 3;
    pub const wkbMultiPoint: u32 = 4;
    pub const wkbMultiLineString: u32 = 5;
    pub const wkbMultiPolygon: u32 = 6;
    pub const wkbGeometryCollection: u32 = 7;
}
#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    Integer(i32),
    Integer64(i64),
    Real(f64),
    Text(String),
    Temporal(String),
    RealList(Vec<f64>),
    Binary(Vec<u8>),
}
#[derive(Clone, Debug)]
pub struct FieldDefn {
    name: String,
    ty: u32,
    subtype: u32,
    width: i32,
    precision: i32,
    nullable: bool,
}
impl FieldDefn {
    pub fn new(name: &str, ty: u32) -> Result<Self> {
        Ok(Self {
            name: name.into(),
            ty,
            subtype: 0,
            width: 0,
            precision: 0,
            nullable: true,
        })
    }
    pub fn name(&self) -> String {
        self.name.clone()
    }
    pub fn field_type(&self) -> u32 {
        self.ty
    }
    pub fn subtype(&self) -> u32 {
        self.subtype
    }
    pub fn width(&self) -> i32 {
        self.width
    }
    pub fn precision(&self) -> i32 {
        self.precision
    }
    pub fn is_nullable(&self) -> bool {
        self.nullable
    }
    pub fn set_width(&mut self, n: i32) {
        self.width = n;
    }
    pub fn set_precision(&mut self, n: i32) {
        self.precision = n;
    }
    pub fn set_nullable(&mut self, n: bool) {
        self.nullable = n;
    }
    pub fn set_subtype(&mut self, n: u32) {
        self.subtype = n;
    }
    pub fn add_to_layer(&self, layer: &Layer<'_>) -> Result<()> {
        layer.state.lock().unwrap().schema.fields.push(self.clone());
        Ok(())
    }
}
#[derive(Clone, Debug, Default)]
pub struct Defn {
    fields: Vec<FieldDefn>,
    ty: u32,
}
impl Defn {
    pub fn fields(&self) -> std::vec::IntoIter<FieldDefn> {
        self.fields.clone().into_iter()
    }
    pub fn field_index(&self, name: &str) -> Result<usize> {
        self.fields
            .iter()
            .position(|f| f.name == name)
            .context("Missing field")
    }
    pub fn geometry_type(&self) -> u32 {
        self.ty
    }
    pub fn geom_fields(&self) -> std::vec::IntoIter<GeomDef> {
        vec![GeomDef { ty: self.ty }].into_iter()
    }
}
pub struct GeomDef {
    ty: u32,
}
impl GeomDef {
    pub fn name(&self) -> String {
        String::new()
    }
    pub fn field_type(&self) -> u32 {
        self.ty
    }
}
#[derive(Clone, Debug)]
pub struct Geometry(pub WGeometry);
#[derive(Clone, Copy, Debug)]
#[allow(non_snake_case)]
pub struct Envelope {
    pub MinX: f64,
    pub MinY: f64,
    pub MaxX: f64,
    pub MaxY: f64,
}
impl Geometry {
    pub fn from_wkb(bytes: &[u8]) -> Result<Self> {
        Ok(Self(WGeometry::from_wkb(bytes)?))
    }
    pub fn from_wkt(text: &str) -> Result<Self> {
        Ok(Self(super::codec::from_wkt(text)?))
    }
    pub fn wkb(&self) -> Result<Vec<u8>> {
        Ok(super::codec::to_wkb(&self.0))
    }
    pub fn wkb_size(&self) -> usize {
        super::codec::size(&self.0)
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn envelope(&self) -> Envelope {
        let b = self.0.bbox().unwrap_or(wbvector::BBox::new(0., 0., 0., 0.));
        Envelope {
            MinX: b.min_x,
            MinY: b.min_y,
            MaxX: b.max_x,
            MaxY: b.max_y,
        }
    }
    pub fn geometry_count(&self) -> usize {
        match &self.0 {
            WGeometry::Polygon { interiors, .. } => 1 + interiors.len(),
            WGeometry::MultiPolygon(p) => p.len(),
            WGeometry::MultiLineString(p) => p.len(),
            WGeometry::GeometryCollection(p) => p.len(),
            _ => 0,
        }
    }
    pub fn get_geometry(&self, i: usize) -> Self {
        Self(match &self.0 {
            WGeometry::Polygon {
                exterior,
                interiors,
            } => WGeometry::LineString(if i == 0 {
                exterior.0.clone()
            } else {
                interiors[i - 1].0.clone()
            }),
            WGeometry::MultiPolygon(p) => WGeometry::Polygon {
                exterior: p[i].0.clone(),
                interiors: p[i].1.clone(),
            },
            WGeometry::MultiLineString(p) => WGeometry::LineString(p[i].clone()),
            WGeometry::GeometryCollection(p) => p[i].clone(),
            _ => self.0.clone(),
        })
    }
    pub fn point_count(&self) -> usize {
        match &self.0 {
            WGeometry::Point(_) => 1,
            WGeometry::LineString(p) => p.len(),
            _ => 0,
        }
    }
    pub fn get_point(&self, i: i32) -> (f64, f64, f64) {
        let p = match &self.0 {
            WGeometry::Point(p) => p,
            WGeometry::LineString(p) => &p[i as usize],
            _ => unreachable!("point access requires point or line"),
        };
        (p.x, p.y, p.z.unwrap_or(0.))
    }
    pub fn transform(&self, t: &CoordTransform) -> Result<Self> {
        let mut g = self.0.clone();
        if !t.is_identity() {
            transform_geometry(&mut g, t)?;
        }
        Ok(Self(g))
    }
    pub fn length(&self) -> f64 {
        super::geometry::Geometry(to_geo(&self.0))
            .length()
            .unwrap_or(0.)
    }
    pub fn area(&self) -> f64 {
        use geo::Area;
        to_geo(&self.0).unsigned_area()
    }
    pub fn geometry_type(&self) -> u32 {
        self.0.geom_type().wkb_type()
    }
    pub fn is_valid(&self) -> bool {
        super::geometry::Geometry(to_geo(&self.0))
            .is_valid()
            .unwrap_or(false)
    }
}
fn transform_geometry(g: &mut WGeometry, t: &CoordTransform) -> Result<()> {
    let coords = |cs: &mut [wbvector::Coord]| -> Result<()> {
        for p in cs {
            let mut x = [p.x];
            let mut y = [p.y];
            t.transform_coords(&mut x, &mut y, &mut [])?;
            p.x = x[0];
            p.y = y[0];
        }
        Ok(())
    };
    match g {
        WGeometry::Point(p) => coords(std::slice::from_mut(p))?,
        WGeometry::LineString(p) | WGeometry::MultiPoint(p) => coords(p)?,
        WGeometry::Polygon {
            exterior,
            interiors,
        } => {
            coords(&mut exterior.0)?;
            for h in interiors {
                coords(&mut h.0)?;
            }
        }
        WGeometry::MultiLineString(ls) => {
            for l in ls {
                coords(l)?;
            }
        }
        WGeometry::MultiPolygon(ps) => {
            for (r, hs) in ps {
                coords(&mut r.0)?;
                for h in hs {
                    coords(&mut h.0)?;
                }
            }
        }
        WGeometry::GeometryCollection(gs) => {
            for g in gs {
                transform_geometry(g, t)?;
            }
        }
    }
    Ok(())
}
#[derive(Clone, Debug)]
pub struct Feature<'a> {
    fid: Option<u64>,
    values: Vec<Option<FieldValue>>,
    geometry: Option<Geometry>,
    error: Option<String>,
    _owner: PhantomData<&'a ()>,
}
impl Feature<'_> {
    pub fn new(defn: Defn) -> Result<Self> {
        Ok(Self {
            fid: None,
            values: vec![None; defn.fields.len()],
            geometry: None,
            error: None,
            _owner: PhantomData,
        })
    }
    pub fn fid(&self) -> Option<u64> {
        self.fid
    }
    pub fn field_count(&self) -> usize {
        self.values.len()
    }
    pub fn geometry(&self) -> Option<&Geometry> {
        self.geometry.as_ref()
    }
    pub fn field(&self, i: usize) -> Result<Option<FieldValue>> {
        if let Some(e) = &self.error {
            bail!("{e}");
        }
        self.values.get(i).cloned().context("Invalid field index")
    }
    pub fn field_as_integer64(&self, i: usize) -> Result<Option<i64>> {
        self.field(i)?
            .map(|v| match v {
                FieldValue::Integer(v) => Ok(v as i64),
                FieldValue::Integer64(v) => Ok(v),
                FieldValue::Real(v) => Ok(v as i64),
                FieldValue::Text(v) => Ok(v.parse()?),
                _ => bail!("Non-integer field"),
            })
            .transpose()
    }
    pub fn field_as_integer(&self, i: usize) -> Result<Option<i32>> {
        self.field_as_integer64(i)?
            .map(|v| Ok(v.try_into()?))
            .transpose()
    }
    pub fn field_as_double(&self, i: usize) -> Result<Option<f64>> {
        self.field(i)?
            .map(|v| match v {
                FieldValue::Integer(v) => Ok(v as f64),
                FieldValue::Integer64(v) => Ok(v as f64),
                FieldValue::Real(v) => Ok(v),
                FieldValue::Text(v) => Ok(v.parse()?),
                _ => bail!("Non-numeric field"),
            })
            .transpose()
    }
    pub fn field_as_string(&self, i: usize) -> Result<Option<String>> {
        Ok(self.field(i)?.map(|v| match v {
            FieldValue::Text(v) => v,
            FieldValue::Integer(v) => v.to_string(),
            FieldValue::Integer64(v) => v.to_string(),
            FieldValue::Real(v) => v.to_string(),
            _ => String::new(),
        }))
    }
    pub fn set_field(&mut self, i: usize, v: &FieldValue) -> Result<()> {
        *self.values.get_mut(i).context("Invalid field index")? = Some(v.clone());
        Ok(())
    }
    pub fn set_field_integer(&mut self, i: usize, v: i32) -> Result<()> {
        self.set_field(i, &FieldValue::Integer(v))
    }
    pub fn set_field_integer64(&mut self, i: usize, v: i64) -> Result<()> {
        self.set_field(i, &FieldValue::Integer64(v))
    }
    pub fn set_field_double(&mut self, i: usize, v: f64) -> Result<()> {
        self.set_field(i, &FieldValue::Real(v))
    }
    pub fn set_field_string(&mut self, i: usize, v: &str) -> Result<()> {
        self.set_field(i, &FieldValue::Text(v.into()))
    }
    pub fn set_field_null(&mut self, i: usize) -> Result<()> {
        *self.values.get_mut(i).context("Invalid field index")? = None;
        Ok(())
    }
    pub fn set_geometry(&mut self, g: Geometry) -> Result<()> {
        self.geometry = Some(g);
        Ok(())
    }
    pub fn create(&self, layer: &Layer<'_>) -> Result<()> {
        layer.state.lock().unwrap().append(self)
    }
}
#[derive(Clone, Copy)]
pub enum LayerCaps {
    OLCRandomRead,
    OLCFastSpatialFilter,
}
#[derive(Default)]
pub struct LayerOptions<'a> {
    pub name: &'a str,
    pub srs: Option<&'a SpatialRef>,
    pub ty: u32,
    pub options: Option<&'a [&'a str]>,
}
struct FileSource {
    file: File,
    offsets: Vec<u64>,
    header: Vec<u8>,
}
enum Source {
    Fgb(FileSource),
    Gpkg {
        reader: Box<terrio::stream::GpkgRandomReader>,
        locators: Vec<terrio::stream::GpkgLocator>,
    },
}
impl Source {
    fn len(&self) -> usize {
        match self {
            Self::Fgb(s) => s.offsets.len(),
            Self::Gpkg { locators, .. } => locators.len(),
        }
    }
}
struct LayerState {
    schema: Defn,
    crs: Option<SpatialRef>,
    name: String,
    indexed: bool,
    path: PathBuf,
    source: Option<Source>,
    writer: Option<flatgeobuf::FgbWriter<'static>>,
    finished: bool,
    rows: Vec<Feature<'static>>,
}
impl LayerState {
    fn read(&mut self, i: usize, ignore_geometry: bool) -> Result<Feature<'static>> {
        let Some(source) = &mut self.source else {
            return self.rows.get(i).cloned().context("Feature missing");
        };
        if let Source::Gpkg { reader, locators } = source {
            let loc = *locators.get(i).context("Feature missing")?;
            let f = terrio::with_serial(|| reader.feature(loc, !ignore_geometry))?
                .context("Feature missing")?;
            return Ok(wb_feature(f, &self.schema, i as u64, ignore_geometry));
        }
        let Source::Fgb(source) = source else {
            unreachable!()
        };
        let offset = *source.offsets.get(i).context("Feature missing")?;
        source.file.seek(SeekFrom::Start(offset))?;
        let mut size = [0; 4];
        source.file.read_exact(&mut size)?;
        let size = u32::from_le_bytes(size) as usize;
        let mut bytes = vec![0; size + 4];
        bytes[..4].copy_from_slice(&(size as u32).to_le_bytes());
        source.file.read_exact(&mut bytes[4..])?;
        let f = flatgeobuf::size_prefixed_root_as_feature(&bytes)?;
        let header = flatgeobuf::size_prefixed_root_as_header(&source.header)?;
        let values = read_properties(
            f.properties().map(|p| p.bytes()).unwrap_or(&[]),
            header.columns(),
            &self.schema,
        )?;
        let geometry = if ignore_geometry {
            None
        } else {
            f.geometry()
                .map(|g| decode_geometry(g, header.geometry_type()))
                .transpose()?
                .map(Geometry)
        };
        Ok(Feature {
            fid: Some(i as u64),
            values,
            geometry,
            error: None,
            _owner: PhantomData,
        })
    }
    fn append(&mut self, feature: &Feature<'_>) -> Result<()> {
        ensure!(self.source.is_none(), "Vector is read only");
        self.finished = false;
        if self.path.as_os_str().is_empty()
            || self
                .path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("gpkg"))
        {
            self.rows.push(Feature {
                fid: Some(self.rows.len() as u64),
                values: feature.values.clone(),
                geometry: feature.geometry.clone(),
                error: None,
                _owner: PhantomData,
            });
            return Ok(());
        }
        self.init_writer()?;
        self.writer.as_mut().unwrap().add_feature(Record {
            feature,
            schema: &self.schema,
        })?;
        Ok(())
    }
    fn init_writer(&mut self) -> Result<()> {
        if self.writer.is_none() {
            let wkt = self.crs.as_ref().map(SpatialRef::to_wkt).transpose()?;
            let code = self
                .crs
                .as_ref()
                .and_then(|s| s.0.authority())
                .map_or(0, |(_, c)| c as i32);
            let mut writer = flatgeobuf::FgbWriter::create_with_options_in(
                &self.name,
                FgbType((self.schema.ty % 1000) as u8),
                flatgeobuf::FgbWriterOptions {
                    write_index: self.indexed,
                    has_z: matches!(self.schema.ty / 1000, 1 | 3),
                    has_m: matches!(self.schema.ty / 1000, 2 | 3),
                    promote_to_multi: false,
                    detect_type: false,
                    crs: flatgeobuf::FgbCrs {
                        code,
                        wkt: wkt.as_deref(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                Some(
                    self.path
                        .parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .unwrap_or(Path::new(".")),
                ),
            )?;
            for f in &self.schema.fields {
                let ty = if f.subtype == 1 {
                    ColumnType::Bool
                } else if f.subtype == 2 {
                    ColumnType::Short
                } else if f.subtype == 3 {
                    ColumnType::Float
                } else if f.subtype == 4 {
                    ColumnType::Json
                } else {
                    match f.ty {
                        0 => ColumnType::Int,
                        12 => ColumnType::Long,
                        2 => ColumnType::Double,
                        8 => ColumnType::Binary,
                        9..=11 => ColumnType::DateTime,
                        _ => ColumnType::String,
                    }
                };
                writer.add_column(&f.name, ty, |_, col| {
                    col.width = f.width;
                    col.precision = f.precision;
                    col.nullable = f.nullable;
                });
            }
            self.writer = Some(writer);
        }
        Ok(())
    }
    fn finish(&mut self) -> Result<()> {
        if self.source.is_some() || self.finished {
            return Ok(());
        }
        if self.path.as_os_str().is_empty() {
            return Ok(());
        }
        self.init_writer()?;
        if let Some(writer) = self.writer.take() {
            writer.write(BufWriter::new(File::create(&self.path)?))?;
        }
        self.finished = true;
        Ok(())
    }
}
struct Record<'a, 'b> {
    feature: &'a Feature<'b>,
    schema: &'a Defn,
}
impl geozero::GeozeroDatasource for Record<'_, '_> {
    fn process<P: geozero::FeatureProcessor>(&mut self, p: &mut P) -> geozero::error::Result<()> {
        p.feature_begin(0)?;
        p.properties_begin()?;
        for (i, v) in self.feature.values.iter().enumerate() {
            if let Some(v) = v {
                let cv = match v {
                    FieldValue::Integer(v) if self.schema.fields[i].subtype == 1 => {
                        geozero::ColumnValue::Bool(*v != 0)
                    }
                    FieldValue::Integer(v) if self.schema.fields[i].subtype == 2 => {
                        geozero::ColumnValue::Short(*v as i16)
                    }
                    FieldValue::Integer(v) => geozero::ColumnValue::Int(*v),
                    FieldValue::Integer64(v) => geozero::ColumnValue::Long(*v),
                    FieldValue::Real(v) if self.schema.fields[i].subtype == 3 => {
                        geozero::ColumnValue::Float(*v as f32)
                    }
                    FieldValue::Real(v) => geozero::ColumnValue::Double(*v),
                    FieldValue::Text(v) if self.schema.fields[i].subtype == 4 => {
                        geozero::ColumnValue::Json(v)
                    }
                    FieldValue::Text(v) => geozero::ColumnValue::String(v),
                    FieldValue::Temporal(v) => geozero::ColumnValue::DateTime(v),
                    FieldValue::Binary(v) => geozero::ColumnValue::Binary(v),
                    _ => {
                        return Err(geozero::error::GeozeroError::Property(
                            "Unsupported property".into(),
                        ));
                    }
                };
                p.property(i, &self.schema.fields[i].name, &cv)?;
            }
        }
        p.properties_end()?;
        if let Some(g) = &self.feature.geometry {
            p.geometry_begin()?;
            super::codec::process(&g.0, p, 0)?;
            p.geometry_end()?;
        }
        p.feature_end(0)
    }
}
#[derive(Clone)]
pub struct Layer<'a> {
    state: Arc<Mutex<LayerState>>,
    filter: Option<[f64; 4]>,
    ignore_geometry: bool,
    _owner: PhantomData<&'a ()>,
}
impl Layer<'_> {
    pub fn defn(&self) -> Defn {
        self.state.lock().unwrap().schema.clone()
    }
    pub fn name(&self) -> String {
        self.state.lock().unwrap().name.clone()
    }
    pub fn spatial_ref(&self) -> Option<SpatialRef> {
        self.state.lock().unwrap().crs.clone()
    }
    pub fn feature_count(&self) -> u64 {
        let s = self.state.lock().unwrap();
        s.source.as_ref().map_or(s.rows.len(), |s| s.len()) as u64
    }
    pub fn has_capability(&self, cap: LayerCaps) -> bool {
        match cap {
            LayerCaps::OLCRandomRead => true,
            LayerCaps::OLCFastSpatialFilter => self.state.lock().unwrap().indexed,
        }
    }
    pub fn feature(&self, fid: u64) -> Option<Feature<'static>> {
        let mut s = self.state.lock().unwrap();
        let i = usize::try_from(fid).ok()?;
        if i >= s.source.as_ref().map_or(s.rows.len(), Source::len) {
            return None;
        }
        Some(s.read(i, false).unwrap_or_else(|e| Feature {
            fid: Some(fid),
            values: vec![],
            geometry: None,
            error: Some(e.to_string()),
            _owner: PhantomData,
        }))
    }
    pub fn features(&mut self) -> Features {
        Features {
            layer: Layer {
                state: self.state.clone(),
                filter: self.filter,
                ignore_geometry: self.ignore_geometry,
                _owner: PhantomData,
            },
            next: 0,
            total: self.feature_count() as usize,
        }
    }
    pub fn set_spatial_filter_rect(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.filter = Some([x0, y0, x1, y1]);
    }
    pub fn clear_spatial_filter(&mut self) {
        self.filter = None;
    }
    pub fn set_ignored_geometry(&mut self, ignore: bool) {
        self.ignore_geometry = ignore;
    }
}
pub struct Features {
    layer: Layer<'static>,
    next: usize,
    total: usize,
}
impl Iterator for Features {
    type Item = Feature<'static>;
    fn next(&mut self) -> Option<Self::Item> {
        while self.next < self.total {
            let fid = self.next;
            self.next += 1;
            let result = self
                .layer
                .state
                .lock()
                .unwrap()
                .read(fid, self.layer.ignore_geometry);
            let f = result.unwrap_or_else(|e| Feature {
                fid: Some(fid as u64),
                values: vec![],
                geometry: None,
                error: Some(e.to_string()),
                _owner: PhantomData,
            });
            if let Some(b) = self.layer.filter
                && let Some(g) = &f.geometry
            {
                let e = g.envelope();
                if e.MaxX < b[0] || e.MaxY < b[1] || e.MinX > b[2] || e.MinY > b[3] {
                    continue;
                }
            }
            return Some(f);
        }
        None
    }
}
#[derive(Clone)]
pub struct VectorDataset {
    layers: Arc<Mutex<Vec<Arc<Mutex<LayerState>>>>>,
    path: PathBuf,
}
impl VectorDataset {
    pub fn open(path: &Path) -> Result<Self> {
        ensure!(
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("fgb") || s.eq_ignore_ascii_case("gpkg")),
            "Supported vector formats are FlatGeobuf and GeoPackage"
        );
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("gpkg"))
        {
            return Self::open_gpkg(path);
        }
        let mut reader = BufReader::new(File::open(path)?);
        let mut magic = [0; 8];
        reader.read_exact(&mut magic)?;
        ensure!(&magic[..7] == b"fgb\x03fgb", "Invalid FlatGeobuf signature");
        let mut n = [0; 4];
        reader.read_exact(&mut n)?;
        let len = u32::from_le_bytes(n) as usize;
        ensure!(len <= 16 * 1024 * 1024, "Oversized FlatGeobuf header");
        let mut header = vec![0; len + 4];
        header[..4].copy_from_slice(&n);
        reader.read_exact(&mut header[4..])?;
        let h = flatgeobuf::size_prefixed_root_as_header(&header)?;
        let mut schema = Defn {
            fields: vec![],
            ty: h.geometry_type().0 as u32,
        };
        if h.has_z() {
            schema.ty += 1000;
        }
        if h.has_m() {
            schema.ty += 2000;
        }
        if let Some(cols) = h.columns() {
            for c in cols {
                let (ty, subtype) = match c.type_() {
                    ColumnType::Bool => (0, 1),
                    ColumnType::Byte | ColumnType::UByte | ColumnType::UShort | ColumnType::Int => {
                        (0, 0)
                    }
                    ColumnType::Short => (0, 2),
                    ColumnType::UInt | ColumnType::Long | ColumnType::ULong => (12, 0),
                    ColumnType::Float => (2, 3),
                    ColumnType::Double => (2, 0),
                    ColumnType::Json => (4, 4),
                    ColumnType::Binary => (8, 0),
                    ColumnType::DateTime => (11, 0),
                    _ => (4, 0),
                };
                schema.fields.push(FieldDefn {
                    name: c.name().into(),
                    ty,
                    subtype,
                    width: c.width(),
                    precision: c.precision(),
                    nullable: c.nullable(),
                });
            }
        }
        let crs = h
            .crs()
            .map(|c| {
                if let Some(wkt) = c.wkt().filter(|s| !s.is_empty()) {
                    SpatialRef::from_wkt(wkt)
                } else {
                    SpatialRef::from_epsg(c.code() as u32)
                }
            })
            .transpose()?;
        let name = h.name().unwrap_or("").to_owned();
        let indexed = h.index_node_size() > 0;
        let count = usize::try_from(h.features_count()).context("FlatGeobuf count overflow")?;
        let end = reader.get_ref().metadata()?.len();
        ensure!(
            h.index_node_size() != 1,
            "Invalid FlatGeobuf index node size"
        );
        ensure!(count as u64 <= end / 4, "Invalid FlatGeobuf feature count");
        let index_size = if indexed && count > 0 {
            flatgeobuf::packed_r_tree::PackedRTree::index_size(count, h.index_node_size())
        } else {
            0
        };
        let feature_start = 12 + len as u64 + index_size as u64;
        ensure!(feature_start <= end, "Truncated FlatGeobuf index");
        let mut offsets = Vec::with_capacity(count);
        if indexed && count > 0 {
            // Leaf offsets address physical records; read the packed index sequentially.
            let leaves = count.checked_mul(40).context("FlatGeobuf index overflow")?;
            reader.seek(SeekFrom::Start(
                feature_start
                    .checked_sub(leaves as u64)
                    .context("Invalid index size")?,
            ))?;
            let mut node = [0; 40];
            for _ in 0..count {
                reader.read_exact(&mut node)?;
                let relative = u64::from_le_bytes(node[32..].try_into()?);
                offsets.push(
                    feature_start
                        .checked_add(relative)
                        .context("Feature offset overflow")?,
                );
            }
            offsets.sort_unstable();
            ensure!(
                offsets.first() == Some(&feature_start)
                    && offsets.last().is_none_or(|&p| p < end)
                    && offsets.windows(2).all(|p| p[0] < p[1]),
                "Invalid FlatGeobuf leaf offsets"
            );
        } else {
            reader.seek(SeekFrom::Start(feature_start))?;
            let mut position = feature_start;
            while position < end {
                offsets.push(position);
                reader.read_exact(&mut n)?;
                let size = u32::from_le_bytes(n) as u64;
                position = position
                    .checked_add(4)
                    .and_then(|p| p.checked_add(size))
                    .context("Feature size overflow")?;
                ensure!(position <= end, "Truncated FlatGeobuf feature");
                reader.seek(SeekFrom::Current(size as i64))?;
            }
        }
        ensure!(
            count == 0 || count == offsets.len(),
            "FlatGeobuf feature count mismatch"
        );
        let state = LayerState {
            schema,
            crs,
            name,
            indexed,
            path: path.into(),
            source: Some(Source::Fgb(FileSource {
                file: reader.into_inner(),
                offsets,
                header,
            })),
            writer: None,
            finished: true,
            rows: vec![],
        };
        Ok(Self {
            layers: Arc::new(Mutex::new(vec![Arc::new(Mutex::new(state))])),
            path: path.into(),
        })
    }
    pub fn create(path: &Path) -> Self {
        Self {
            layers: Arc::new(Mutex::new(vec![])),
            path: path.into(),
        }
    }
    pub fn layer_count(&self) -> usize {
        self.layers.lock().unwrap().len()
    }
    pub fn layer(&self, index: usize) -> Result<Layer<'static>> {
        let state = self
            .layers
            .lock()
            .unwrap()
            .get(index)
            .cloned()
            .context("Layer missing")?;
        Ok(Layer {
            state,
            filter: None,
            ignore_geometry: false,
            _owner: PhantomData,
        })
    }
    pub fn layer_by_name(&self, name: &str) -> Result<Layer<'static>> {
        let states = self.layers.lock().unwrap();
        let state = states
            .iter()
            .find(|s| s.lock().unwrap().name == name)
            .cloned()
            .context("Layer missing")?;
        Ok(Layer {
            state,
            filter: None,
            ignore_geometry: false,
            _owner: PhantomData,
        })
    }
    pub fn create_layer(&self, opts: LayerOptions<'_>) -> Result<Layer<'static>> {
        let state = Arc::new(Mutex::new(LayerState {
            schema: Defn {
                fields: vec![],
                ty: opts.ty,
            },
            crs: opts.srs.cloned(),
            name: opts.name.into(),
            indexed: !opts
                .options
                .is_some_and(|o| o.contains(&"SPATIAL_INDEX=NO")),
            path: self.path.clone(),
            source: None,
            writer: None,
            finished: false,
            rows: vec![],
        }));
        self.layers.lock().unwrap().push(state.clone());
        Ok(Layer {
            state,
            filter: None,
            ignore_geometry: false,
            _owner: PhantomData,
        })
    }
    pub fn flush(&self) -> Result<()> {
        if self
            .path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("gpkg"))
        {
            return self.write_gpkg();
        }
        for s in self.layers.lock().unwrap().iter() {
            s.lock().unwrap().finish()?;
        }
        Ok(())
    }
    fn open_gpkg(path: &Path) -> Result<Self> {
        let name = path.to_str().context("GeoPackage path is not UTF-8")?;
        let names = terrio::with_serial(|| terrio::stream::GpkgRandomReader::layer_names(name))?;
        let mut states = Vec::new();
        for layer_name in names {
            let reader =
                terrio::with_serial(|| terrio::stream::GpkgRandomReader::open(name, &layer_name))?;
            let header = reader.layer();
            let mut fields = Vec::new();
            for (i, f) in header.schema.fields().iter().enumerate() {
                use terrio::ops::vector_schema::{OgrFieldSubType as S, OgrFieldType as T};
                let ty = reader.ogr_type(i);
                fields.push(FieldDefn {
                    name: f.name.clone(),
                    ty: match ty.field_type {
                        T::Integer => 0,
                        T::Integer64 => 12,
                        T::Real => 2,
                        T::Binary => 8,
                        T::Date => 9,
                        T::Time => 10,
                        T::DateTime => 11,
                        _ => 4,
                    },
                    subtype: match ty.subtype {
                        S::Boolean => 1,
                        S::Int16 => 2,
                        S::Float32 => 3,
                        S::Json => 4,
                        _ => 0,
                    },
                    width: if ty.field_type == T::Integer64 && f.width == 18 {
                        0
                    } else {
                        f.width as i32
                    },
                    precision: f.precision as i32,
                    nullable: f.nullable,
                });
            }
            let schema = Defn {
                fields,
                ty: reader.geometry_type(),
            };
            let reference = terrio::with_serial(|| terrio::crs::SpatialRef::from_layer(header));
            let crs = (!reference.is_unknown()).then_some(SpatialRef(reference));
            let mut cursor = reader.cursor();
            let mut locators = Vec::new();
            while let Some((loc, _)) = terrio::with_serial(|| reader.next(&mut cursor, false))? {
                locators.push(loc);
            }
            states.push(Arc::new(Mutex::new(LayerState {
                schema,
                crs,
                name: layer_name,
                indexed: false,
                path: path.into(),
                source: Some(Source::Gpkg {
                    reader: Box::new(reader),
                    locators,
                }),
                writer: None,
                finished: true,
                rows: vec![],
            })));
        }
        Ok(Self {
            layers: Arc::new(Mutex::new(states)),
            path: path.into(),
        })
    }
    fn write_gpkg(&self) -> Result<()> {
        let states = self.layers.lock().unwrap();
        if states.iter().all(|s| {
            let state = s.lock().unwrap();
            state.source.is_some() || state.finished
        }) {
            return Ok(());
        }
        let mut layers = Vec::new();
        for state in states.iter() {
            let state = state.lock().unwrap();
            let mut layer = wbvector::Layer::new(&state.name);
            layer.geom_type = Some(wb_geom_type(state.schema.ty));
            if let Some(crs) = &state.crs {
                layer.set_crs_wkt(Some(crs.to_wkt()?));
            }
            for f in &state.schema.fields {
                use terrio::ops::vector_schema::{
                    OgrFieldSubType as S, OgrFieldType as T, OgrType, field_def,
                };
                let ty = OgrType {
                    field_type: match f.ty {
                        0 => T::Integer,
                        12 => T::Integer64,
                        2 => T::Real,
                        8 => T::Binary,
                        9 => T::Date,
                        10 => T::Time,
                        11 => T::DateTime,
                        _ => T::String,
                    },
                    subtype: if f.subtype == 1 { S::Boolean } else { S::None },
                };
                let mut field = field_def(
                    &f.name,
                    ty,
                    f.width.max(0) as usize,
                    f.precision.max(0) as usize,
                );
                field.nullable = f.nullable;
                layer.schema.add_field(field);
            }
            for (i, f) in state.rows.iter().enumerate() {
                layer.features.push(wbvector::Feature {
                    fid: i as u64 + 1,
                    geometry: f.geometry.as_ref().map(|g| g.0.clone()),
                    attributes: f
                        .values
                        .iter()
                        .map(|v| match v {
                            Some(FieldValue::Integer(v)) => {
                                wbvector::FieldValue::Integer(*v as i64)
                            }
                            Some(FieldValue::Integer64(v)) => wbvector::FieldValue::Integer(*v),
                            Some(FieldValue::Real(v)) => wbvector::FieldValue::Float(*v),
                            Some(FieldValue::Text(v)) => wbvector::FieldValue::Text(v.clone()),
                            Some(FieldValue::Temporal(v)) => {
                                wbvector::FieldValue::DateTime(v.clone())
                            }
                            Some(FieldValue::Binary(v)) => wbvector::FieldValue::Blob(v.clone()),
                            _ => wbvector::FieldValue::Null,
                        })
                        .collect(),
                });
            }
            layers.push(layer);
        }
        terrio::with_serial(|| {
            terrio::write_vector(&layers, self.path.to_str().unwrap(), &Default::default())
        })?;
        for s in states.iter() {
            s.lock().unwrap().finished = true;
        }
        Ok(())
    }
}
fn read_properties(
    bytes: &[u8],
    columns: Option<flatbuffers::Vector<'_, flatbuffers::ForwardsUOffset<flatgeobuf::Column<'_>>>>,
    schema: &Defn,
) -> Result<Vec<Option<FieldValue>>> {
    let mut result = vec![None; schema.fields.len()];
    let mut pos = 0;
    while pos < bytes.len() {
        let i = u16::from_le_bytes(take::<2>(bytes, &mut pos)?) as usize;
        ensure!(i < result.len(), "Property index out of range");
        let columns = columns.context("Properties lack a schema")?;
        ensure!(i < columns.len(), "Property index out of range");
        let c = columns.get(i);
        let v = match c.type_() {
            ColumnType::Bool | ColumnType::UByte => {
                FieldValue::Integer(take::<1>(bytes, &mut pos)?[0] as i32)
            }
            ColumnType::Byte => FieldValue::Integer(take::<1>(bytes, &mut pos)?[0] as i8 as i32),
            ColumnType::Short => {
                FieldValue::Integer(i16::from_le_bytes(take(bytes, &mut pos)?) as i32)
            }
            ColumnType::UShort => {
                FieldValue::Integer(u16::from_le_bytes(take(bytes, &mut pos)?) as i32)
            }
            ColumnType::Int => FieldValue::Integer(i32::from_le_bytes(take(bytes, &mut pos)?)),
            ColumnType::UInt => {
                FieldValue::Integer64(u32::from_le_bytes(take(bytes, &mut pos)?) as i64)
            }
            ColumnType::Long => FieldValue::Integer64(i64::from_le_bytes(take(bytes, &mut pos)?)),
            ColumnType::ULong => {
                FieldValue::Integer64(u64::from_le_bytes(take(bytes, &mut pos)?).try_into()?)
            }
            ColumnType::Float => {
                FieldValue::Real(f32::from_le_bytes(take(bytes, &mut pos)?) as f64)
            }
            ColumnType::Double => FieldValue::Real(f64::from_le_bytes(take(bytes, &mut pos)?)),
            _ => {
                let n = u32::from_le_bytes(take(bytes, &mut pos)?) as usize;
                let data = bytes
                    .get(pos..pos.checked_add(n).context("Property length overflow")?)
                    .context("Truncated property")?;
                pos += n;
                if c.type_() == ColumnType::Binary {
                    FieldValue::Binary(data.to_vec())
                } else if c.type_() == ColumnType::DateTime {
                    FieldValue::Temporal(std::str::from_utf8(data)?.into())
                } else {
                    FieldValue::Text(std::str::from_utf8(data)?.into())
                }
            }
        };
        result[i] = Some(v);
    }
    Ok(result)
}
fn take<const N: usize>(b: &[u8], pos: &mut usize) -> Result<[u8; N]> {
    let r = b
        .get(*pos..pos.checked_add(N).context("Property offset overflow")?)
        .context("Truncated property")?
        .try_into()?;
    *pos += N;
    Ok(r)
}
fn decode_geometry(g: flatgeobuf::Geometry<'_>, ty: FgbType) -> Result<WGeometry> {
    use wbvector::{Coord, Ring};
    let ty = if ty == FgbType::Unknown {
        g.type_()
    } else {
        ty
    };
    let mut coords = Vec::new();
    if let Some(xy) = g.xy() {
        ensure!(xy.len() % 2 == 0, "Invalid geometry coordinates");
        ensure!(
            g.z().is_none_or(|a| a.len() == xy.len() / 2)
                && g.m().is_none_or(|a| a.len() == xy.len() / 2),
            "Invalid geometry dimensions"
        );
        for i in 0..xy.len() / 2 {
            coords.push(Coord {
                x: xy.get(i * 2),
                y: xy.get(i * 2 + 1),
                z: g.z().map(|a| a.get(i)),
                m: g.m().map(|a| a.get(i)),
            });
        }
    }
    let parts = || -> Result<Vec<Vec<Coord>>> {
        let mut out = Vec::new();
        let mut start = 0;
        if let Some(ends) = g.ends() {
            for end in ends {
                let end = end as usize;
                out.push(
                    coords
                        .get(start..end)
                        .context("Invalid geometry end")?
                        .to_vec(),
                );
                start = end;
            }
        }
        if start < coords.len() {
            out.push(coords[start..].to_vec());
        }
        Ok(out)
    };
    Ok(match ty {
        FgbType::Point => WGeometry::Point(coords.into_iter().next().context("Empty point")?),
        FgbType::LineString => WGeometry::LineString(coords),
        FgbType::MultiPoint => WGeometry::MultiPoint(coords),
        FgbType::Polygon => {
            if g.ends().is_none_or(|ends| ends.len() <= 1) {
                ensure!(
                    g.ends()
                        .is_none_or(|ends| ends.is_empty() || ends.get(0) as usize == coords.len()),
                    "Invalid geometry end"
                );
                return Ok(WGeometry::Polygon {
                    exterior: Ring(coords),
                    interiors: vec![],
                });
            }
            let mut rings = parts()?.into_iter();
            WGeometry::Polygon {
                exterior: Ring(rings.next().unwrap_or_default()),
                interiors: rings.map(Ring).collect(),
            }
        }
        FgbType::MultiLineString => WGeometry::MultiLineString(parts()?),
        FgbType::MultiPolygon => {
            let mut out = Vec::new();
            if let Some(ps) = g.parts() {
                for p in ps {
                    if let WGeometry::Polygon {
                        exterior,
                        interiors,
                    } = decode_geometry(p, FgbType::Polygon)?
                    {
                        out.push((exterior, interiors));
                    }
                }
            }
            WGeometry::MultiPolygon(out)
        }
        FgbType::GeometryCollection => WGeometry::GeometryCollection(
            g.parts()
                .map(|ps| {
                    ps.iter()
                        .map(|p| decode_geometry(p, FgbType::Unknown))
                        .collect()
                })
                .transpose()?
                .unwrap_or_default(),
        ),
        _ => bail!("Unsupported geometry type {ty:?}"),
    })
}

fn wb_geom_type(t: u32) -> wbvector::GeometryType {
    use wbvector::GeometryType as T;
    match t % 1000 {
        1 => T::Point,
        2 => T::LineString,
        3 => T::Polygon,
        4 => T::MultiPoint,
        5 => T::MultiLineString,
        6 => T::MultiPolygon,
        _ => T::GeometryCollection,
    }
}
fn wb_feature(f: wbvector::Feature, schema: &Defn, fid: u64, ignore: bool) -> Feature<'static> {
    let values = f
        .attributes
        .into_iter()
        .enumerate()
        .map(|(i, v)| match v {
            wbvector::FieldValue::Integer(v) if schema.fields[i].ty == 0 => {
                Some(FieldValue::Integer(v as i32))
            }
            wbvector::FieldValue::Integer(v) => Some(FieldValue::Integer64(v)),
            wbvector::FieldValue::Boolean(v) => Some(FieldValue::Integer(i32::from(v))),
            wbvector::FieldValue::Float(v) => Some(FieldValue::Real(v)),
            wbvector::FieldValue::Text(v) if matches!(schema.fields[i].ty, 9..=11) => {
                Some(FieldValue::Temporal(v))
            }
            wbvector::FieldValue::Text(v) => Some(FieldValue::Text(v)),
            wbvector::FieldValue::Date(v) | wbvector::FieldValue::DateTime(v) => {
                Some(FieldValue::Temporal(v))
            }
            wbvector::FieldValue::Blob(v) => Some(FieldValue::Binary(v)),
            wbvector::FieldValue::Null => None,
        })
        .collect();
    Feature {
        fid: Some(fid),
        values,
        geometry: if ignore {
            None
        } else {
            f.geometry.map(Geometry)
        },
        error: None,
        _owner: PhantomData,
    }
}
impl Drop for VectorDataset {
    fn drop(&mut self) {
        if Arc::strong_count(&self.layers) == 1 {
            let _ = self.flush();
        }
    }
}
