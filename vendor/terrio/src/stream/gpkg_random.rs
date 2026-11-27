//! Stable GeoPackage row locators for bounded random-access embedding applications.
use super::*;
#[derive(Debug, Clone, Copy)]
/// Stable physical row and original scan ordinal.
pub struct GpkgLocator {
    /// Signed SQLite rowid.
    pub rowid: i64,
    /// Zero-based row order before filtering.
    pub ordinal: i64,
}
/// Bounded leaf-page scan state.
pub struct GpkgCursor {
    cursor: sqlite::Cursor,
    pending: VecDeque<(i64, Vec<u8>)>,
    ordinal: i64,
}
/// Read-only, page-backed GeoPackage layer and random-access row lookup.
pub struct GpkgRandomReader {
    db: sqlite::FileDb,
    def: gpkg_read::LayerDef,
    root: u32,
    columns: usize,
    rowid_col: Option<usize>,
    header: Layer,
    geometry_type: u32,
}
impl GpkgRandomReader {
    /// Enumerate vector layer names without loading their features.
    pub fn layer_names(path: &str) -> Result<Vec<String>> {
        let db = sqlite::FileDb::open(path)?;
        Ok(gpkg_read::contents(&db)?
            .0
            .into_iter()
            .map(|c| c.name)
            .collect())
    }
    /// Open the named vector layer and its schema.
    pub fn open(path: &str, name: &str) -> Result<Self> {
        let db = sqlite::FileDb::open(path)?;
        let (layers, _) = gpkg_read::contents(&db)?;
        let c = layers
            .iter()
            .find(|c| c.name == name)
            .ok_or_else(|| Error::InvalidArgument(format!("GeoPackage layer {name} missing")))?;
        let def = gpkg_read::layer_def(&db, c)?;
        let (root, sql) = db.table_root(&c.name)?;
        let columns = crate::drivers::sqlite::column_types(&sql).len();
        let rowid_col = crate::drivers::sqlite::rowid_column(&sql);
        let header = crate::dataset::fix_layer(def.layer.clone(), path, VectorDriver::GPKG);
        use crate::drivers::vector::gpkg_read::Tables;
        let mut geometry_type = header.geom_type.map_or(0, |g| g.wkb_type());
        if let Some(table) = db.optional_table("gpkg_geometry_columns")?
            && let Some(row) = table.rows.iter().find(|r| {
                table
                    .get(r, "table_name")
                    .and_then(crate::drivers::sqlite::Value::as_str)
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
        {
            if table
                .get(row, "z")
                .and_then(crate::drivers::sqlite::Value::as_i64)
                .is_some_and(|v| v != 0)
            {
                geometry_type += 1000;
            }
            if table
                .get(row, "m")
                .and_then(crate::drivers::sqlite::Value::as_i64)
                .is_some_and(|v| v != 0)
            {
                geometry_type += 2000;
            }
        }
        Ok(Self {
            db,
            def,
            root,
            columns,
            rowid_col,
            header,
            geometry_type,
        })
    }
    /// Layer header, without features.
    pub fn layer(&self) -> &Layer {
        &self.header
    }
    /// Declared ISO geometry type, including Z/M dimensions.
    pub fn geometry_type(&self) -> u32 {
        self.geometry_type
    }
    /// Declared field type, including integer widths and subtypes.
    pub fn ogr_type(&self, i: usize) -> OgrType {
        crate::dataset::typed_field(None, &self.header, i)
    }
    /// Begin a scan in physical rowid order.
    pub fn cursor(&self) -> GpkgCursor {
        GpkgCursor {
            cursor: self.db.cursor(self.root),
            pending: VecDeque::new(),
            ordinal: 0,
        }
    }
    fn decode(&self, loc: GpkgLocator, payload: &[u8], geometry: bool) -> Result<Feature> {
        let mut row =
            sqlite::row_values(&self.db, payload, loc.rowid, self.columns, self.rowid_col)?;
        if !geometry
            && let Some(i) = self.def.geom_col
            && let Some(v) = row.get_mut(i)
        {
            *v = crate::drivers::sqlite::Value::Null;
        }
        self.def
            .feature(&row, loc.ordinal, None)
            .ok_or_else(|| Error::InvalidData("GeoPackage row could not be decoded".into()))
    }
    /// Read the next row and its locator, optionally decoding geometry.
    pub fn next(
        &self,
        scan: &mut GpkgCursor,
        geometry: bool,
    ) -> Result<Option<(GpkgLocator, Feature)>> {
        loop {
            if let Some((rowid, payload)) = scan.pending.pop_front() {
                let loc = GpkgLocator {
                    rowid,
                    ordinal: scan.ordinal,
                };
                scan.ordinal = scan
                    .ordinal
                    .checked_add(1)
                    .ok_or_else(|| Error::InvalidData("Too many GeoPackage rows".into()))?;
                return Ok(Some((loc, self.decode(loc, &payload, geometry)?)));
            }
            match scan.cursor.next_leaf(&self.db)? {
                Some(rows) => scan.pending.extend(rows),
                None => return Ok(None),
            }
        }
    }
    /// Fetch the row at a stable locator.
    pub fn feature(&self, loc: GpkgLocator, geometry: bool) -> Result<Option<Feature>> {
        use crate::drivers::vector::gpkg_read::Tables;
        let Some(payload) = self.db.lookup(self.root, loc.rowid)? else {
            return Ok(None);
        };
        Ok(Some(self.decode(loc, &payload, geometry)?))
    }
}
