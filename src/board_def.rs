//! Board definition: the data file (`boards/*.json`, schema v1) that describes
//! the matrix, key names, gaps, encoders and keycode names of one keyboard.
//!
//! The Q11 Ultra 8K definition is embedded in the binary; `--board FILE`
//! replaces it. See `docs/board-definition.md` for the schema.

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

const EMBEDDED_BOARD: &str = include_str!("../boards/q11-ultra-8k.json");

#[derive(Debug, Clone, Deserialize)]
pub struct Product {
    pub pid: String,
    pub role: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Firmware {
    pub family: String,
    pub via_protocol: u32,
    pub via_usage_page: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Matrix {
    pub rows: u8,
    pub cols: u8,
    pub macro_row: u8,
    pub macro_slots: u8,
    pub note: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KeyCell {
    pub name: String,
    pub row: u8,
    pub col: u8,
    pub half: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EncoderDef {
    pub id: u8,
    pub click: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Encoders {
    pub left: EncoderDef,
    pub right: EncoderDef,
    pub writes_take_effect: bool,
    pub note: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KeycodeEntry {
    pub value: u16,
    pub name: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KeycodeTables {
    pub standard: Vec<KeycodeEntry>,
    pub zmk: Vec<KeycodeEntry>,
    pub rgb: Vec<KeycodeEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LayerTapEncoding {
    pub mask: String,
    pub prefix: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModTapEncoding {
    pub mask: String,
    pub prefix: String,
    pub mods: Vec<String>,
    pub status: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RangeEncoding {
    pub range: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Encodings {
    pub layer_tap: LayerTapEncoding,
    pub mod_tap: ModTapEncoding,
    #[serde(rename = "macro")]
    pub macro_range: RangeEncoding,
    pub keychron_custom: RangeEncoding,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WatchItem {
    pub value: u16,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize)]
struct RawBoardDef {
    schema: u32,
    id: String,
    name: String,
    vendor_id: String,
    products: Vec<Product>,
    firmware: Firmware,
    matrix: Matrix,
    layers: RawLayers,
    keys: Vec<KeyCell>,
    gaps: Vec<[u8; 2]>,
    wide_keys: BTreeMap<String, Vec<[u8; 2]>>,
    encoders: Encoders,
    keycodes: KeycodeTables,
    encodings: Encodings,
    watchlist: Vec<WatchItem>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawLayers {
    count: u8,
    primary: u8,
    #[serde(rename = "fn")]
    fn_layer: u8,
    roles: BTreeMap<String, String>,
}

/// Layer facts from the definition.
#[derive(Debug, Clone)]
pub struct LayerInfo {
    pub count: u8,
    pub primary: u8,
    pub fn_layer: u8,
    pub roles: BTreeMap<String, String>,
}

/// A validated board definition plus lookup indexes.
#[derive(Debug, Clone)]
pub struct BoardDef {
    pub id: String,
    pub name: String,
    pub vendor_id: u16,
    pub products: Vec<Product>,
    pub firmware: Firmware,
    pub matrix: Matrix,
    pub layers: LayerInfo,
    pub keys: Vec<KeyCell>,
    pub gaps: Vec<(u8, u8)>,
    pub wide_keys: BTreeMap<String, Vec<(u8, u8)>>,
    pub encoders: Encoders,
    pub keycodes: KeycodeTables,
    pub encodings: Encodings,
    pub watchlist: Vec<WatchItem>,
    pub(crate) index: Index,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Index {
    by_name: HashMap<String, (u8, u8)>,
    by_pos: HashMap<(u8, u8), String>,
    pub(crate) standard: HashMap<u16, usize>,
    pub(crate) zmk: HashMap<u16, usize>,
    pub(crate) rgb: HashMap<u16, usize>,
    pub(crate) layer_tap: u16,
    pub(crate) mod_tap: u16,
    pub(crate) macro_range: (u16, u16),
    pub(crate) custom_range: (u16, u16),
}

/// Parse `0x1234` (or plain decimal) into a number.
pub fn parse_number(text: &str) -> Result<u32> {
    let t = text.trim();
    let parsed = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => t.parse::<u32>(),
    };
    parsed.map_err(|e| anyhow!("bad number {text:?}: {e}"))
}

fn parse_u16(text: &str) -> Result<u16> {
    u16::try_from(parse_number(text)?).map_err(|_| anyhow!("{text:?} does not fit in 16 bits"))
}

fn parse_range(text: &str) -> Result<(u16, u16)> {
    let (lo, hi) = text
        .split_once('-')
        .ok_or_else(|| anyhow!("range {text:?} is not LO-HI"))?;
    let (lo, hi) = (parse_u16(lo)?, parse_u16(hi)?);
    ensure!(lo <= hi, "range {text:?} is reversed");
    Ok((lo, hi))
}

fn index_table(entries: &[KeycodeEntry], what: &str) -> Result<HashMap<u16, usize>> {
    let mut map = HashMap::new();
    for (i, e) in entries.iter().enumerate() {
        if map.insert(e.value, i).is_some() {
            bail!("duplicate {what} keycode value {}", e.value);
        }
    }
    Ok(map)
}

impl BoardDef {
    /// The definition compiled into the binary.
    pub fn embedded() -> Result<Self> {
        Self::parse(EMBEDDED_BOARD).context("embedded board definition")
    }

    /// Load a definition from a file (`--board FILE`).
    pub fn from_file(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading board definition {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("board definition {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let raw: RawBoardDef = serde_json::from_str(text)?;
        ensure!(raw.schema == 1, "unsupported board schema {}", raw.schema);
        let mut index = Index::default();
        for k in &raw.keys {
            ensure!(
                k.row < raw.matrix.rows && k.col < raw.matrix.cols,
                "key {} at ({}, {}) is outside the {}x{} matrix",
                k.name,
                k.row,
                k.col,
                raw.matrix.rows,
                raw.matrix.cols
            );
            ensure!(
                index
                    .by_name
                    .insert(k.name.clone(), (k.row, k.col))
                    .is_none(),
                "duplicate key name {}",
                k.name
            );
            ensure!(
                index
                    .by_pos
                    .insert((k.row, k.col), k.name.clone())
                    .is_none(),
                "duplicate key position ({}, {})",
                k.row,
                k.col
            );
        }
        index.standard = index_table(&raw.keycodes.standard, "standard")?;
        index.zmk = index_table(&raw.keycodes.zmk, "zmk")?;
        index.rgb = index_table(&raw.keycodes.rgb, "rgb")?;
        // Only the 0xf000-masked top nibble encodings are supported: the prefix
        // doubles as the comparison value.
        ensure!(
            parse_u16(&raw.encodings.layer_tap.mask)? == 0xf000
                && parse_u16(&raw.encodings.mod_tap.mask)? == 0xe000,
            "layer_tap mask must be 0xf000 and mod_tap mask 0xe000"
        );
        ensure!(
            raw.encodings.mod_tap.mods.len() == 4,
            "mod_tap.mods must name the four mod bits (CTL, SFT, ALT, GUI)"
        );
        index.layer_tap = parse_u16(&raw.encodings.layer_tap.prefix)?;
        index.mod_tap = parse_u16(&raw.encodings.mod_tap.prefix)?;
        index.macro_range = parse_range(&raw.encodings.macro_range.range)?;
        index.custom_range = parse_range(&raw.encodings.keychron_custom.range)?;
        ensure!(
            !raw.products.is_empty(),
            "board definition lists no products"
        );
        ensure!(raw.layers.count > 0, "layers.count must be at least 1");
        ensure!(
            raw.matrix.macro_slots > 0,
            "matrix.macro_slots must be at least 1"
        );
        ensure!(
            raw.matrix.macro_row >= raw.matrix.rows,
            "matrix.macro_row ({}) must be outside the key matrix (rows 0-{})",
            raw.matrix.macro_row,
            raw.matrix.rows.saturating_sub(1)
        );
        let vendor_id = parse_u16(&raw.vendor_id)?;
        let layers = LayerInfo {
            count: raw.layers.count,
            primary: raw.layers.primary,
            fn_layer: raw.layers.fn_layer,
            roles: raw.layers.roles,
        };
        ensure!(
            layers.primary < layers.count && layers.fn_layer < layers.count,
            "primary/fn layer outside the layer count"
        );
        Ok(BoardDef {
            id: raw.id,
            name: raw.name,
            vendor_id,
            products: raw.products,
            firmware: raw.firmware,
            matrix: raw.matrix,
            layers,
            keys: raw.keys,
            gaps: raw.gaps.iter().map(|g| (g[0], g[1])).collect(),
            wide_keys: raw
                .wide_keys
                .into_iter()
                .map(|(k, v)| (k, v.iter().map(|p| (p[0], p[1])).collect()))
                .collect(),
            encoders: raw.encoders,
            keycodes: raw.keycodes,
            encodings: raw.encodings,
            watchlist: raw.watchlist,
            index,
        })
    }

    /// Keymap entries per layer: the matrix plus the macro slots.
    pub fn slots_per_layer(&self) -> usize {
        usize::from(self.matrix.rows) * usize::from(self.matrix.cols)
            + usize::from(self.matrix.macro_slots)
    }

    pub fn product_pids(&self) -> Result<Vec<u16>> {
        self.products.iter().map(|p| parse_u16(&p.pid)).collect()
    }

    /// The first listed product is the preferred (wired) one.
    pub fn preferred_pid(&self) -> Result<u16> {
        parse_u16(
            &self
                .products
                .first()
                .ok_or_else(|| anyhow!("board definition lists no products"))?
                .pid,
        )
    }

    /// `(row, col)` of a physical key name.
    pub fn lookup(&self, name: &str) -> Result<(u8, u8)> {
        self.index.by_name.get(name).copied().ok_or_else(|| {
            anyhow!(
                "unknown physical key {name:?}; valid keys: {}",
                self.all_key_names().join(", ")
            )
        })
    }

    /// Physical key name at `(row, col)`; `None` for gaps and unknown cells.
    pub fn reverse_lookup(&self, row: u8, col: u8) -> Option<&str> {
        self.index.by_pos.get(&(row, col)).map(String::as_str)
    }

    pub fn is_gap(&self, row: u8, col: u8) -> bool {
        self.gaps.contains(&(row, col))
    }

    /// All physical key names, sorted.
    pub fn all_key_names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.keys.iter().map(|k| k.name.as_str()).collect();
        names.sort_unstable();
        names
    }

    /// Key names in a row, left to right.
    pub fn keys_in_row(&self, row: u8) -> Vec<&str> {
        let mut keys: Vec<&KeyCell> = self.keys.iter().filter(|k| k.row == row).collect();
        keys.sort_by_key(|k| k.col);
        keys.into_iter().map(|k| k.name.as_str()).collect()
    }

    /// `{row: [key names left to right]}` for `"left"` or `"right"`.
    pub fn keys_by_half(&self, half: &str) -> BTreeMap<u8, Vec<&str>> {
        let mut rows: BTreeMap<u8, Vec<&KeyCell>> = BTreeMap::new();
        for k in self.keys.iter().filter(|k| k.half == half) {
            rows.entry(k.row).or_default().push(k);
        }
        rows.into_iter()
            .map(|(row, mut keys)| {
                keys.sort_by_key(|k| k.col);
                (row, keys.into_iter().map(|k| k.name.as_str()).collect())
            })
            .collect()
    }

    /// Keys sorted by matrix position (row, then col).
    pub fn keys_by_position(&self) -> Vec<&KeyCell> {
        let mut keys: Vec<&KeyCell> = self.keys.iter().collect();
        keys.sort_by_key(|k| (k.row, k.col));
        keys
    }

    /// Role of a layer from the definition, or `"layer N"`.
    pub fn layer_name(&self, layer: u8) -> String {
        self.layers
            .roles
            .get(&layer.to_string())
            .cloned()
            .unwrap_or_else(|| format!("layer {layer}"))
    }

    /// Check a `(layer, row, col)` address against the definition. Row
    /// `macro_row` addresses the macro slots.
    pub fn check_address(&self, layer: u8, row: u8, col: u8) -> Result<()> {
        ensure!(
            layer < self.layers.count,
            "layer {layer} out of range (0-{})",
            self.layers.count - 1
        );
        if row == self.matrix.macro_row {
            ensure!(
                col < self.matrix.macro_slots,
                "macro slot {col} out of range (0-{})",
                self.matrix.macro_slots - 1
            );
        } else {
            ensure!(
                row < self.matrix.rows,
                "row {row} out of range (0-{}, or {} for macro slots)",
                self.matrix.rows - 1,
                self.matrix.macro_row
            );
            ensure!(
                col < self.matrix.cols,
                "col {col} out of range (0-{})",
                self.matrix.cols - 1
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def() -> BoardDef {
        BoardDef::embedded().unwrap()
    }

    #[test]
    fn matrix_dimensions() {
        let d = def();
        assert_eq!(d.matrix.rows, 6);
        assert_eq!(d.matrix.cols, 17);
        assert_eq!(d.matrix.macro_slots, 10);
        assert_eq!(d.matrix.macro_row, 6);
        assert_eq!(d.layers.count, 4);
        assert_eq!(d.slots_per_layer(), 112);
    }

    #[test]
    fn physical_key_count() {
        let d = def();
        let left = d.keys.iter().filter(|k| k.half == "left").count();
        let right = d.keys.iter().filter(|k| k.half == "right").count();
        assert_eq!(left, 43);
        assert_eq!(right, 48);
        assert_eq!(d.keys.len(), 91);
    }

    #[test]
    fn no_duplicate_positions_and_in_bounds() {
        let d = def();
        let mut seen = std::collections::HashSet::new();
        for k in &d.keys {
            assert!(seen.insert((k.row, k.col)), "duplicate position {}", k.name);
            assert!(k.row < d.matrix.rows && k.col < d.matrix.cols, "{}", k.name);
        }
    }

    #[test]
    fn lookup_valid() {
        let d = def();
        assert_eq!(d.lookup("esc").unwrap(), (0, 1));
        assert_eq!(d.lookup("space_left").unwrap(), (5, 6));
        assert_eq!(d.lookup("knob_right").unwrap(), (0, 16));
    }

    #[test]
    fn lookup_invalid_lists_valid_keys() {
        let err = def().lookup("nonexistent_key").unwrap_err().to_string();
        assert!(err.contains("nonexistent_key") && err.contains("space_left"));
    }

    #[test]
    fn reverse_lookup_and_gaps() {
        let d = def();
        assert_eq!(d.reverse_lookup(0, 1), Some("esc"));
        assert_eq!(d.reverse_lookup(0, 0), Some("knob_left"));
        assert_eq!(d.reverse_lookup(1, 15), None);
        assert!(d.is_gap(1, 15));
        assert!(!d.is_gap(0, 1));
        assert!(d.is_gap(5, 4));
        assert_eq!(d.gaps.len(), 11);
    }

    #[test]
    fn gaps_have_no_key() {
        let d = def();
        for (r, c) in &d.gaps {
            assert_eq!(d.reverse_lookup(*r, *c), None);
        }
    }

    #[test]
    fn keys_in_row_sorted_by_column() {
        let d = def();
        let row0 = d.keys_in_row(0);
        assert!(row0.contains(&"knob_left") && row0.contains(&"esc") && row0.contains(&"f6"));
        let cols: Vec<u8> = row0.iter().map(|k| d.lookup(k).unwrap().1).collect();
        let mut sorted = cols.clone();
        sorted.sort_unstable();
        assert_eq!(cols, sorted);
    }

    #[test]
    fn keys_by_half() {
        let d = def();
        assert!(d.keys_by_half("left")[&0].contains(&"knob_left"));
        assert!(d.keys_by_half("right")[&0].contains(&"knob_right"));
    }

    #[test]
    fn reverse_lookup_inverts_lookup() {
        let d = def();
        for k in &d.keys {
            assert_eq!(d.reverse_lookup(k.row, k.col), Some(k.name.as_str()));
            assert_eq!(d.lookup(&k.name).unwrap(), (k.row, k.col));
        }
    }

    #[test]
    fn all_key_names_sorted() {
        let d = def();
        let names = d.all_key_names();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
        assert_eq!(names.len(), 91);
    }

    #[test]
    fn layer_names() {
        let d = def();
        assert_eq!(d.layers.primary, 2);
        assert_eq!(d.layers.fn_layer, 3);
        assert!(d.layer_name(2).to_lowercase().contains("primary"));
        assert!(d.layer_name(0).to_lowercase().contains("mac"));
        assert!(d.layer_name(1).to_lowercase().contains("mac"));
        assert_eq!(d.layer_name(99), "layer 99");
    }

    #[test]
    fn encoder_ids_are_left_1_right_0() {
        let d = def();
        assert_eq!(d.encoders.left.id, 1);
        assert_eq!(d.encoders.right.id, 0);
        assert!(!d.encoders.writes_take_effect);
    }

    #[test]
    fn products_prefer_wired() {
        let d = def();
        assert_eq!(d.vendor_id, 0x3434);
        assert_eq!(d.preferred_pid().unwrap(), 0x12b0);
        assert_eq!(d.product_pids().unwrap(), vec![0x12b0, 0xd028]);
    }

    #[test]
    fn address_checks() {
        let d = def();
        assert!(d.check_address(3, 5, 16).is_ok());
        assert!(d.check_address(0, 6, 9).is_ok());
        assert!(d.check_address(4, 0, 0).is_err());
        assert!(d.check_address(0, 6, 10).is_err());
        assert!(d.check_address(0, 7, 0).is_err());
        assert!(d.check_address(0, 0, 17).is_err());
    }

    fn with_replaced(from: &str, to: &str) -> Result<BoardDef> {
        assert!(EMBEDDED_BOARD.contains(from), "{from}");
        BoardDef::parse(&EMBEDDED_BOARD.replacen(from, to, 1))
    }

    #[test]
    fn rejects_zero_layers_zero_macro_slots_and_no_products() {
        let err = with_replaced("\"count\": 4", "\"count\": 0").unwrap_err();
        assert!(err.to_string().contains("layers.count"), "{err}");
        let err = with_replaced("\"macro_slots\": 10", "\"macro_slots\": 0").unwrap_err();
        assert!(err.to_string().contains("macro_slots"), "{err}");
        let start = EMBEDDED_BOARD.find("\"products\": [").unwrap();
        let end = start + EMBEDDED_BOARD[start..].find("],").unwrap() + 1;
        let text = format!(
            "{}\"products\": []{}",
            &EMBEDDED_BOARD[..start],
            &EMBEDDED_BOARD[end..]
        );
        let err = BoardDef::parse(&text).unwrap_err();
        assert!(err.to_string().contains("no products"), "{err}");
    }

    #[test]
    fn rejects_macro_row_inside_the_key_matrix() {
        let err = with_replaced("\"macro_row\": 6", "\"macro_row\": 5").unwrap_err();
        assert!(err.to_string().contains("macro_row"), "{err}");
    }

    #[test]
    fn rejects_bad_schema() {
        let text = EMBEDDED_BOARD.replacen("\"schema\": 1", "\"schema\": 2", 1);
        assert!(BoardDef::parse(&text).is_err());
    }
}
