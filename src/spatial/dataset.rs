//! Concrete dataset owners shared by the scientific stages and fixture tools.
use super::{
    crs::SpatialRef,
    raster::{GdalType, Raster, RasterBand, RasterCreationOptions},
    vector::{Layer, LayerOptions, VectorDataset},
};
use anyhow::{Result, bail};
use std::path::Path;
pub enum Dataset {
    Raster(Raster),
    Vector(VectorDataset),
}
impl Dataset {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path = path.as_ref();
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("fgb") || s.eq_ignore_ascii_case("gpkg"))
        {
            Ok(Self::Vector(VectorDataset::open(path)?))
        } else {
            Ok(Self::Raster(Raster::open(path)?))
        }
    }
    pub fn open_ex<P: AsRef<Path>>(path: P, options: DatasetOptions<'_>) -> Result<Self> {
        let dataset = Self::open(path)?;
        if let Some(threads) = options
            .open_options
            .into_iter()
            .flatten()
            .find_map(|option| {
                option
                    .split_once('=')
                    .filter(|(key, _)| key.eq_ignore_ascii_case("NUM_THREADS"))
                    .map(|(_, value)| value)
            })
        {
            dataset.raster()?.set_decode_threads(threads.parse()?)?;
        }
        if options.open_flags.0 {
            dataset.raster()?.make_writable()?;
        }
        Ok(dataset)
    }
    fn raster(&self) -> Result<&Raster> {
        if let Self::Raster(r) = self {
            Ok(r)
        } else {
            bail!("Expected a raster dataset")
        }
    }
    fn vector(&self) -> Result<&VectorDataset> {
        if let Self::Vector(v) = self {
            Ok(v)
        } else {
            bail!("Expected a vector dataset")
        }
    }
    pub fn layer_count(&self) -> usize {
        self.vector().map_or(0, VectorDataset::layer_count)
    }
    pub fn layer(&self, i: usize) -> Result<Layer<'static>> {
        self.vector()?.layer(i)
    }
    pub fn layer_by_name(&self, n: &str) -> Result<Layer<'static>> {
        self.vector()?.layer_by_name(n)
    }
    pub fn create_layer(&mut self, o: LayerOptions<'_>) -> Result<Layer<'static>> {
        self.vector()?.create_layer(o)
    }
    pub fn raster_size(&self) -> (usize, usize) {
        self.raster().map_or((0, 0), Raster::raster_size)
    }
    pub fn raster_count(&self) -> usize {
        self.raster().map_or(0, Raster::raster_count)
    }
    pub fn rasterband(&self, i: usize) -> Result<RasterBand> {
        self.raster()?.rasterband(i)
    }
    pub fn geo_transform(&self) -> Result<[f64; 6]> {
        self.raster()?.geo_transform()
    }
    pub fn set_geo_transform(&mut self, t: &[f64; 6]) -> Result<()> {
        self.raster()?.set_geo_transform(t)
    }
    pub fn spatial_ref(&self) -> Result<SpatialRef> {
        self.raster()?.spatial_ref()
    }
    pub fn set_spatial_ref(&mut self, c: &SpatialRef) -> Result<()> {
        self.raster()?.set_spatial_ref(c)
    }
    pub fn set_projection(&mut self, text: &str) -> Result<()> {
        self.raster()?.set_projection(text)
    }
    pub fn flush_cache(&mut self) -> Result<()> {
        match self {
            Self::Raster(r) => r.flush(),
            Self::Vector(v) => v.flush(),
        }
    }
    pub fn driver(&self) -> Driver {
        Driver {
            name: match self {
                Self::Raster(_) => "GTiff",
                Self::Vector(_) => "FlatGeobuf",
            }
            .into(),
        }
    }
    pub fn create_copy<P: AsRef<Path>>(
        &self,
        driver: &Driver,
        path: P,
        options: &RasterCreationOptions,
    ) -> Result<Self> {
        let workers = options.workers();
        self.raster()?
            .encode(path.as_ref(), driver.name == "COG", options, workers)?;
        Self::open(path)
    }
    pub(crate) fn create_copy_in<P: AsRef<Path>>(
        &self,
        driver: &Driver,
        path: P,
        options: &RasterCreationOptions,
        context: &terrio::ExecutionContext,
    ) -> Result<Self> {
        self.raster()?
            .encode_in(path.as_ref(), driver.name == "COG", options, context)?;
        Self::open(path)
    }
    pub fn metadata_item(&self, k: &str, d: &str) -> Option<String> {
        self.raster().ok()?.metadata_item(k, d)
    }
    pub fn metadata_domain(&self, d: &str) -> Option<Vec<String>> {
        self.raster().ok()?.metadata_domain(d)
    }
    pub fn set_metadata_item(&mut self, k: &str, v: &str, d: &str) -> Result<()> {
        self.raster()?.set_metadata_item(k, v, d)
    }
}
pub trait Metadata {
    fn metadata_domain(&self, domain: &str) -> Option<Vec<String>>;
}
impl Metadata for Dataset {
    fn metadata_domain(&self, d: &str) -> Option<Vec<String>> {
        self.metadata_domain(d)
    }
}
impl Metadata for RasterBand {
    fn metadata_domain(&self, d: &str) -> Option<Vec<String>> {
        self.metadata_domain(d)
    }
}
#[derive(Default)]
pub struct DatasetOptions<'a> {
    pub open_flags: GdalOpenFlags,
    pub open_options: Option<&'a [&'a str]>,
    pub allowed_drivers: Option<&'a [&'a str]>,
    pub sibling_files: Option<&'a [&'a str]>,
}
#[derive(Default)]
pub struct GdalOpenFlags(bool);
impl GdalOpenFlags {
    pub const GDAL_OF_UPDATE: Self = Self(true);
}
pub struct DriverManager;
pub struct Driver {
    name: String,
}
impl DriverManager {
    pub fn get_driver_by_name(name: &str) -> Result<Driver> {
        match name {
            "Memory" | "MEM" | "GTiff" | "COG" | "FlatGeobuf" | "GPKG" => {
                Ok(Driver { name: name.into() })
            }
            _ => bail!("Unsupported driver {name}"),
        }
    }
}
impl Driver {
    pub fn short_name(&self) -> &str {
        &self.name
    }
    pub fn create_vector_only<P: AsRef<Path>>(&self, path: P) -> Result<Dataset> {
        Ok(Dataset::Vector(VectorDataset::create(path.as_ref())))
    }
    pub fn create_with_band_type<T: GdalType, P: AsRef<Path>>(
        &self,
        path: P,
        width: usize,
        height: usize,
        bands: usize,
    ) -> Result<Dataset> {
        self.create_with_band_type_with_options::<T, P>(
            path,
            width,
            height,
            bands,
            &RasterCreationOptions::default(),
        )
    }
    pub fn create_with_band_type_with_options<T: GdalType, P: AsRef<Path>>(
        &self,
        path: P,
        width: usize,
        height: usize,
        bands: usize,
        opts: &RasterCreationOptions,
    ) -> Result<Dataset> {
        Ok(Dataset::Raster(Raster::create::<T>(
            path.as_ref(),
            width,
            height,
            bands,
            self.name == "MEM",
            opts,
        )?))
    }
}
