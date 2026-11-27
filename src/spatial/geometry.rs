//! Owned Rust geometry and envelope indexes. No native handles cross this boundary.
use anyhow::{Context, Result, ensure};
use geo::{BoundingRect, Centroid, Contains, CoordsIter, Intersects, Relate};
use rstar::{AABB, RTree, RTreeObject};
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
use std::{collections::BTreeSet, sync::OnceLock};
use wkt::TryFromWkt;

#[derive(Clone, Debug)]
pub struct Geometry(pub geo::Geometry<f64>);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeometryTypes {
    Point,
    LineString,
    Polygon,
    MultiPoint,
    MultiLineString,
    MultiPolygon,
    GeometryCollection,
}

impl Geometry {
    pub fn new_from_wkb(bytes: &[u8]) -> Result<Self> {
        Ok(Self(to_geo(&wbvector::Geometry::from_wkb(bytes)?)))
    }
    pub fn new_from_wkt(text: &str) -> Result<Self> {
        Ok(Self(
            geo::Geometry::try_from_wkt_str(text).map_err(|e| anyhow::anyhow!(e.to_string()))?,
        ))
    }
    pub fn to_wkb(&self) -> Result<Vec<u8>> {
        Ok(from_geo(&self.0).to_wkb())
    }
    pub fn create_rectangle(x0: f64, y0: f64, x1: f64, y1: f64) -> Result<Self> {
        ensure!(
            [x0, y0, x1, y1].iter().all(|v| v.is_finite()) && x0 <= x1 && y0 <= y1,
            "Invalid geometry bounds"
        );
        Ok(Self(
            geo::Rect::new(geo::coord! {x:x0,y:y0}, geo::coord! {x:x1,y:y1})
                .to_polygon()
                .into(),
        ))
    }
    pub fn create_geometry_collection(items: Vec<Self>) -> Result<Self> {
        Ok(Self(geo::Geometry::GeometryCollection(
            geo::GeometryCollection(items.into_iter().map(|g| g.0).collect()),
        )))
    }
    pub fn geometry_type(&self) -> Result<GeometryTypes> {
        Ok(match &self.0 {
            geo::Geometry::Point(_) => GeometryTypes::Point,
            geo::Geometry::LineString(_) => GeometryTypes::LineString,
            geo::Geometry::Polygon(_) => GeometryTypes::Polygon,
            geo::Geometry::MultiPoint(_) => GeometryTypes::MultiPoint,
            geo::Geometry::MultiLineString(_) => GeometryTypes::MultiLineString,
            geo::Geometry::MultiPolygon(_) => GeometryTypes::MultiPolygon,
            _ => GeometryTypes::GeometryCollection,
        })
    }
    pub fn is_empty(&self) -> Result<bool> {
        Ok(self.0.coords_count() == 0)
    }
    pub fn is_valid(&self) -> Result<bool> {
        Ok(self
            .0
            .coords_iter()
            .all(|c| c.x.is_finite() && c.y.is_finite())
            && valid_geometry(&self.0))
    }
    pub fn get_centroid(&self) -> Result<Self> {
        Ok(Self(
            self.0
                .centroid()
                .context("Empty geometry has no centroid")?
                .into(),
        ))
    }
    pub fn get_x(&self) -> Result<f64> {
        if let geo::Geometry::Point(p) = &self.0 {
            Ok(p.x())
        } else {
            anyhow::bail!("Expected point")
        }
    }
    pub fn get_y(&self) -> Result<f64> {
        if let geo::Geometry::Point(p) = &self.0 {
            Ok(p.y())
        } else {
            anyhow::bail!("Expected point")
        }
    }
    pub fn contains(&self, other: &Self) -> Result<bool> {
        Ok(self.0.contains(&other.0))
    }
    pub fn covers(&self, other: &Self) -> Result<bool> {
        Ok(match &other.0 {
            geo::Geometry::Point(p) => self.0.intersects(p),
            _ => self.0.relate(&other.0).is_covers(),
        })
    }
    #[allow(
        dead_code,
        reason = "Used by the standalone scientific comparator and regression tests"
    )]
    pub fn equals(&self, other: &Self) -> Result<bool> {
        Ok(self.0.relate(&other.0).is_equal_topo())
    }
    pub fn length(&self) -> Result<f64> {
        let mut lines = Vec::new();
        collect_lines(&self.0, &mut lines);
        Ok(lines
            .iter()
            .map(|l| {
                l.lines()
                    .map(|e| ((e.end.x - e.start.x).powi(2) + (e.end.y - e.start.y).powi(2)).sqrt())
                    .sum::<f64>()
            })
            .sum())
    }
    pub fn point_on_surface(&self) -> Result<Self> {
        let center = self.0.centroid().context("Empty reach")?;
        let mut lines = Vec::new();
        collect_lines(&self.0, &mut lines);
        let mut best = None;
        let mut distance = f64::INFINITY;
        for interior in [true, false] {
            for line in &lines {
                for (i, p) in line.0.iter().enumerate() {
                    if (i > 0 && i + 1 < line.0.len()) != interior {
                        continue;
                    }
                    let d = (p.x - center.x()).hypot(p.y - center.y());
                    if d < distance {
                        best = Some(*p);
                        distance = d;
                    }
                }
            }
            if best.is_some() {
                break;
            }
        }
        Ok(Self(geo::Point::from(best.context("Empty reach")?).into()))
    }
    pub fn unary_union(&self) -> Result<Self> {
        let mut polygons = Vec::new();
        collect_polygons(&self.0, &mut polygons);
        if polygons.len() == 1 {
            return Ok(Self(polygons[0].clone().into()));
        }
        if !polygons.is_empty() {
            let result = union_polygons(&polygons)?;
            return Ok(Self(if result.0.len() == 1 {
                result.0.into_iter().next().unwrap().into()
            } else {
                result.into()
            }));
        }
        let mut lines = Vec::new();
        collect_lines(&self.0, &mut lines);
        let result = union_lines(&lines);
        ensure!(
            !result.is_empty(),
            "Union contains no line or polygon geometry"
        );
        Ok(Self(if result.len() == 1 {
            result.into_iter().next().unwrap().into()
        } else {
            geo::MultiLineString(result).into()
        }))
    }
    fn bounds(&self) -> AABB<[f64; 2]> {
        let r = self.0.bounding_rect().expect("nonempty indexed geometry");
        AABB::from_corners([r.min().x, r.min().y], [r.max().x, r.max().y])
    }
}

pub fn to_geo(g: &wbvector::Geometry) -> geo::Geometry<f64> {
    use wbvector::Geometry as W;
    let c = |p: &wbvector::Coord| geo::Coord { x: p.x, y: p.y };
    let line = |ps: &[wbvector::Coord]| geo::LineString(ps.iter().map(c).collect());
    let poly = |r: &wbvector::Ring, holes: &[wbvector::Ring]| {
        geo::Polygon::new(line(&r.0), holes.iter().map(|h| line(&h.0)).collect())
    };
    match g {
        W::Point(p) => geo::Point(c(p)).into(),
        W::LineString(p) => line(p).into(),
        W::Polygon {
            exterior,
            interiors,
        } => poly(exterior, interiors).into(),
        W::MultiPoint(p) => geo::MultiPoint(p.iter().map(|p| geo::Point(c(p))).collect()).into(),
        W::MultiLineString(ls) => geo::MultiLineString(ls.iter().map(|l| line(l)).collect()).into(),
        W::MultiPolygon(ps) => {
            geo::MultiPolygon(ps.iter().map(|(r, h)| poly(r, h)).collect()).into()
        }
        W::GeometryCollection(gs) => geo::Geometry::GeometryCollection(geo::GeometryCollection(
            gs.iter().map(to_geo).collect(),
        )),
    }
}
pub fn from_geo(g: &geo::Geometry<f64>) -> wbvector::Geometry {
    use geo::Geometry as G;
    use wbvector::{Coord, Geometry as W, Ring};
    let c = |p: geo::Coord| Coord::xy(p.x, p.y);
    let line = |l: &geo::LineString| l.0.iter().copied().map(c).collect();
    let poly = |p: &geo::Polygon| {
        (
            Ring(line(p.exterior())),
            p.interiors().iter().map(|r| Ring(line(r))).collect(),
        )
    };
    match g {
        G::Point(p) => W::Point(c(p.0)),
        G::LineString(l) => W::LineString(line(l)),
        G::Polygon(p) => {
            let (exterior, interiors) = poly(p);
            W::Polygon {
                exterior,
                interiors,
            }
        }
        G::MultiPoint(ps) => W::MultiPoint(ps.0.iter().map(|p| c(p.0)).collect()),
        G::MultiLineString(ls) => W::MultiLineString(ls.0.iter().map(line).collect()),
        G::MultiPolygon(ps) => W::MultiPolygon(ps.0.iter().map(poly).collect()),
        G::GeometryCollection(gs) => W::GeometryCollection(gs.0.iter().map(from_geo).collect()),
        _ => unreachable!("unsupported geometry primitive"),
    }
}
fn collect_lines<'a>(g: &'a geo::Geometry<f64>, out: &mut Vec<&'a geo::LineString<f64>>) {
    match g {
        geo::Geometry::LineString(l) => out.push(l),
        geo::Geometry::MultiLineString(ls) => out.extend(ls.0.iter()),
        geo::Geometry::GeometryCollection(gs) => {
            for g in &gs.0 {
                collect_lines(g, out)
            }
        }
        _ => {}
    }
}
fn collect_polygons<'a>(g: &'a geo::Geometry<f64>, out: &mut Vec<&'a geo::Polygon<f64>>) {
    match g {
        geo::Geometry::Polygon(p) => out.push(p),
        geo::Geometry::MultiPolygon(ps) => out.extend(ps.0.iter()),
        geo::Geometry::GeometryCollection(gs) => {
            for g in &gs.0 {
                collect_polygons(g, out)
            }
        }
        _ => {}
    }
}
fn line_bounds(e: geo::Line<f64>) -> AABB<[f64; 2]> {
    AABB::from_corners(
        [e.start.x.min(e.end.x), e.start.y.min(e.end.y)],
        [e.start.x.max(e.end.x), e.start.y.max(e.end.y)],
    )
}
fn key(p: geo::Coord<f64>) -> (u64, u64) {
    (
        if p.x == 0. { 0 } else { p.x.to_bits() },
        if p.y == 0. { 0 } else { p.y.to_bits() },
    )
}
fn add_intersections(a: geo::Line<f64>, b: geo::Line<f64>, mut f: impl FnMut(geo::Coord<f64>)) {
    use geo::line_intersection::{LineIntersection, line_intersection};
    match line_intersection(a, b) {
        Some(LineIntersection::SinglePoint { intersection, .. }) => f(intersection),
        Some(LineIntersection::Collinear { intersection }) => {
            f(intersection.start);
            f(intersection.end);
        }
        None => {}
    }
}
fn union_lines(lines: &[&geo::LineString<f64>]) -> Vec<geo::LineString<f64>> {
    let edges: Vec<_> = lines
        .iter()
        .enumerate()
        .flat_map(|(part, line)| line.lines().enumerate().map(move |(i, e)| (part, i, e)))
        .collect();
    let index = RTree::bulk_load(
        edges
            .iter()
            .enumerate()
            .map(|(i, (_, _, e))| Entry {
                bounds: line_bounds(*e),
                value: i,
            })
            .collect(),
    );
    let mut nodes = BTreeSet::new();
    for l in lines {
        for p in l.0.first().into_iter().chain(l.0.last()) {
            nodes.insert(key(*p));
        }
    }
    let mut splits = vec![Vec::new(); edges.len()];
    for (i, (part, pos, e)) in edges.iter().enumerate() {
        splits[i].extend([e.start, e.end]);
        for hit in index.locate_in_envelope_intersecting(line_bounds(*e)) {
            let j = hit.value;
            if j <= i {
                continue;
            }
            let (p2, pos2, e2) = edges[j];
            if *part == p2 && pos.abs_diff(pos2) == 1 {
                continue;
            }
            add_intersections(*e, e2, |p| {
                nodes.insert(key(p));
                splits[i].push(p);
                splits[j].push(p);
            });
        }
    }
    let mut seen = HashSet::default();
    let mut out = Vec::new();
    let mut path = Vec::new();
    let mut previous = None;
    for ((part, _, edge), mut points) in edges.into_iter().zip(splits) {
        if previous != Some(part) {
            if path.len() > 1 {
                out.push(geo::LineString(std::mem::take(&mut path)));
            }
            path.clear();
        }
        previous = Some(part);
        let dx = edge.end.x - edge.start.x;
        let dy = edge.end.y - edge.start.y;
        points.sort_by(|a, b| {
            let t = |p: geo::Coord| {
                if dx.abs() >= dy.abs() {
                    (p.x - edge.start.x) / dx
                } else {
                    (p.y - edge.start.y) / dy
                }
            };
            t(*a).total_cmp(&t(*b))
        });
        points.dedup_by_key(|p| key(*p));
        for p in points.windows(2) {
            let a = key(p[0]);
            let b = key(p[1]);
            if a == b {
                continue;
            }
            let k = if a < b { (a, b) } else { (b, a) };
            if !seen.insert(k) {
                if path.len() > 1 {
                    out.push(geo::LineString(std::mem::take(&mut path)));
                }
                continue;
            }
            if path.last() != Some(&p[0]) {
                if path.len() > 1 {
                    out.push(geo::LineString(std::mem::take(&mut path)));
                }
                path.clear();
                path.push(p[0]);
            }
            path.push(p[1]);
            if nodes.contains(&b) {
                if path.len() > 1 {
                    out.push(geo::LineString(std::mem::take(&mut path)));
                }
                path.push(p[1]);
            }
        }
    }
    if path.len() > 1 {
        out.push(geo::LineString(path));
    }
    out
}
#[derive(Clone)]
struct Entry<T> {
    bounds: AABB<[f64; 2]>,
    value: T,
}
impl<T> RTreeObject for Entry<T> {
    type Envelope = AABB<[f64; 2]>;
    fn envelope(&self) -> Self::Envelope {
        self.bounds
    }
}
pub struct STRtree<T: Copy> {
    entries: Vec<Entry<T>>,
    tree: OnceLock<RTree<Entry<T>>>,
}
impl<T: Copy> STRtree<T> {
    pub fn with_capacity(capacity: usize) -> Result<Self> {
        Ok(Self {
            entries: Vec::with_capacity(capacity),
            tree: OnceLock::new(),
        })
    }
    pub fn insert(&mut self, g: &Geometry, value: T) {
        self.entries.push(Entry {
            bounds: g.bounds(),
            value,
        });
        self.tree.take();
    }
    pub fn query(&self, g: &Geometry, mut f: impl FnMut(&T)) {
        for hit in self
            .tree
            .get_or_init(|| RTree::bulk_load(self.entries.clone()))
            .locate_in_envelope_intersecting(g.bounds())
        {
            f(&hit.value);
        }
    }
}

// geo 0.33's ring validation compares every segment pair. Index the same
// robust intersection predicate so detailed catchments do not take quadratic time.
fn valid_ring(ring: &geo::LineString<f64>) -> bool {
    let mut deduplicated;
    let ring = if ring.0.windows(2).any(|p| p[0] == p[1]) {
        deduplicated = ring.clone();
        deduplicated.0.dedup();
        &deduplicated
    } else {
        ring
    };
    let edges: Vec<_> = ring.lines().collect();
    if ring.0.len() < 4 || ring.0.first() != ring.0.last() {
        return false;
    }
    let mut distinct = Vec::with_capacity(3);
    for point in &ring.0 {
        let k = key(*point);
        if !distinct.contains(&k) {
            distinct.push(k);
            if distinct.len() == 3 {
                break;
            }
        }
    }
    if distinct.len() < 3 {
        return false;
    }
    let mut sum = [0., 0.];
    let mut lower = [f64::INFINITY; 2];
    let mut upper = [f64::NEG_INFINITY; 2];
    let bounds: Vec<_> = edges
        .iter()
        .map(|e| {
            let lo = [e.start.x.min(e.end.x), e.start.y.min(e.end.y)];
            let hi = [e.start.x.max(e.end.x), e.start.y.max(e.end.y)];
            for k in 0..2 {
                sum[k] += hi[k] - lo[k];
                lower[k] = lower[k].min(lo[k]);
                upper[k] = upper[k].max(hi[k]);
            }
            (lo, hi)
        })
        .collect();
    let density = |k: usize| {
        if upper[k] > lower[k] {
            sum[k] / (upper[k] - lower[k])
        } else {
            f64::INFINITY
        }
    };
    let axis = usize::from(density(1) < density(0));
    let other = 1 - axis;
    let mut order: Vec<_> = (0..edges.len()).collect();
    order.sort_unstable_by(|&i, &j| bounds[i].0[axis].total_cmp(&bounds[j].0[axis]));
    let mut candidates = 0usize;
    for (position, &i) in order.iter().enumerate() {
        for &j in &order[position + 1..] {
            if bounds[j].0[axis] > bounds[i].1[axis] {
                break;
            }
            candidates += 1;
            // Retain the indexed bound for adversarial or dense coordinate ranges.
            if candidates > edges.len().saturating_mul(64) {
                return valid_ring_indexed(&edges);
            }
            if bounds[i].1[other] < bounds[j].0[other] || bounds[j].1[other] < bounds[i].0[other] {
                continue;
            }
            let (a, b) = (edges[i], edges[j]);
            let adjacent = i.abs_diff(j) == 1 || i.min(j) == 0 && i.max(j) + 1 == edges.len();
            if adjacent {
                if adjacent_overlap(a, b) {
                    return false;
                }
            } else if a.intersects(&b) {
                return false;
            }
        }
    }
    true
}
// Consecutive nonzero edges already share an endpoint. Match the two nontrivial
// orientation tests of line_intersection before accepting a collinear overlap.
fn adjacent_overlap(a: geo::Line<f64>, b: geo::Line<f64>) -> bool {
    use geo::{Kernel, Orientation, kernels::RobustKernel};
    let positive = a.start.x.min(a.end.x).max(b.start.x.min(b.end.x))
        < a.start.x.max(a.end.x).min(b.start.x.max(b.end.x))
        || a.start.y.min(a.end.y).max(b.start.y.min(b.end.y))
            < a.start.y.max(a.end.y).min(b.start.y.max(b.end.y));
    if !positive {
        return false;
    }
    let shared = if a.start == b.start || a.start == b.end {
        a.start
    } else {
        a.end
    };
    let other_a = if a.start == shared { a.end } else { a.start };
    let other_b = if b.start == shared { b.end } else { b.start };
    RobustKernel::orient2d(a.start, a.end, other_b) == Orientation::Collinear
        && RobustKernel::orient2d(b.start, b.end, other_a) == Orientation::Collinear
}
fn valid_ring_indexed(edges: &[geo::Line<f64>]) -> bool {
    let index = RTree::bulk_load(
        edges
            .iter()
            .enumerate()
            .map(|(i, e)| Entry {
                bounds: line_bounds(*e),
                value: i,
            })
            .collect(),
    );
    for (i, a) in edges.iter().enumerate() {
        for hit in index.locate_in_envelope_intersecting(line_bounds(*a)) {
            let j = hit.value;
            if j <= i {
                continue;
            }
            let b = edges[j];
            if j == i + 1 || (i == 0 && j + 1 == edges.len()) {
                if adjacent_overlap(*a, b) {
                    return false;
                }
            } else if a.intersects(&b) {
                return false;
            }
        }
    }
    true
}
fn valid_polygon(p: &geo::Polygon<f64>) -> bool {
    use geo::{PreparedGeometry, coordinate_position::CoordPos, dimensions::Dimensions};
    if !std::iter::once(p.exterior())
        .chain(p.interiors())
        .all(valid_ring)
    {
        return false;
    }
    if p.interiors().is_empty() {
        return true;
    }
    let outer = geo::Polygon::new(p.exterior().clone(), vec![]);
    let outer_boundary = boundary_index(&outer);
    let outer_points = OnceLock::new();
    let prepared_outer = OnceLock::new();
    let holes: Vec<_> = p
        .interiors()
        .iter()
        .map(|ring| geo::Polygon::new(ring.clone(), vec![]))
        .collect();
    let index = polygon_index(&holes);
    let mut contacts = HashMap::default();
    for (i, hole) in holes.iter().enumerate() {
        match boundary_relation(&outer_boundary, hole) {
            BoundaryRelation::Simple(contact) => {
                let point = probe(hole, contact);
                let contains = if p.interiors().len() < 4 {
                    outer.contains(&point)
                } else {
                    outer_points
                        .get_or_init(|| {
                            geo::indexed::IntervalTreeMultiPolygon::new(&geo::MultiPolygon(vec![
                                outer.clone(),
                            ]))
                        })
                        .contains(&point)
                };
                if !contains {
                    return false;
                }
                if let Some(point) = contact {
                    record_contact(point, 0, i + 1, &mut contacts);
                }
            }
            BoundaryRelation::Complex => {
                let relation = {
                    prepared_outer
                        .get_or_init(|| PreparedGeometry::from(&outer))
                        .relate(hole)
                };
                if !relation.is_contains()
                    || relation.get(CoordPos::OnBoundary, CoordPos::OnBoundary)
                        == Dimensions::OneDimensional
                {
                    return false;
                }
                if relation.get(CoordPos::OnBoundary, CoordPos::OnBoundary)
                    == Dimensions::ZeroDimensional
                {
                    ring_contacts(&outer_boundary, hole.exterior(), 0, i + 1, &mut contacts);
                }
            }
        }
        let hole_boundary = OnceLock::new();
        for hit in index.locate_in_envelope_intersecting(polygon_bounds(hole)) {
            let j = hit.value;
            if j <= i {
                continue;
            }
            let other = &holes[j];
            let boundary = hole_boundary.get_or_init(|| boundary_index(hole));
            if let BoundaryRelation::Simple(contact) = boundary_relation(boundary, other) {
                if hole.contains(&probe(other, contact)) || other.contains(&probe(hole, contact)) {
                    return false;
                }
                if let Some(point) = contact {
                    record_contact(point, i + 1, j + 1, &mut contacts);
                }
                continue;
            }
            let relation = { hole.relate(other) };
            if relation.get(CoordPos::Inside, CoordPos::Inside) == Dimensions::TwoDimensional
                || relation.get(CoordPos::OnBoundary, CoordPos::OnBoundary)
                    == Dimensions::OneDimensional
            {
                return false;
            }
            if relation.get(CoordPos::OnBoundary, CoordPos::OnBoundary)
                == Dimensions::ZeroDimensional
            {
                ring_contacts(boundary, other.exterior(), i + 1, j + 1, &mut contacts);
            }
        }
    }
    // A cycle of ring/contact incidences disconnects the polygon interior.
    let mut parents: Vec<_> = (0..=p.interiors().len()).collect();
    fn root(parents: &mut [usize], mut node: usize) -> usize {
        while parents[node] != node {
            parents[node] = parents[parents[node]];
            node = parents[node];
        }
        node
    }
    for rings in contacts.into_values() {
        let node = parents.len();
        parents.push(node);
        for ring in rings {
            let a = root(&mut parents, node);
            let b = root(&mut parents, ring);
            if a == b {
                return false;
            }
            parents[b] = a;
        }
    }
    true
}
fn record_contact(
    point: geo::Coord<f64>,
    ai: usize,
    bi: usize,
    contacts: &mut HashMap<(u64, u64), Vec<usize>>,
) {
    let rings = contacts.entry(key(point)).or_default();
    for i in [ai, bi] {
        if !rings.contains(&i) {
            rings.push(i);
        }
    }
}
fn ring_contacts(
    index: &RTree<Entry<geo::Line<f64>>>,
    b: &geo::LineString<f64>,
    ai: usize,
    bi: usize,
    contacts: &mut HashMap<(u64, u64), Vec<usize>>,
) {
    for line in b.lines() {
        for hit in index.locate_in_envelope_intersecting(line_bounds(line)) {
            add_intersections(hit.value, line, |point| {
                let rings = contacts.entry(key(point)).or_default();
                for i in [ai, bi] {
                    if !rings.contains(&i) {
                        rings.push(i);
                    }
                }
            });
        }
    }
}
fn boundary_index(p: &geo::Polygon<f64>) -> RTree<Entry<geo::Line<f64>>> {
    use geo::LinesIter;
    RTree::bulk_load(
        p.lines_iter()
            .filter(|line| line.start != line.end)
            .map(|line| Entry {
                bounds: line_bounds(line),
                value: line,
            })
            .collect(),
    )
}
enum BoundaryRelation {
    Simple(Option<geo::Coord<f64>>),
    Complex,
}
// Disjoint simple closed boundaries, or a single exact point of contact, cannot
// exchange inside/outside without another intersection. Keep full DE-9IM for
// crossings, shared arcs, multiple contacts, and numerically ambiguous contacts.
fn boundary_relation(
    index: &RTree<Entry<geo::Line<f64>>>,
    p: &geo::Polygon<f64>,
) -> BoundaryRelation {
    use geo::{
        Kernel, LinesIter, Orientation,
        kernels::RobustKernel,
        line_intersection::{LineIntersection, line_intersection},
    };
    let mut contact = None;
    for line in p.lines_iter() {
        for hit in index.locate_in_envelope_intersecting(line_bounds(line)) {
            let point = match line_intersection(hit.value, line) {
                None => continue,
                Some(LineIntersection::SinglePoint {
                    intersection,
                    is_proper: false,
                }) => intersection,
                Some(LineIntersection::Collinear { intersection })
                    if intersection.start == intersection.end =>
                {
                    intersection.start
                }
                _ => return BoundaryRelation::Complex,
            };
            if RobustKernel::orient2d(hit.value.start, hit.value.end, point)
                != Orientation::Collinear
                || RobustKernel::orient2d(line.start, line.end, point) != Orientation::Collinear
            {
                return BoundaryRelation::Complex;
            }
            if contact.is_some_and(|previous| previous != point) {
                return BoundaryRelation::Complex;
            }
            contact = Some(point);
        }
    }
    BoundaryRelation::Simple(contact)
}
fn probe(p: &geo::Polygon<f64>, contact: Option<geo::Coord<f64>>) -> geo::Point<f64> {
    p.exterior()
        .0
        .iter()
        .copied()
        .find(|point| Some(*point) != contact)
        .expect("validated nondegenerate ring")
        .into()
}
fn polygon_bounds(p: &geo::Polygon<f64>) -> AABB<[f64; 2]> {
    let bounds = p.bounding_rect().expect("validated nonempty polygon");
    AABB::from_corners(
        [bounds.min().x, bounds.min().y],
        [bounds.max().x, bounds.max().y],
    )
}
fn polygon_index(polygons: &[geo::Polygon<f64>]) -> RTree<Entry<usize>> {
    RTree::bulk_load(
        polygons
            .iter()
            .enumerate()
            .map(|(i, p)| Entry {
                bounds: polygon_bounds(p),
                value: i,
            })
            .collect(),
    )
}
fn valid_geometry(g: &geo::Geometry<f64>) -> bool {
    match g {
        geo::Geometry::Polygon(p) => valid_polygon(p),
        geo::Geometry::MultiPolygon(ps) => {
            if !ps.0.iter().all(valid_polygon) {
                return false;
            }
            use geo::{coordinate_position::CoordPos, dimensions::Dimensions};
            let index = polygon_index(&ps.0);
            for (i, p) in ps.0.iter().enumerate() {
                let boundary = OnceLock::new();
                for hit in index.locate_in_envelope_intersecting(polygon_bounds(p)) {
                    if hit.value <= i {
                        continue;
                    }
                    let other = &ps.0[hit.value];
                    if let BoundaryRelation::Simple(contact) =
                        boundary_relation(boundary.get_or_init(|| boundary_index(p)), other)
                    {
                        if p.contains(&probe(other, contact)) || other.contains(&probe(p, contact))
                        {
                            return false;
                        }
                        continue;
                    }
                    let r = { p.relate(other) };
                    if r.get(CoordPos::Inside, CoordPos::Inside) == Dimensions::TwoDimensional
                        || r.get(CoordPos::OnBoundary, CoordPos::OnBoundary)
                            == Dimensions::OneDimensional
                    {
                        return false;
                    }
                }
            }
            true
        }
        geo::Geometry::LineString(l) => {
            l.0.is_empty() || l.0.iter().any(|p| Some(p) != l.0.first())
        }
        geo::Geometry::MultiLineString(ls) => {
            ls.0.iter()
                .all(|l| l.0.is_empty() || l.0.iter().any(|p| Some(p) != l.0.first()))
        }
        geo::Geometry::GeometryCollection(gs) => gs.0.iter().all(valid_geometry),
        _ => true,
    }
}

/// Floating-coordinate polygon union. Node original boundaries and retain edges
/// with union interior on just their left side; trace those edges into rings.
/// This preserves original vertices, including nearly collinear vertices that
/// fixed-precision overlay would remove and that matter to exact topology.
fn union_polygons(polygons: &[&geo::Polygon<f64>]) -> Result<geo::MultiPolygon<f64>> {
    use geo::{Area, LinesIter, Orient, indexed::IntervalTreeMultiPolygon};
    let polygons: Vec<_> = polygons
        .iter()
        .map(|p| p.orient(geo::orient::Direction::Default))
        .collect();
    let bounds = RTree::bulk_load(
        polygons
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                p.bounding_rect().map(|r| Entry {
                    bounds: AABB::from_corners([r.min().x, r.min().y], [r.max().x, r.max().y]),
                    value: i,
                })
            })
            .collect(),
    );
    let containment: Vec<_> = polygons
        .iter()
        .map(|p| IntervalTreeMultiPolygon::new(&geo::MultiPolygon(vec![p.clone()])))
        .collect();
    // Cancel exactly shared interior edges before constructing the noding index.
    let mut originals = HashMap::default();
    let mut internal = HashSet::default();
    for (owner, p) in polygons.iter().enumerate() {
        for edge in p.lines_iter().filter(|e| e.start != e.end) {
            let k = (key(edge.start), key(edge.end));
            if originals.contains_key(&(k.1, k.0)) {
                internal.insert(k);
                internal.insert((k.1, k.0));
            }
            originals.entry(k).or_insert((owner, edge));
        }
    }
    let edges: Vec<_> = originals
        .into_iter()
        .filter(|(k, _)| !internal.contains(k))
        .map(|(_, v)| v)
        .collect();
    let index = RTree::bulk_load(
        edges
            .iter()
            .enumerate()
            .map(|(i, (_, e))| Entry {
                bounds: line_bounds(*e),
                value: i,
            })
            .collect(),
    );
    let mut splits: Vec<Vec<geo::Coord<f64>>> =
        edges.iter().map(|(_, e)| vec![e.start, e.end]).collect();
    for (i, (_, a)) in edges.iter().enumerate() {
        for hit in index.locate_in_envelope_intersecting(line_bounds(*a)) {
            if hit.value <= i || edges[hit.value].0 == edges[i].0 {
                continue;
            }
            add_intersections(*a, edges[hit.value].1, |p| {
                splits[i].push(p);
                splits[hit.value].push(p);
            });
        }
    }
    let mut candidates: HashMap<_, (usize, geo::Coord<f64>, geo::Coord<f64>)> = HashMap::default();
    let mut both = HashSet::default();
    for ((owner, edge), mut points) in edges.into_iter().zip(splits) {
        let dx = edge.end.x - edge.start.x;
        let dy = edge.end.y - edge.start.y;
        let t = |p: geo::Coord| {
            if dx.abs() >= dy.abs() {
                (p.x - edge.start.x) / dx
            } else {
                (p.y - edge.start.y) / dy
            }
        };
        points.sort_by(|a, b| t(*a).total_cmp(&t(*b)));
        points.dedup_by_key(|p| key(*p));
        for pair in points.windows(2) {
            let a = key(pair[0]);
            let b = key(pair[1]);
            if a == b {
                continue;
            }
            if candidates.contains_key(&(b, a)) {
                both.insert((a, b));
                both.insert((b, a));
            }
            candidates
                .entry((a, b))
                .or_insert((owner, pair[0], pair[1]));
        }
    }
    let mut boundary = Vec::new();
    for ((a, b), (owner, start, end)) in candidates {
        if both.contains(&(a, b)) {
            continue;
        }
        let mid = geo::Point::new(
            start.x + (end.x - start.x) * 0.5,
            start.y + (end.y - start.y) * 0.5,
        );
        if bounds
            .locate_in_envelope_intersecting(AABB::from_point([mid.x(), mid.y()]))
            .any(|candidate| {
                candidate.value != owner && containment[candidate.value].contains(&mid)
            })
        {
            continue;
        }
        boundary.push((start, end));
    }
    // Stable traversal and component ordering independent of hash randomization.
    boundary.sort_by(|(a, b), (c, d)| {
        a.x.total_cmp(&c.x)
            .then(a.y.total_cmp(&c.y))
            .then(b.x.total_cmp(&d.x))
            .then(b.y.total_cmp(&d.y))
    });
    let mut outgoing: HashMap<_, Vec<usize>> = HashMap::default();
    for (i, (a, _)) in boundary.iter().enumerate() {
        outgoing.entry(key(*a)).or_default().push(i);
    }
    let mut used = vec![false; boundary.len()];
    let mut shells = Vec::new();
    let mut holes = Vec::new();
    for first in 0..boundary.len() {
        if used[first] {
            continue;
        }
        let origin = boundary[first].0;
        let mut ring = vec![origin];
        let mut current = first;
        loop {
            ensure!(!used[current], "Polygon union encountered an open boundary");
            used[current] = true;
            let (a, b) = boundary[current];
            ring.push(b);
            if key(b) == key(origin) {
                break;
            }
            let reverse = (a.y - b.y).atan2(a.x - b.x);
            current = *outgoing
                .get(&key(b))
                .context("Polygon union boundary is not noded")?
                .iter()
                .filter(|&&i| !used[i])
                .min_by(|&&i, &&j| {
                    let angle = |i: usize| {
                        let (_, c) = boundary[i];
                        (reverse - (c.y - b.y).atan2(c.x - b.x)).rem_euclid(std::f64::consts::TAU)
                    };
                    angle(i).total_cmp(&angle(j))
                })
                .context("Polygon union boundary cannot close")?;
        }
        // A boundary can revisit a point where a hole touches its shell.
        // Split the walk into simple rings instead of publishing a self-touch.
        let mut chain: Vec<geo::Coord<f64>> = Vec::new();
        let mut positions = HashMap::default();
        for point in ring {
            if let Some(&position) = positions.get(&key(point)) {
                let mut cycle = chain[position..].to_vec();
                cycle.push(point);
                let ring = geo::LineString(cycle);
                let area = geo::Polygon::new(ring.clone(), vec![]).signed_area();
                if area > 0. {
                    shells.push(geo::Polygon::new(ring, vec![]));
                } else if area < 0. {
                    holes.push(ring);
                }
                for p in &chain[position + 1..] {
                    positions.remove(&key(*p));
                }
                chain.truncate(position + 1);
            } else {
                positions.insert(key(point), chain.len());
                chain.push(point);
            }
        }
    }
    for hole in holes {
        let point = geo::Point(hole.0[0]);
        let shell = shells
            .iter()
            .enumerate()
            .filter(|(_, p)| p.intersects(&point))
            .min_by(|(_, a), (_, b)| a.unsigned_area().total_cmp(&b.unsigned_area()))
            .map(|(i, _)| i)
            .context("Union hole lacks an exterior ring")?;
        shells[shell].interiors_push(hole);
    }
    Ok(geo::MultiPolygon(shells))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disjoint_boundaries_preserve_holes_islands_and_concave_exteriors() -> Result<()> {
        for (wkt, valid) in [
            (
                "MULTIPOLYGON (((0 0,10 0,10 10,0 10,0 0),(2 2,8 2,8 8,2 8,2 2)),((3 3,4 3,4 4,3 4,3 3)))",
                true,
            ),
            (
                "MULTIPOLYGON (((0 0,10 0,10 10,0 10,0 0)),((3 3,4 3,4 4,3 4,3 3)))",
                false,
            ),
            (
                "MULTIPOLYGON (((0 0,8 0,8 2,2 2,2 8,0 8,0 0)),((4 4,6 4,6 6,4 6,4 4)))",
                true,
            ),
            (
                "POLYGON ((0 0,8 0,8 2,2 2,2 8,0 8,0 0),(4 4,6 4,6 6,4 6,4 4))",
                false,
            ),
        ] {
            assert_eq!(Geometry::new_from_wkt(wkt)?.is_valid()?, valid, "{wkt}");
        }
        Ok(())
    }

    #[test]
    fn indexed_validity_keeps_disjoint_parts_and_rejects_late_overlap() -> Result<()> {
        let polygons: Vec<_> = (0..100)
            .map(|i| {
                geo::Rect::new(
                    geo::coord! {x:i as f64*3.,y:0.},
                    geo::coord! {x:i as f64*3.+1.,y:1.},
                )
                .to_polygon()
            })
            .collect();
        let mut geometry = Geometry(geo::MultiPolygon(polygons).into());
        assert!(geometry.is_valid()?);
        let geo::Geometry::MultiPolygon(parts) = &mut geometry.0 else {
            unreachable!()
        };
        parts.0.push(parts.0[99].clone());
        assert!(!geometry.is_valid()?);
        let valid = Geometry::new_from_wkt(
            "POLYGON ((0 0,10 0,10 10,0 10,0 0),(1 1,2 1,2 2,1 2,1 1),(5 5,6 5,6 6,5 6,5 5))",
        )?;
        assert!(valid.is_valid()?);
        let nested = Geometry::new_from_wkt(
            "POLYGON ((0 0,10 0,10 10,0 10,0 0),(1 1,9 1,9 9,1 9,1 1),(5 5,6 5,6 6,5 6,5 5))",
        )?;
        assert!(!nested.is_valid()?);
        Ok(())
    }

    #[test]
    fn adjacent_overlap_matches_full_intersection_at_collinear_ties() {
        for scale in [1., 1e100] {
            let values = [-2., -1., -f64::EPSILON, -0., 0., f64::EPSILON, 1., 2.];
            let shared = geo::coord! {x:0.,y:-0.};
            for &x in &values {
                for &y in &values {
                    for &u in &values {
                        for &v in &values {
                            let a = geo::Line::new(geo::coord! {x:x*scale,y:y*scale}, shared);
                            let b = geo::Line::new(shared, geo::coord! {x:u*scale,y:v*scale});
                            if a.start == a.end || b.start == b.end {
                                continue;
                            }
                            for (a, b) in [
                                (a, b),
                                (b, a),
                                (geo::Line::new(a.end, a.start), b),
                                (a, geo::Line::new(b.end, b.start)),
                            ] {
                                let expected = matches!(geo::line_intersection::line_intersection(a,b),Some(geo::line_intersection::LineIntersection::Collinear{intersection}) if intersection.start!=intersection.end);
                                assert_eq!(adjacent_overlap(a, b), expected, "{a:?} {b:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn union_nodes_crossings_and_dissolves_reversed_overlaps() -> Result<()> {
        let source = Geometry::new_from_wkt(
            "MULTILINESTRING ((0 0, 2 0), (1 -1, 1 1), (2 0, 0 0), (1 0, 3 0))",
        )?;
        let union = source.unary_union()?;
        let expected = Geometry::new_from_wkt(
            "MULTILINESTRING ((0 0, 1 0), (1 0, 2 0), (2 0, 3 0), (1 -1, 1 0), (1 0, 1 1))",
        )?;
        assert!(union.equals(&expected)?);
        assert_eq!(union.length()?, 5.);
        Ok(())
    }
    #[test]
    fn representative_point_prefers_interior_vertices_and_first_ties() -> Result<()> {
        let line = Geometry::new_from_wkt("LINESTRING (0 0, 1 0, 3 0, 4 0)")?;
        let point = line.point_on_surface()?;
        assert_eq!(point.get_x()?, 1.);
        let connected =
            Geometry::new_from_wkt("MULTILINESTRING ((0 0, 1 0), (1 0, 2 0))")?.unary_union()?;
        assert_eq!(connected.point_on_surface()?.get_x()?, 1.);
        Ok(())
    }
    #[test]
    fn polygon_interior_must_remain_connected() -> Result<()> {
        let disconnected =
            Geometry::new_from_wkt("POLYGON ((0 0,10 0,10 10,0 10,0 0),(5 0,10 5,5 8,2 5,5 0))")?;
        assert!(!disconnected.is_valid()?);
        let touching =
            Geometry::new_from_wkt("POLYGON ((0 0,10 0,10 10,0 10,0 0),(5 0,8 5,5 8,2 5,5 0))")?;
        assert!(touching.is_valid()?);
        Ok(())
    }
    #[test]
    fn polygon_union_restores_original_floating_vertices() -> Result<()> {
        let source = Geometry::new_from_wkt(
            "MULTIPOLYGON (((0.1234567890123 0, 1.1234567890123 0, 1.1234567890123 1, 0.1234567890123 1, 0.1234567890123 0)), ((1.1234567890123 0, 2.1234567890123 0, 2.1234567890123 1, 1.1234567890123 1, 1.1234567890123 0)))",
        )?;
        let expected = Geometry::new_from_wkt(
            "POLYGON ((0.1234567890123 0, 2.1234567890123 0, 2.1234567890123 1, 0.1234567890123 1, 0.1234567890123 0))",
        )?;
        assert!(source.unary_union()?.equals(&expected)?);
        Ok(())
    }
}
