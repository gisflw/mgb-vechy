//! Bounded TIFF reads, typed disk-backed staging, and row-streamed COG encoding.
use super::{crs::SpatialRef, vector::Geometry};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use terrio::{DataType, RasterDataset, raster::RasterData};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GdalDataType {
    UInt8,
    Int8,
    UInt16,
    Int16,
    UInt32,
    Int32,
    UInt64,
    Int64,
    Float32,
    Float64,
}
impl GdalDataType {
    pub fn name(self) -> &'static str {
        match self {
            Self::UInt8 => "Byte",
            Self::Int8 => "Int8",
            Self::UInt16 => "UInt16",
            Self::Int16 => "Int16",
            Self::UInt32 => "UInt32",
            Self::Int32 => "Int32",
            Self::UInt64 => "UInt64",
            Self::Int64 => "Int64",
            Self::Float32 => "Float32",
            Self::Float64 => "Float64",
        }
    }
    pub fn bits(self) -> u8 {
        (self.terrio().size_bytes() * 8) as u8
    }
    pub fn is_integer(self) -> bool {
        !matches!(self, Self::Float32 | Self::Float64)
    }
    pub(crate) fn terrio(self) -> DataType {
        match self {
            Self::UInt8 => DataType::U8,
            Self::Int8 => DataType::I8,
            Self::UInt16 => DataType::U16,
            Self::Int16 => DataType::I16,
            Self::UInt32 => DataType::U32,
            Self::Int32 => DataType::I32,
            Self::UInt64 => DataType::U64,
            Self::Int64 => DataType::I64,
            Self::Float32 => DataType::F32,
            Self::Float64 => DataType::F64,
        }
    }
    fn from_terrio(t: DataType) -> Self {
        match t {
            DataType::U8 => Self::UInt8,
            DataType::I8 => Self::Int8,
            DataType::U16 => Self::UInt16,
            DataType::I16 => Self::Int16,
            DataType::U32 => Self::UInt32,
            DataType::I32 => Self::Int32,
            DataType::U64 => Self::UInt64,
            DataType::I64 => Self::Int64,
            DataType::F32 => Self::Float32,
            DataType::F64 => Self::Float64,
        }
    }
}
pub trait GdalType: bytemuck::Pod + Send + Sync + Default + 'static {
    const TYPE: GdalDataType;
    fn from_f64(v: f64) -> Self;
    fn to_f64(self) -> f64;
    fn from_data(data: RasterData) -> Vec<Self>;
}
macro_rules! samples {
    ($($t:ty => $v:ident),*) => {$(impl GdalType for $t {
        const TYPE:GdalDataType=GdalDataType::$v;
        fn from_f64(v:f64)->Self{v as Self}
        fn to_f64(self)->f64{self as f64}
        fn from_data(data:RasterData)->Vec<Self>{match data{
            RasterData::U8(v)=>v.into_iter().map(|x|x as Self).collect(),
            RasterData::I8(v)=>v.into_iter().map(|x|x as Self).collect(),
            RasterData::U16(v)=>v.into_iter().map(|x|x as Self).collect(),
            RasterData::I16(v)=>v.into_iter().map(|x|x as Self).collect(),
            RasterData::U32(v)=>v.into_iter().map(|x|x as Self).collect(),
            RasterData::I32(v)=>v.into_iter().map(|x|x as Self).collect(),
            RasterData::U64(v)=>v.into_iter().map(|x|x as Self).collect(),
            RasterData::I64(v)=>v.into_iter().map(|x|x as Self).collect(),
            RasterData::F32(v)=>v.into_iter().map(|x|x as Self).collect(),
            RasterData::F64(v)=>v.into_iter().map(|x|x as Self).collect(),
        }}
    })*};
}
samples!(u8=>UInt8,i8=>Int8,u16=>UInt16,i16=>Int16,u32=>UInt32,i32=>Int32,u64=>UInt64,i64=>Int64,f32=>Float32,f64=>Float64);
#[derive(Clone, Debug)]
pub struct Buffer<T> {
    shape: (usize, usize),
    values: Vec<T>,
}
impl<T> Buffer<T> {
    pub fn new(shape: (usize, usize), values: Vec<T>) -> Self {
        Self { shape, values }
    }
    pub fn data(&self) -> &[T] {
        &self.values
    }
    pub fn data_mut(&mut self) -> &mut [T] {
        &mut self.values
    }
    pub fn into_shape_and_vec(self) -> ((usize, usize), Vec<T>) {
        (self.shape, self.values)
    }
    pub fn shape(&self) -> (usize, usize) {
        self.shape
    }
}
#[derive(Default)]
pub struct RasterCreationOptions(Vec<(String, String)>);
impl RasterCreationOptions {
    pub fn from_iter<I, S>(iter: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        Self(
            iter.into_iter()
                .filter_map(|s| {
                    s.as_ref()
                        .split_once('=')
                        .map(|(k, v)| (k.into(), v.into()))
                })
                .collect(),
        )
    }
    fn value(&self, k: &str) -> Option<&str> {
        self.0
            .iter()
            .rev()
            .find(|(key, _)| key.eq_ignore_ascii_case(k))
            .map(|(_, v)| v.as_str())
    }
}
/// Temporary pixels use the same tile locality as the final raster. One reusable tile
/// buffer bounds resident memory independently of the grid and avoids per-row file I/O.
struct ScratchFile {
    file: File,
    tile: Option<(usize, usize)>,
    buffer: Vec<u8>,
    populated: Vec<bool>,
}
impl ScratchFile {
    fn new(file: File, tile: Option<(usize, usize)>) -> Self {
        Self {
            file,
            tile,
            buffer: Vec::new(),
            populated: Vec::new(),
        }
    }
    fn transfer(
        &mut self,
        grid: (usize, usize),
        band: usize,
        stride: usize,
        window: (usize, usize, usize, usize),
        bytes: &mut [u8],
        write: bool,
    ) -> Result<()> {
        let (width, height) = grid;
        let (x, y, w, h) = window;
        if let Some((tw, th)) = self.tile {
            let across = width.div_ceil(tw);
            let tiles = across * height.div_ceil(th);
            let tile_bytes = tw * th * stride;
            self.buffer.resize(tile_bytes, 0);
            self.populated
                .resize(self.populated.len().max((band + 1) * tiles), false);
            for ty in y / th..(y + h).div_ceil(th) {
                for tx in x / tw..(x + w).div_ceil(tw) {
                    let (left, right) = (x.max(tx * tw), (x + w).min((tx + 1) * tw));
                    let (top, bottom) = (y.max(ty * th), (y + h).min((ty + 1) * th));
                    let index = band * tiles + ty * across + tx;
                    let offset = (index * tile_bytes) as u64;
                    let was_populated = self.populated[index];
                    if was_populated {
                        self.file.seek(SeekFrom::Start(offset))?;
                        self.file.read_exact(&mut self.buffer)?;
                    } else {
                        self.buffer.fill(0);
                    }
                    let mut changed = false;
                    for row in top..bottom {
                        let a = ((row - ty * th) * tw + left - tx * tw) * stride;
                        let b = ((row - y) * w + left - x) * stride;
                        let n = (right - left) * stride;
                        if write {
                            if self.buffer[a..a + n] != bytes[b..b + n] {
                                self.buffer[a..a + n].copy_from_slice(&bytes[b..b + n]);
                                changed = true;
                            }
                        } else {
                            bytes[b..b + n].copy_from_slice(&self.buffer[a..a + n]);
                        }
                    }
                    if write && changed {
                        let nonzero = self.buffer.iter().any(|&byte| byte != 0);
                        self.populated[index] = nonzero;
                        if nonzero {
                            self.file.seek(SeekFrom::Start(offset))?;
                            self.file.write_all(&self.buffer)?;
                        }
                    }
                }
            }
        } else if x == 0 && w == width {
            self.file.seek(SeekFrom::Start(
                ((band * width * height + y * width) * stride) as u64,
            ))?;
            if write {
                self.file.write_all(bytes)?;
            } else {
                self.file.read_exact(bytes)?;
            }
        } else {
            for (row, bytes) in bytes.chunks_exact_mut(w * stride).enumerate() {
                self.file.seek(SeekFrom::Start(
                    ((band * width * height + (y + row) * width + x) * stride) as u64,
                ))?;
                if write {
                    self.file.write_all(bytes)?;
                } else {
                    self.file.read_exact(bytes)?;
                }
            }
        }
        Ok(())
    }
}
impl Backing {
    fn transfer(
        &mut self,
        grid: (usize, usize),
        band: usize,
        stride: usize,
        window: (usize, usize, usize, usize),
        bytes: &mut [u8],
        write: bool,
    ) -> Result<()> {
        match self {
            Self::Disk(file) => file.transfer(grid, band, stride, window, bytes, write),
            Self::Memory(memory) => {
                let (width, height) = grid;
                let (x, y, w, _h) = window;
                for (row, bytes) in bytes.chunks_exact_mut(w * stride).enumerate() {
                    let start = (band * width * height + (y + row) * width + x) * stride;
                    if write {
                        memory[start..start + bytes.len()].copy_from_slice(bytes);
                    } else {
                        bytes.copy_from_slice(&memory[start..start + bytes.len()]);
                    }
                }
                Ok(())
            }
            Self::Lazy(_) => unreachable!(),
        }
    }
}
enum Backing {
    Lazy(Box<terrio::LazyRaster>),
    Disk(ScratchFile),
    Memory(Vec<u8>),
}
struct State {
    header: RasterDataset,
    backing: Backing,
    mask: Option<ScratchFile>,
    path: PathBuf,
    staging: bool,
    dirty: bool,
    cog: bool,
    block: (usize, usize),
    decode: Option<terrio::ExecutionContext>,
}
#[derive(Clone)]
pub struct Raster {
    state: Arc<Mutex<State>>,
}
impl Raster {
    pub fn open(path: &Path) -> Result<Self> {
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff")),
            "Supported raster inputs are GeoTIFF and COG"
        );
        let text_path = path.to_str().context("Raster path is not UTF-8")?;
        let reader = terrio::with_serial(|| terrio::open_raster_lazy(text_path))?;
        let mut header = reader.header();
        // Preserve source corner coordinates without a ymin/height round trip.
        header.affine = Some(reader.geo_transform());
        let block = reader.block_size().unwrap_or((reader.width(), 1));
        let mut file = File::open(path)?;
        let mut prefix = vec![0; 1024.min(file.metadata()?.len() as usize)];
        file.read_exact(&mut prefix)?;
        let text = String::from_utf8_lossy(&prefix);
        let cog = text.contains("LAYOUT=IFDS_BEFORE_DATA")
            && !text.contains("KNOWN_INCOMPATIBLE_EDITION=YES");
        Ok(Self {
            state: Arc::new(Mutex::new(State {
                header,
                backing: Backing::Lazy(Box::new(reader)),
                mask: None,
                path: path.into(),
                staging: false,
                dirty: false,
                cog,
                block,
                decode: None,
            })),
        })
    }
    pub(super) fn set_decode_threads(&self, threads: usize) -> Result<()> {
        ensure!(threads > 0, "Decode thread count must be positive");
        self.state.lock().unwrap().decode = if threads == 1 {
            None
        } else {
            Some(terrio::ExecutionContext::new(threads)?)
        };
        Ok(())
    }
    pub fn create<T: GdalType>(
        path: &Path,
        width: usize,
        height: usize,
        bands: usize,
        memory: bool,
        opts: &RasterCreationOptions,
    ) -> Result<Self> {
        ensure!(
            width > 0 && height > 0 && bands > 0,
            "Raster dimensions must be positive"
        );
        let bytes = width
            .checked_mul(height)
            .and_then(|n| n.checked_mul(bands))
            .and_then(|n| n.checked_mul(T::TYPE.terrio().size_bytes()))
            .context("Raster size overflow")?;
        let backing = if memory {
            Backing::Memory(vec![0; bytes])
        } else {
            let file = tempfile::tempfile_in(path.parent().unwrap_or(Path::new(".")))?;
            let tile = (opts.value("TILED") == Some("YES")).then(|| {
                (
                    opts.value("BLOCKXSIZE").unwrap_or("512").parse::<usize>(),
                    opts.value("BLOCKYSIZE").unwrap_or("512").parse::<usize>(),
                )
            });
            let tile = tile
                .map(|(x, y)| Ok::<_, anyhow::Error>((x?, y?)))
                .transpose()?;
            if let Some((tw, th)) = tile {
                ensure!(tw > 0 && th > 0, "Tile dimensions must be positive");
                let size = width
                    .div_ceil(tw)
                    .checked_mul(height.div_ceil(th))
                    .and_then(|n| n.checked_mul(tw))
                    .and_then(|n| n.checked_mul(th))
                    .and_then(|n| n.checked_mul(bands))
                    .and_then(|n| n.checked_mul(T::TYPE.terrio().size_bytes()))
                    .context("Tiled staging size overflow")?;
                file.set_len(size as u64)?;
            } else {
                file.set_len(bytes as u64)?;
            }
            Backing::Disk(ScratchFile::new(file, tile))
        };
        let raw = terrio::Raster {
            cols: width,
            rows: height,
            bands,
            x_min: 0.,
            y_min: 0.,
            cell_size_x: 1.,
            cell_size_y: 1.,
            nodata: 0.,
            data_type: T::TYPE.terrio(),
            crs: Default::default(),
            metadata: vec![],
            data: RasterData::new_filled(T::TYPE.terrio(), 0, 0.),
        };
        let mut header = RasterDataset::new(raw, false);
        header.has_nodata = false;
        header.band_metadata = vec![terrio::BandMetadata::default(); bands];
        header.set_geo_transform([0., 1., 0., 0., 0., 1.]);
        Ok(Self {
            state: Arc::new(Mutex::new(State {
                header,
                backing,
                mask: None,
                path: path.into(),
                staging: opts.value("SPARSE_OK") == Some("YES"),
                dirty: !memory,
                cog: false,
                block: if opts.value("TILED") == Some("YES") {
                    (
                        opts.value("BLOCKXSIZE").unwrap_or("512").parse()?,
                        opts.value("BLOCKYSIZE").unwrap_or("512").parse()?,
                    )
                } else {
                    (width, 1)
                },
                decode: None,
            })),
        })
    }
    pub fn raster_size(&self) -> (usize, usize) {
        let s = self.state.lock().unwrap();
        (s.header.raster.cols, s.header.raster.rows)
    }
    pub fn raster_count(&self) -> usize {
        self.state.lock().unwrap().header.raster.bands
    }
    pub fn spatial_ref(&self) -> Result<SpatialRef> {
        let s = self.state.lock().unwrap();
        let crs = s.header.crs();
        ensure!(!crs.is_unknown(), "Raster lacks CRS");
        Ok(SpatialRef(crs))
    }
    pub fn geo_transform(&self) -> Result<[f64; 6]> {
        Ok(self.state.lock().unwrap().header.geo_transform())
    }
    pub fn set_spatial_ref(&self, srs: &SpatialRef) -> Result<()> {
        let mut s = self.state.lock().unwrap();
        s.header.raster.crs = srs.0.to_crs_info();
        s.dirty = true;
        s.cog = false;
        Ok(())
    }
    pub fn set_geo_transform(&self, t: &[f64; 6]) -> Result<()> {
        let mut s = self.state.lock().unwrap();
        s.header.set_geo_transform(*t);
        s.header.affine = Some(*t);
        s.dirty = true;
        s.cog = false;
        Ok(())
    }
    pub fn rasterband(&self, index: usize) -> Result<RasterBand> {
        ensure!(
            index > 0 && index <= self.raster_count(),
            "Raster band missing"
        );
        Ok(RasterBand {
            raster: self.clone(),
            index,
            mask: false,
            overview: None,
        })
    }
    pub fn metadata_item(&self, key: &str, domain: &str) -> Option<String> {
        let s = self.state.lock().unwrap();
        if domain == "IMAGE_STRUCTURE" && key == "LAYOUT" {
            return s.cog.then(|| "COG".into());
        }
        metadata_get(&s.header, key, domain, None)
    }
    pub fn metadata_domain(&self, domain: &str) -> Option<Vec<String>> {
        let s = self.state.lock().unwrap();
        Some(
            metadata_items(&s.header, domain, None)
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect(),
        )
    }
    pub fn set_metadata_item(&self, key: &str, value: &str, domain: &str) -> Result<()> {
        let mut s = self.state.lock().unwrap();
        metadata_set(&mut s.header, key, value, domain, None);
        s.dirty = true;
        Ok(())
    }
    pub fn flush(&self) -> Result<()> {
        let should = {
            let s = self.state.lock().unwrap();
            s.dirty && !s.staging && !matches!(s.backing, Backing::Memory(_))
        };
        if should {
            let path = self.state.lock().unwrap().path.clone();
            self.encode(&path, false, &RasterCreationOptions::default(), 1)?;
            self.state.lock().unwrap().dirty = false;
        }
        Ok(())
    }
    #[cfg(target_endian = "little")]
    fn staged_rows(
        &self,
        y: usize,
        rows: usize,
        data: &mut RasterData,
        mask: Option<&mut Vec<u8>>,
    ) -> Result<bool> {
        let mut state = self.state.lock().unwrap();
        if state.header.raster.bands != 1 || matches!(state.backing, Backing::Lazy(_)) {
            return Ok(false);
        }
        let width = state.header.raster.cols;
        let height = state.header.raster.rows;
        let dtype = state.header.raster.data_type;
        ensure!(data.data_type() == dtype, "Staging slab type mismatch");
        macro_rules! fill {
            ($values:ident) => {{
                $values.resize(width * rows, 0 as _);
                state.backing.transfer(
                    (width, height),
                    0,
                    dtype.size_bytes(),
                    (0, y, width, rows),
                    bytemuck::cast_slice_mut($values),
                    false,
                )?;
            }};
        }
        match data {
            RasterData::U8(v) => fill!(v),
            RasterData::I8(v) => fill!(v),
            RasterData::U16(v) => fill!(v),
            RasterData::I16(v) => fill!(v),
            RasterData::U32(v) => fill!(v),
            RasterData::I32(v) => fill!(v),
            RasterData::U64(v) => fill!(v),
            RasterData::I64(v) => fill!(v),
            RasterData::F32(v) => fill!(v),
            RasterData::F64(v) => fill!(v),
        }
        if let Some(mask) = mask {
            mask.resize(width * rows, 0);
            state
                .mask
                .as_mut()
                .context("Staging mask missing")?
                .transfer((width, height), 0, 1, (0, y, width, rows), mask, false)?;
        }
        Ok(true)
    }
    #[cfg(not(target_endian = "little"))]
    fn staged_rows(
        &self,
        _y: usize,
        _rows: usize,
        _data: &mut RasterData,
        _mask: Option<&mut Vec<u8>>,
    ) -> Result<bool> {
        Ok(false)
    }
    pub fn encode(
        &self,
        path: &Path,
        cog: bool,
        opts: &RasterCreationOptions,
        workers: usize,
    ) -> Result<()> {
        let context = terrio::ExecutionContext::new(workers)?;
        self.encode_in(path, cog, opts, &context)
    }
    pub fn encode_in(
        &self,
        path: &Path,
        cog: bool,
        opts: &RasterCreationOptions,
        context: &terrio::ExecutionContext,
    ) -> Result<()> {
        let (header, has_mask, block) = {
            let s = self.state.lock().unwrap();
            (
                s.header.clone(),
                s.mask.is_some() || matches!(&s.backing,Backing::Lazy(l)if l.has_mask()),
                s.block,
            )
        };
        let n = header
            .raster
            .cols
            .checked_mul(header.raster.rows)
            .context("Raster size overflow")?;
        let mut creation_options = opts.0.clone();
        if cog && let Some(level) = opts.value("LEVEL") {
            creation_options.push(("ZSTD_LEVEL".into(), level.into()));
        }
        let options = terrio::RasterWriteOptions {
            driver: Some(if cog {
                terrio::formats::RasterDriver::Cog
            } else {
                terrio::formats::RasterDriver::GTiff
            }),
            compression: opts
                .value("COMPRESS")
                .map(str::to_owned)
                .or_else(|| cog.then(|| "ZSTD".into())),
            tile_size: if cog {
                Some(opts.value("BLOCKSIZE").unwrap_or("512").parse()?)
            } else {
                None
            },
            bigtiff: n as u64
                * header.raster.bands as u64
                * header.raster.data_type.size_bytes() as u64
                > 3_500_000_000,
            creation_options,
            band_metadata: header.band_metadata.clone(),
            metadata: header.raster.metadata.clone(),
            geo_transform: Some(header.geo_transform()),
            mask: has_mask.then(Vec::new),
            source_block_size: Some(block),
            overview_resampling: opts.value("OVERVIEW_RESAMPLING").map(str::to_owned),
            ..Default::default()
        };
        context.run(|| -> Result<()> {
            let mut writer = terrio::GeoTiffWriter::create(
                path.to_str().context("Output path is not UTF-8")?,
                &header,
                &options,
            )?;
            let mut reusable = RasterData::new_filled(header.raster.data_type, 0, 0.);
            let mut reusable_mask = Vec::new();
            for y in (0..header.raster.rows).step_by(512) {
                let rows = (header.raster.rows - y).min(512);
                if self.staged_rows(
                    y,
                    rows,
                    &mut reusable,
                    has_mask.then_some(&mut reusable_mask),
                )? {
                    writer.write_rows(
                        &reusable,
                        rows,
                        has_mask.then_some(reusable_mask.as_slice()),
                    )?;
                    continue;
                }
                let data = if header.raster.bands == 1 {
                    let size = (header.raster.cols, rows);
                    macro_rules! slab {
                        ($t:ty,$v:ident) => {
                            RasterData::$v(
                                self.rasterband(1)?
                                    .read_as::<$t>((0, y as isize), size, size, None)?
                                    .values,
                            )
                        };
                    }
                    match header.raster.data_type {
                        DataType::U8 => slab!(u8, U8),
                        DataType::I8 => slab!(i8, I8),
                        DataType::U16 => slab!(u16, U16),
                        DataType::I16 => slab!(i16, I16),
                        DataType::U32 => slab!(u32, U32),
                        DataType::I32 => slab!(i32, I32),
                        DataType::U64 => slab!(u64, U64),
                        DataType::I64 => slab!(i64, I64),
                        DataType::F32 => slab!(f32, F32),
                        DataType::F64 => slab!(f64, F64),
                    }
                } else {
                    let mut bands =
                        Vec::with_capacity(header.raster.cols * rows * header.raster.bands);
                    for band in 1..=header.raster.bands {
                        bands.extend(
                            self.rasterband(band)?
                                .read_as::<f64>(
                                    (0, y as isize),
                                    (header.raster.cols, rows),
                                    (header.raster.cols, rows),
                                    None,
                                )?
                                .values,
                        );
                    }
                    RasterData::from_f64_vec(header.raster.data_type, bands)
                };
                let mask = if has_mask {
                    Some(
                        self.rasterband(1)?
                            .open_mask_band()?
                            .read_as::<u8>(
                                (0, y as isize),
                                (header.raster.cols, rows),
                                (header.raster.cols, rows),
                                None,
                            )?
                            .values,
                    )
                } else {
                    None
                };
                writer.write_rows(&data, rows, mask.as_deref())?;
            }
            writer.finish()?;
            Ok(())
        })
    }
}
fn decode<R>(context: &Option<terrio::ExecutionContext>, operation: impl FnOnce() -> R) -> R {
    match context {
        Some(context) => context.run(operation),
        None => terrio::with_serial(operation),
    }
}

#[derive(Clone)]
pub struct RasterBand {
    raster: Raster,
    index: usize,
    mask: bool,
    overview: Option<usize>,
}
#[derive(Clone, Copy)]
pub struct MaskFlags {
    all: bool,
    dataset: bool,
    nodata: bool,
    alpha: bool,
}
impl MaskFlags {
    pub fn is_all_valid(&self) -> bool {
        self.all
    }
    pub fn is_per_dataset(&self) -> bool {
        self.dataset
    }
    pub fn is_nodata(&self) -> bool {
        self.nodata
    }
    pub fn is_alpha(&self) -> bool {
        self.alpha
    }
}
impl RasterBand {
    pub fn size(&self) -> (usize, usize) {
        let s = self.raster.state.lock().unwrap();
        if let (Some(level), Backing::Lazy(l)) = (self.overview, &s.backing) {
            return l.overviews()[level];
        }
        (s.header.raster.cols, s.header.raster.rows)
    }
    pub fn block_size(&self) -> (usize, usize) {
        self.raster.state.lock().unwrap().block
    }
    pub fn band_type(&self) -> GdalDataType {
        if self.mask {
            return GdalDataType::UInt8;
        }
        GdalDataType::from_terrio(self.raster.state.lock().unwrap().header.raster.data_type)
    }
    pub fn no_data_value(&self) -> Option<f64> {
        let s = self.raster.state.lock().unwrap();
        s.header
            .band_nodata
            .get(self.index - 1)
            .copied()
            .unwrap_or_else(|| s.header.has_nodata.then_some(s.header.raster.nodata))
    }
    pub fn unit(&self) -> String {
        self.raster
            .state
            .lock()
            .unwrap()
            .header
            .band_metadata
            .get(self.index - 1)
            .and_then(|b| b.unit.clone())
            .unwrap_or_default()
    }
    pub fn set_unit(&mut self, unit: &str) -> Result<()> {
        let mut s = self.raster.state.lock().unwrap();
        s.header.band_metadata[self.index - 1].unit = Some(unit.into());
        s.dirty = true;
        s.cog = false;
        Ok(())
    }
    pub fn set_scale(&mut self, v: f64) -> Result<()> {
        let mut s = self.raster.state.lock().unwrap();
        s.header.band_metadata[self.index - 1].scale = Some(v);
        s.dirty = true;
        Ok(())
    }
    pub fn set_offset(&mut self, v: f64) -> Result<()> {
        let mut s = self.raster.state.lock().unwrap();
        s.header.band_metadata[self.index - 1].offset = Some(v);
        s.dirty = true;
        Ok(())
    }
    pub fn set_no_data_value(&mut self, v: Option<f64>) -> Result<()> {
        let mut s = self.raster.state.lock().unwrap();
        let count = s.header.raster.bands;
        s.header.band_nodata.resize(count, None);
        s.header.band_nodata[self.index - 1] = v;
        s.header.has_nodata = v.is_some();
        s.header.raster.nodata = v.unwrap_or(0.);
        s.dirty = true;
        s.cog = false;
        Ok(())
    }
    pub fn create_mask_band(&mut self, _per_dataset: bool) -> Result<()> {
        let mut s = self.raster.state.lock().unwrap();
        if s.mask.is_none() {
            let dir = s
                .path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let file = tempfile::tempfile_in(dir)?;
            let tile =
                matches!(&s.backing,Backing::Disk(file) if file.tile.is_some()).then_some(s.block);
            let size = tile.map_or(s.header.raster.cols * s.header.raster.rows, |(w, h)| {
                s.header.raster.cols.div_ceil(w) * s.header.raster.rows.div_ceil(h) * w * h
            });
            file.set_len(size as u64)?;
            s.mask = Some(ScratchFile::new(file, tile));
        }
        s.dirty = true;
        Ok(())
    }
    pub fn mask_flags(&self) -> Result<MaskFlags> {
        let s = self.raster.state.lock().unwrap();
        let dataset = s.mask.is_some() || matches!(&s.backing,Backing::Lazy(l)if l.has_mask());
        let nodata = !dataset
            && (s.header.has_nodata
                || s.header
                    .band_nodata
                    .get(self.index - 1)
                    .is_some_and(Option::is_some));
        let alpha = !dataset
            && !nodata
            && matches!(&s.backing,Backing::Lazy(l)if l.alpha_band().is_some_and(|band| band != self.index));
        Ok(MaskFlags {
            all: !dataset && !nodata && !alpha,
            dataset,
            nodata,
            alpha,
        })
    }
    pub fn open_mask_band(&self) -> Result<Self> {
        let mut b = self.clone();
        b.mask = true;
        Ok(b)
    }
    pub fn read_as<T: GdalType>(
        &self,
        offset: (isize, isize),
        size: (usize, usize),
        output: (usize, usize),
        _resampling: Option<()>,
    ) -> Result<Buffer<T>> {
        ensure!(
            offset.0 >= 0 && offset.1 >= 0 && size == output,
            "Raster reads must be bounded without resampling"
        );
        let (x, y) = (offset.0 as usize, offset.1 as usize);
        let (width, height) = self.size();
        ensure!(
            x.checked_add(size.0).is_some_and(|n| n <= width)
                && y.checked_add(size.1).is_some_and(|n| n <= height),
            "Raster window outside grid"
        );
        let mut s = self.raster.state.lock().unwrap();
        let context = s.decode.clone();
        #[cfg(target_endian = "little")]
        if !self.mask
            && T::TYPE.terrio() == s.header.raster.data_type
            && !matches!(s.backing, Backing::Lazy(_))
        {
            let mut out = vec![T::default(); size.0 * size.1];
            let bytes: &mut [u8] = bytemuck::cast_slice_mut(&mut out);
            let stride = T::TYPE.terrio().size_bytes();
            s.backing.transfer(
                (width, height),
                self.index - 1,
                stride,
                (x, y, size.0, size.1),
                bytes,
                false,
            )?;
            return Ok(Buffer::new(output, out));
        }
        let mut out = Vec::new();
        if self.mask {
            if let Some(mask) = &mut s.mask {
                let mut bytes = vec![0; size.0 * size.1];
                mask.transfer(
                    (width, height),
                    0,
                    1,
                    (x, y, size.0, size.1),
                    &mut bytes,
                    false,
                )?;
                return Ok(Buffer::new(output, T::from_data(RasterData::U8(bytes))));
            } else if let Backing::Lazy(l) = &mut s.backing {
                let w = terrio::Window::new(x, y, size.0, size.1);
                let mask = decode(&context, || l.read_mask(w, self.overview))?;
                if let Some(mask) = mask {
                    return Ok(Buffer::new(output, T::from_data(RasterData::U8(mask))));
                } else if let Some(nodata) = l.band_nodata(self.index) {
                    let values = decode(&context, || {
                        l.read_geotiff_samples(
                            w,
                            &terrio::WindowOptions {
                                bands: vec![self.index],
                                overview: self.overview,
                            },
                        )
                    })?;
                    let integer = l.band_integer_nodata(self.index, self.overview);
                    let mask = terrio::stored_nodata_mask(&values, nodata, integer)
                        .unwrap_or_else(|| vec![255; values.len()]);
                    return Ok(Buffer::new(output, T::from_data(RasterData::U8(mask))));
                } else if let Some(alpha) = l.alpha_band().filter(|&band| band != self.index) {
                    let values = decode(&context, || {
                        l.read_geotiff_samples(
                            w,
                            &terrio::WindowOptions {
                                bands: vec![alpha],
                                overview: self.overview,
                            },
                        )
                    })?;
                    out.extend((0..values.len()).map(|i| T::from_f64(values.get_f64(i))));
                } else {
                    out.resize(size.0 * size.1, T::from_f64(255.));
                }
            } else {
                out.resize(size.0 * size.1, T::from_f64(255.));
            }
        } else {
            let dtype = s.header.raster.data_type;
            match &mut s.backing {
                Backing::Lazy(l) => {
                    let values = decode(&context, || {
                        let window = terrio::Window::new(x, y, size.0, size.1);
                        let options = terrio::WindowOptions {
                            bands: vec![self.index],
                            overview: self.overview,
                        };
                        if T::TYPE == GdalDataType::Float64 {
                            l.read_geotiff_samples_f64(window, &options)
                        } else {
                            l.read_geotiff_samples(window, &options)
                        }
                    })?;
                    return Ok(Buffer::new(output, T::from_data(values)));
                }
                backing => {
                    let bytes = dtype.size_bytes();
                    let mut raw = vec![0; size.0 * size.1 * bytes];
                    backing.transfer(
                        (width, height),
                        self.index - 1,
                        bytes,
                        (x, y, size.0, size.1),
                        &mut raw,
                        false,
                    )?;
                    out.extend(
                        raw.chunks_exact(bytes)
                            .map(|v| T::from_f64(decode_value(v, dtype))),
                    );
                }
            }
        }
        Ok(Buffer::new(output, out))
    }
    pub fn write<T: GdalType>(
        &mut self,
        offset: (isize, isize),
        size: (usize, usize),
        values: &mut Buffer<T>,
    ) -> Result<()> {
        ensure!(
            offset.0 >= 0
                && offset.1 >= 0
                && values.shape == size
                && values.values.len() == size.0 * size.1,
            "Invalid raster write window"
        );
        let mut s = self.raster.state.lock().unwrap();
        let width = s.header.raster.cols;
        let height = s.header.raster.rows;
        let x = offset.0 as usize;
        let y = offset.1 as usize;
        ensure!(
            x + size.0 <= width && y + size.1 <= height,
            "Raster write outside grid"
        );
        let dtype = if self.mask {
            DataType::U8
        } else {
            s.header.raster.data_type
        };
        let bytes = dtype.size_bytes();
        ensure!(
            !matches!(s.backing, Backing::Lazy(_)),
            "Pixel updates require writable staging raster"
        );
        let mut raw = Vec::new();
        #[cfg(target_endian = "little")]
        let direct = dtype == T::TYPE.terrio();
        #[cfg(not(target_endian = "little"))]
        let direct = false;
        let raw: &mut [u8] = if direct {
            bytemuck::cast_slice_mut(values.data_mut())
        } else {
            raw.reserve(values.data().len() * bytes);
            for value in values.data() {
                encode_value(value.to_f64(), dtype, &mut raw);
            }
            &mut raw
        };
        if self.mask {
            s.mask
                .as_mut()
                .context("Raster has no writable mask")?
                .transfer((width, height), 0, 1, (x, y, size.0, size.1), raw, true)?;
        } else {
            s.backing.transfer(
                (width, height),
                self.index - 1,
                bytes,
                (x, y, size.0, size.1),
                raw,
                true,
            )?;
        }
        s.dirty = true;
        Ok(())
    }
    pub fn fill(&mut self, value: f64, _imaginary: Option<f64>) -> Result<()> {
        let (width, height) = self.size();
        for y in (0..height).step_by(512) {
            let h = (height - y).min(512);
            self.write(
                (0, y as isize),
                (width, h),
                &mut Buffer::new((width, h), vec![value; width * h]),
            )?;
        }
        Ok(())
    }
    pub fn overview(&self, index: usize) -> Result<Self> {
        let mut b = self.clone();
        let s = self.raster.state.lock().unwrap();
        ensure!(
            matches!(&s.backing,Backing::Lazy(l)if index<l.overviews().len()),
            "Overview missing"
        );
        b.overview = Some(index);
        Ok(b)
    }
    pub fn metadata_item(&self, key: &str, domain: &str) -> Option<String> {
        metadata_get(
            &self.raster.state.lock().unwrap().header,
            key,
            domain,
            Some(self.index - 1),
        )
    }
    pub fn metadata_domain(&self, domain: &str) -> Option<Vec<String>> {
        Some(
            metadata_items(
                &self.raster.state.lock().unwrap().header,
                domain,
                Some(self.index - 1),
            )
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect(),
        )
    }
    pub fn set_metadata_item(&self, key: &str, value: &str, domain: &str) -> Result<()> {
        let mut s = self.raster.state.lock().unwrap();
        metadata_set(&mut s.header, key, value, domain, Some(self.index - 1));
        s.dirty = true;
        Ok(())
    }
}
fn decode_value(b: &[u8], t: DataType) -> f64 {
    match t {
        DataType::U8 => b[0] as f64,
        DataType::I8 => b[0] as i8 as f64,
        DataType::I16 => i16::from_le_bytes(b.try_into().unwrap()) as f64,
        DataType::U16 => u16::from_le_bytes(b.try_into().unwrap()) as f64,
        DataType::I32 => i32::from_le_bytes(b.try_into().unwrap()) as f64,
        DataType::U32 => u32::from_le_bytes(b.try_into().unwrap()) as f64,
        DataType::I64 => i64::from_le_bytes(b.try_into().unwrap()) as f64,
        DataType::U64 => u64::from_le_bytes(b.try_into().unwrap()) as f64,
        DataType::F32 => f32::from_le_bytes(b.try_into().unwrap()) as f64,
        DataType::F64 => f64::from_le_bytes(b.try_into().unwrap()),
    }
}
fn encode_value(v: f64, t: DataType, b: &mut Vec<u8>) {
    match t {
        DataType::U8 => b.push(v as u8),
        DataType::I8 => b.push(v as i8 as u8),
        DataType::I16 => b.extend_from_slice(&(v as i16).to_le_bytes()),
        DataType::U16 => b.extend_from_slice(&(v as u16).to_le_bytes()),
        DataType::I32 => b.extend_from_slice(&(v as i32).to_le_bytes()),
        DataType::U32 => b.extend_from_slice(&(v as u32).to_le_bytes()),
        DataType::I64 => b.extend_from_slice(&(v as i64).to_le_bytes()),
        DataType::U64 => b.extend_from_slice(&(v as u64).to_le_bytes()),
        DataType::F32 => b.extend_from_slice(&(v as f32).to_le_bytes()),
        DataType::F64 => b.extend_from_slice(&v.to_le_bytes()),
    }
}
fn metadata_items(h: &RasterDataset, d: &str, band: Option<usize>) -> Vec<(String, String)> {
    if d.is_empty() {
        return band.map_or_else(
            || h.raster.metadata.clone(),
            |b| {
                h.band_metadata
                    .get(b)
                    .map(|b| b.items.clone())
                    .unwrap_or_default()
            },
        );
    }
    h.metadata_domains
        .iter()
        .find(|(b, domain, _)| *b == band && domain == d)
        .map(|(_, _, v)| v.clone())
        .unwrap_or_default()
}
fn metadata_get(h: &RasterDataset, k: &str, d: &str, b: Option<usize>) -> Option<String> {
    metadata_items(h, d, b)
        .into_iter()
        .find(|(key, _)| key == k)
        .map(|(_, v)| v)
}
fn metadata_set(h: &mut RasterDataset, k: &str, v: &str, d: &str, band: Option<usize>) {
    let items = if d.is_empty() {
        if let Some(b) = band {
            &mut h.band_metadata[b].items
        } else {
            &mut h.raster.metadata
        }
    } else {
        let i = h
            .metadata_domains
            .iter()
            .position(|(b, domain, _)| *b == band && domain == d)
            .unwrap_or_else(|| {
                h.metadata_domains.push((band, d.into(), vec![]));
                h.metadata_domains.len() - 1
            });
        &mut h.metadata_domains[i].2
    };
    if let Some((_, value)) = items.iter_mut().find(|(key, _)| key == k) {
        *value = v.into();
    } else {
        items.push((k.into(), v.into()));
    }
}
#[derive(Clone, Copy, Default)]
pub enum MergeAlgorithm {
    #[default]
    Replace,
    Add,
}
#[derive(Default)]
pub struct RasterizeOptions {
    pub all_touched: bool,
    pub merge_algorithm: MergeAlgorithm,
}
pub fn rasterize(
    ds: &mut super::Dataset,
    _bands: &[usize],
    geometries: &[Geometry],
    labels: &[f64],
    options: Option<RasterizeOptions>,
) -> Result<()> {
    let options = options.unwrap_or_default();
    let (width, height) = ds.raster_size();
    let mut layer = wbvector::Layer::new("burn");
    layer
        .schema
        .add_field(wbvector::FieldDef::new("burn", wbvector::FieldType::Float));
    for (i, (g, v)) in geometries.iter().zip(labels).enumerate() {
        layer.features.push(wbvector::Feature {
            fid: i as u64,
            geometry: Some(g.0.clone()),
            attributes: vec![wbvector::FieldValue::Float(*v)],
        });
    }
    let opts = terrio::ops::rasterize::RasterizeOptions {
        attribute: Some("burn".into()),
        grid: Some(terrio::ops::rasterize::Grid {
            geo_transform: ds.geo_transform()?,
            cols: width,
            rows: height,
            crs: terrio::crs::SpatialRef::default(),
        }),
        assign_srs: Some(terrio::crs::SpatialRef::default()),
        data_type: Some(DataType::F64),
        init: vec![0.],
        all_touched: options.all_touched,
        merge: match options.merge_algorithm {
            MergeAlgorithm::Add => terrio::ops::rasterize::MergeAlg::Add,
            MergeAlgorithm::Replace => terrio::ops::rasterize::MergeAlg::Replace,
        },
        ..Default::default()
    };
    let burned = terrio::with_serial(|| terrio::ops::rasterize::rasterize(&[layer], &opts))?;
    ds.rasterband(1)?.write(
        (0, 0),
        (width, height),
        &mut Buffer::new((width, height), burned.raster.data.to_f64_vec()),
    )?;
    Ok(())
}
impl RasterCreationOptions {
    pub(super) fn workers(&self) -> usize {
        self.value("NUM_THREADS")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1)
    }
}
impl Drop for Raster {
    fn drop(&mut self) {
        if Arc::strong_count(&self.state) == 1 {
            let _ = self.flush();
        }
    }
}
impl Raster {
    pub(super) fn set_projection(&self, text: &str) -> Result<()> {
        if text.is_empty() {
            let mut s = self.state.lock().unwrap();
            s.header.raster.crs = Default::default();
            s.dirty = true;
            s.cog = false;
            Ok(())
        } else {
            self.set_spatial_ref(&SpatialRef::from_definition(text)?)
        }
    }
    pub(super) fn make_writable(&self) -> Result<()> {
        let (header, path, has_mask) = {
            let s = self.state.lock().unwrap();
            if !matches!(s.backing, Backing::Lazy(_)) {
                return Ok(());
            }
            let mask = matches!(&s.backing,Backing::Lazy(l)if l.has_mask());
            (s.header.clone(), s.path.clone(), mask)
        };
        let width = header.raster.cols;
        let height = header.raster.rows;
        let dtype = header.raster.data_type;
        let dir = path.parent().unwrap_or(Path::new("."));
        let mut file = tempfile::tempfile_in(dir)?;
        file.set_len((width * height * header.raster.bands * dtype.size_bytes()) as u64)?;
        for band in 1..=header.raster.bands {
            for y in (0..height).step_by(128) {
                let rows = (height - y).min(128);
                let values = self.rasterband(band)?.read_as::<f64>(
                    (0, y as isize),
                    (width, rows),
                    (width, rows),
                    None,
                )?;
                let mut bytes = Vec::with_capacity(values.data().len() * dtype.size_bytes());
                for &v in values.data() {
                    encode_value(v, dtype, &mut bytes);
                }
                file.write_all(&bytes)?;
            }
        }
        let mask = if has_mask {
            let mut f = tempfile::tempfile_in(dir)?;
            for y in (0..height).step_by(128) {
                let rows = (height - y).min(128);
                let data = self.rasterband(1)?.open_mask_band()?.read_as::<u8>(
                    (0, y as isize),
                    (width, rows),
                    (width, rows),
                    None,
                )?;
                f.write_all(data.data())?;
            }
            Some(ScratchFile::new(f, None))
        } else {
            None
        };
        let mut s = self.state.lock().unwrap();
        s.backing = Backing::Disk(ScratchFile::new(file, None));
        s.mask = mask;
        Ok(())
    }
}

pub fn burn_geometries<T: GdalType>(
    geometries: &[&Geometry],
    labels: &[f64],
    transform: [f64; 6],
    width: usize,
    height: usize,
    touched: bool,
    add: bool,
) -> Result<Vec<T>> {
    ensure!(
        geometries.len() == labels.len(),
        "Burn geometry/value count differs"
    );
    let data = terrio::with_serial(|| {
        terrio::ops::rasterize::burn_borrowed(
            geometries
                .iter()
                .zip(labels)
                .map(|(g, &value)| (&g.0, value)),
            transform,
            (width, height),
            T::TYPE.terrio(),
            touched,
            if add {
                terrio::ops::rasterize::MergeAlg::Add
            } else {
                terrio::ops::rasterize::MergeAlg::Replace
            },
        )
    })?;
    Ok(T::from_data(data))
}
