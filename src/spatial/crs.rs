//! CRS parsing, GIS-order transforms, and source-ellipsoid metadata.
use anyhow::{Context, Result, ensure};
#[derive(Clone, Debug)]
pub struct SpatialRef(pub terrio::crs::SpatialRef);
#[derive(Clone, Copy)]
pub enum AxisMappingStrategy {
    TraditionalGisOrder,
}
impl PartialEq for SpatialRef {
    fn eq(&self, other: &Self) -> bool {
        self.0.same_as(&other.0)
    }
}
impl SpatialRef {
    pub fn from_definition(text: &str) -> Result<Self> {
        let crs = terrio::with_serial(|| terrio::crs::SpatialRef::parse_literal(text))?;
        ensure!(
            !crs.is_unknown() && !crs.is_geocentric(),
            "CRS must be geographic or projected"
        );
        Ok(Self(crs))
    }
    pub fn from_wkt(text: &str) -> Result<Self> {
        Self::from_definition(text)
    }
    pub fn from_epsg(code: u32) -> Result<Self> {
        Ok(Self(terrio::with_serial(|| {
            terrio::crs::SpatialRef::from_epsg(code)
        })?))
    }
    pub fn to_wkt(&self) -> Result<String> {
        self.0.to_wkt().context("CRS has no WKT definition")
    }
    pub fn is_geographic(&self) -> bool {
        self.0.is_geographic()
    }
    pub fn is_projected(&self) -> bool {
        !self.0.is_geographic() && !self.0.is_geocentric() && self.0.projection_params().is_some()
    }
    /// The transform interface always uses x/y GIS order.
    pub fn set_axis_mapping_strategy(&mut self, _: AxisMappingStrategy) {}
    pub fn geog_cs(&self) -> Result<Self> {
        if self.is_geographic() {
            return Ok(self.clone());
        }
        let core: terrio_crs::SpatialRef = self.0.clone().into();
        Self::from_definition(
            &core
                .geographic_wkt()
                .context("Source CRS lacks a geographic base")?,
        )
    }
    pub fn normalize_to_degrees(&mut self) -> Result<()> {
        ensure!(
            self.is_geographic(),
            "Angular units require a geographic CRS"
        );
        let text = self.to_wkt()?;
        let mut replacements = Vec::new();
        for (name, start, end) in direct_children(&text) {
            if name.eq_ignore_ascii_case("UNIT") || name.eq_ignore_ascii_case("ANGLEUNIT") {
                replacements.push((
                    start,
                    end,
                    "UNIT[\"degree\",0.017453292519943295]".to_owned(),
                ));
            } else if name.eq_ignore_ascii_case("AUTHORITY") || name.eq_ignore_ascii_case("ID") {
                let start = if text.as_bytes().get(start.wrapping_sub(1)) == Some(&b',') {
                    start - 1
                } else {
                    start
                };
                replacements.push((start, end, String::new()));
            }
        }
        let mut normalized = text;
        for (start, end, value) in replacements.into_iter().rev() {
            normalized.replace_range(start..end, &value);
        }
        *self = Self::from_definition(&normalized)?;
        Ok(())
    }
    pub fn semi_major(&self) -> Result<f64> {
        Ok(self
            .geog_cs()?
            .0
            .projection_params()
            .context("Source CRS lacks usable ellipsoid")?
            .a)
    }
    pub fn semi_minor(&self) -> Result<f64> {
        Ok(self
            .geog_cs()?
            .0
            .projection_params()
            .context("Source CRS lacks usable ellipsoid")?
            .b)
    }
}
/// Direct WKT children, respecting quoted strings and nested brackets.
fn direct_children(text: &str) -> Vec<(String, usize, usize)> {
    let b = text.as_bytes();
    let mut depth = 0;
    let mut quoted = false;
    let mut result = Vec::new();
    let mut start = 0;
    for (i, &v) in b.iter().enumerate() {
        if v == b'"' {
            quoted = !quoted;
            continue;
        }
        if quoted {
            continue;
        }
        if v == b'[' {
            if depth == 1 {
                let mut a = i;
                while a > 0 && (b[a - 1].is_ascii_alphanumeric() || b[a - 1] == b'_') {
                    a -= 1;
                }
                start = a;
            }
            depth += 1;
        } else if v == b']' {
            depth -= 1;
            if depth == 1 {
                let name = text[start..].split('[').next().unwrap_or("").to_owned();
                result.push((name, start, i + 1));
            }
        }
    }
    result
}
pub struct CoordTransform {
    inner: terrio::crs::Transformer,
    identity: bool,
}
impl CoordTransform {
    pub fn new(source: &SpatialRef, target: &SpatialRef) -> Result<Self> {
        let inner = terrio::with_serial(|| terrio::crs::Transformer::new(&source.0, &target.0))?;
        let identity = inner.is_identity_2d();
        Ok(Self { inner, identity })
    }
    pub fn is_identity(&self) -> bool {
        self.identity
    }
    pub fn transform_coords(&self, x: &mut [f64], y: &mut [f64], _z: &mut [f64]) -> Result<()> {
        ensure!(x.len() == y.len(), "Coordinate lengths differ");
        if self.identity {
            return Ok(());
        }
        for (x, y) in x.iter_mut().zip(y) {
            let result = self.inner.transform(*x, *y)?;
            *x = result.0;
            *y = result.1;
        }
        Ok(())
    }
}
