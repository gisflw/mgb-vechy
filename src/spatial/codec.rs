//! Lossless source-coordinate codecs. Topology operates on XY separately.
use anyhow::{Context, Result};
use wbvector::{Coord, Geometry, Ring};

pub fn from_wkt(text: &str) -> Result<Geometry> {
    let parsed: wkt::Wkt<f64> = text.parse().map_err(anyhow::Error::msg)?;
    convert(parsed)
}
fn convert(g: wkt::Wkt<f64>) -> Result<Geometry> {
    use wkt::Wkt as W;
    let coord = |c: wkt::types::Coord<f64>| Coord {
        x: c.x,
        y: c.y,
        z: c.z,
        m: c.m,
    };
    let line = |l: wkt::types::LineString<f64>| l.into_inner().0.into_iter().map(coord).collect();
    let polygon = |p: wkt::types::Polygon<f64>| {
        let mut rings = p.into_inner().0.into_iter().map(|r| {
            let mut points: Vec<Coord> = line(r);
            if points.len() > 1 && points.first() == points.last() {
                points.pop();
            }
            Ring(points)
        });
        (rings.next().unwrap_or_default(), rings.collect())
    };
    Ok(match g {
        W::Point(p) => Geometry::Point(coord(p.into_inner().0.context("Empty point")?)),
        W::LineString(l) => Geometry::LineString(line(l)),
        W::Polygon(p) => {
            let (exterior, interiors) = polygon(p);
            Geometry::Polygon {
                exterior,
                interiors,
            }
        }
        W::MultiPoint(p) => Geometry::MultiPoint(
            p.into_inner()
                .0
                .into_iter()
                .map(|p| p.into_inner().0.map(coord).context("Empty point"))
                .collect::<Result<_>>()?,
        ),
        W::MultiLineString(ls) => {
            Geometry::MultiLineString(ls.into_inner().0.into_iter().map(line).collect())
        }
        W::MultiPolygon(ps) => {
            Geometry::MultiPolygon(ps.into_inner().0.into_iter().map(polygon).collect())
        }
        W::GeometryCollection(gs) => Geometry::GeometryCollection(
            gs.into_inner()
                .0
                .into_iter()
                .map(convert)
                .collect::<Result<_>>()?,
        ),
    })
}

pub fn dimensions(g: &Geometry) -> (bool, bool) {
    let mut dims = (false, false);
    visit(g, &mut |p| {
        dims.0 |= p.z.is_some();
        dims.1 |= p.m.is_some();
    });
    dims
}
fn visit(g: &Geometry, f: &mut impl FnMut(&Coord)) {
    match g {
        Geometry::Point(p) => f(p),
        Geometry::LineString(ps) | Geometry::MultiPoint(ps) => ps.iter().for_each(f),
        Geometry::Polygon {
            exterior,
            interiors,
        } => std::iter::once(exterior)
            .chain(interiors)
            .flat_map(|r| &r.0)
            .for_each(f),
        Geometry::MultiLineString(ls) => ls.iter().flatten().for_each(f),
        Geometry::MultiPolygon(ps) => ps
            .iter()
            .flat_map(|(e, h)| std::iter::once(e).chain(h))
            .flat_map(|r| &r.0)
            .for_each(f),
        Geometry::GeometryCollection(gs) => gs.iter().for_each(|g| visit(g, f)),
    }
}

// Encode through a sink so admission can query the exact WKB size without allocating it.
trait Sink {
    fn bytes(&mut self, bytes: &[u8]);
}
impl Sink for Vec<u8> {
    fn bytes(&mut self, bytes: &[u8]) {
        self.extend_from_slice(bytes);
    }
}
/// Exact admission size without serializing every ordinate. Saturation makes an
/// unrepresentable size fail the caller's checked memory reservation.
pub fn size(g: &Geometry) -> usize {
    let (z, m) = dimensions(g);
    let stride = 8 * (2 + usize::from(z) + usize::from(m));
    let coordinates = |points: &[Coord], close: bool| {
        let count = points.len().saturating_add(usize::from(
            close && points.first().is_some_and(|p| points.last() != Some(p)),
        ));
        4usize.saturating_add(count.saturating_mul(stride))
    };
    let polygon = |exterior: &Ring, interiors: &[Ring]| {
        std::iter::once(exterior)
            .chain(interiors)
            .fold(9usize, |n, ring| {
                n.saturating_add(coordinates(&ring.0, true))
            })
    };
    match g {
        Geometry::Point(_) => 5 + stride,
        Geometry::LineString(points) => 5usize.saturating_add(coordinates(points, false)),
        Geometry::Polygon {
            exterior,
            interiors,
        } => polygon(exterior, interiors),
        Geometry::MultiPoint(points) => {
            9usize.saturating_add(points.len().saturating_mul(5 + stride))
        }
        Geometry::MultiLineString(lines) => lines.iter().fold(9usize, |n, line| {
            n.saturating_add(5usize.saturating_add(coordinates(line, false)))
        }),
        Geometry::MultiPolygon(polygons) => polygons
            .iter()
            .fold(9usize, |n, (e, h)| n.saturating_add(polygon(e, h))),
        Geometry::GeometryCollection(geometries) => geometries
            .iter()
            .fold(9usize, |n, g| n.saturating_add(size(g))),
    }
}
pub fn to_wkb(g: &Geometry) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(size(g));
    encode(g, &mut bytes);
    bytes
}

pub fn process(
    g: &Geometry,
    out: &mut impl geozero::GeomProcessor,
    index: usize,
) -> geozero::error::Result<()> {
    fn point(
        p: &Coord,
        out: &mut impl geozero::GeomProcessor,
        i: usize,
    ) -> geozero::error::Result<()> {
        if out.multi_dim() {
            out.coordinate(p.x, p.y, p.z, p.m, None, None, i)
        } else {
            out.xy(p.x, p.y, i)
        }
    }
    fn line(
        ps: &[Coord],
        out: &mut impl geozero::GeomProcessor,
        tagged: bool,
        i: usize,
        close: bool,
    ) -> geozero::error::Result<()> {
        let first = ps.first().filter(|p| close && ps.last() != Some(p));
        out.linestring_begin(tagged, ps.len() + usize::from(first.is_some()), i)?;
        for (i, p) in ps.iter().chain(first).enumerate() {
            point(p, out, i)?;
        }
        out.linestring_end(tagged, i)
    }
    fn polygon(
        e: &Ring,
        h: &[Ring],
        out: &mut impl geozero::GeomProcessor,
        tagged: bool,
        i: usize,
    ) -> geozero::error::Result<()> {
        out.polygon_begin(tagged, 1 + h.len(), i)?;
        for (i, ring) in std::iter::once(e).chain(h).enumerate() {
            line(&ring.0, out, false, i, true)?;
        }
        out.polygon_end(tagged, i)
    }
    match g {
        Geometry::Point(p) => {
            out.point_begin(index)?;
            point(p, out, 0)?;
            out.point_end(index)
        }
        Geometry::LineString(ps) => line(ps, out, true, index, false),
        Geometry::Polygon {
            exterior,
            interiors,
        } => polygon(exterior, interiors, out, true, index),
        Geometry::MultiPoint(ps) => {
            out.multipoint_begin(ps.len(), index)?;
            for (i, p) in ps.iter().enumerate() {
                point(p, out, i)?;
            }
            out.multipoint_end(index)
        }
        Geometry::MultiLineString(ls) => {
            out.multilinestring_begin(ls.len(), index)?;
            for (i, ps) in ls.iter().enumerate() {
                line(ps, out, false, i, false)?;
            }
            out.multilinestring_end(index)
        }
        Geometry::MultiPolygon(ps) => {
            out.multipolygon_begin(ps.len(), index)?;
            for (i, (e, h)) in ps.iter().enumerate() {
                polygon(e, h, out, false, i)?;
            }
            out.multipolygon_end(index)
        }
        Geometry::GeometryCollection(gs) => {
            out.geometrycollection_begin(gs.len(), index)?;
            for (i, g) in gs.iter().enumerate() {
                process(g, out, i)?;
            }
            out.geometrycollection_end(index)
        }
    }
}
fn header(out: &mut impl Sink, ty: u32, dims: (bool, bool)) {
    out.bytes(&[1]);
    out.bytes(&(ty + 1000 * u32::from(dims.0) + 2000 * u32::from(dims.1)).to_le_bytes());
}
fn coord(out: &mut impl Sink, p: &Coord, dims: (bool, bool)) {
    out.bytes(&p.x.to_le_bytes());
    out.bytes(&p.y.to_le_bytes());
    if dims.0 {
        out.bytes(&p.z.unwrap_or(f64::NAN).to_le_bytes());
    }
    if dims.1 {
        out.bytes(&p.m.unwrap_or(f64::NAN).to_le_bytes());
    }
}
fn coords(out: &mut impl Sink, ps: &[Coord], dims: (bool, bool), close: bool) {
    let first = ps.first().filter(|first| close && ps.last() != Some(first));
    out.bytes(&((ps.len() + usize::from(first.is_some())) as u32).to_le_bytes());
    for p in ps.iter().chain(first) {
        coord(out, p, dims);
    }
}
fn polygon(out: &mut impl Sink, e: &Ring, holes: &[Ring], dims: (bool, bool)) {
    header(out, 3, dims);
    out.bytes(&((1 + holes.len()) as u32).to_le_bytes());
    for ring in std::iter::once(e).chain(holes) {
        coords(out, &ring.0, dims, true);
    }
}
fn encode(g: &Geometry, out: &mut impl Sink) {
    let dims = dimensions(g);
    match g {
        Geometry::Point(p) => {
            header(out, 1, dims);
            coord(out, p, dims);
        }
        Geometry::LineString(ps) => {
            header(out, 2, dims);
            coords(out, ps, dims, false);
        }
        Geometry::Polygon {
            exterior,
            interiors,
        } => polygon(out, exterior, interiors, dims),
        Geometry::MultiPoint(ps) => {
            header(out, 4, dims);
            out.bytes(&(ps.len() as u32).to_le_bytes());
            for p in ps {
                header(out, 1, dims);
                coord(out, p, dims);
            }
        }
        Geometry::MultiLineString(ls) => {
            header(out, 5, dims);
            out.bytes(&(ls.len() as u32).to_le_bytes());
            for ps in ls {
                header(out, 2, dims);
                coords(out, ps, dims, false);
            }
        }
        Geometry::MultiPolygon(ps) => {
            header(out, 6, dims);
            out.bytes(&(ps.len() as u32).to_le_bytes());
            for (e, h) in ps {
                polygon(out, e, h, dims);
            }
        }
        Geometry::GeometryCollection(gs) => {
            header(out, 7, dims);
            out.bytes(&(gs.len() as u32).to_le_bytes());
            for g in gs {
                encode(g, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn admission_size_matches_encoded_empty_multipart_and_mixed_dimensions() -> Result<()> {
        let a = Coord {
            x: 1.,
            y: 2.,
            z: Some(3.),
            m: None,
        };
        let b = Coord {
            x: 4.,
            y: 5.,
            z: None,
            m: Some(6.),
        };
        let geometries = vec![
            Geometry::LineString(vec![]),
            Geometry::Polygon {
                exterior: Ring(vec![]),
                interiors: vec![],
            },
            Geometry::MultiPoint(vec![a.clone(), b.clone()]),
            Geometry::MultiLineString(vec![vec![], vec![a.clone(), b.clone()]]),
            Geometry::MultiPolygon(vec![(
                Ring(vec![a.clone(), b.clone(), a.clone()]),
                vec![Ring(vec![])],
            )]),
            Geometry::GeometryCollection(vec![Geometry::Point(a), Geometry::LineString(vec![b])]),
        ];
        for geometry in geometries {
            assert_eq!(size(&geometry), to_wkb(&geometry).len());
        }
        Ok(())
    }

    #[test]
    fn source_ordinates_survive_wkt_and_wkb() -> Result<()> {
        for (tag, extras) in [("", ""), ("Z", " 3"), ("M", " 4"), ("ZM", " 3 4")] {
            for text in [
                format!("POINT {tag} (1 2{extras})"),
                format!("LINESTRING {tag} (1 2{extras},5 6{extras})"),
                format!("POLYGON {tag} ((0 0{extras},1 0{extras},0 1{extras},0 0{extras}))"),
                format!("MULTILINESTRING {tag} ((1 2{extras},5 6{extras}))"),
            ] {
                let g = from_wkt(&text)?;
                let bytes = to_wkb(&g);
                assert_eq!(size(&g), bytes.len());
                assert_eq!(g, Geometry::from_wkb(&bytes)?);
            }
        }
        Ok(())
    }
}
