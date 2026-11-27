//! Private spatial operations implemented by Rust libraries.
#![allow(
    dead_code,
    reason = "Adapters also serve independent fixtures and regression tools"
)]
mod codec;
pub(crate) mod crs;
mod dataset;
pub(crate) mod geometry;
pub(crate) mod raster;
pub(crate) mod vector;
#[allow(
    unused_imports,
    reason = "Standalone fixture tools share these adapters"
)]
pub(crate) use crs as spatial_ref;
#[allow(
    unused_imports,
    reason = "Fixture tools use the same concrete dataset handles"
)]
pub(crate) use dataset::{Dataset, DatasetOptions, DriverManager, GdalOpenFlags, Metadata};
