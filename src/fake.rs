//! In-memory [`Board`] used by the tests; never touches hardware.

use crate::board::Board;
use crate::board_def::BoardDef;
use anyhow::{Result, bail};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

type Address = (u8, u8, u8);

struct State {
    layers: Vec<Vec<Vec<u16>>>,
    macro_slots: Vec<u16>,
    macro_row: u8,
    encoders: HashMap<(u8, u8, bool), u16>,
    macro_bytes: Vec<u8>,
    key_writes: Vec<(u8, u8, u8, u16)>,
    macro_count: u8,
    /// Writes here succeed but do not change the stored value.
    ignored: HashSet<Address>,
    /// Writes here return an error.
    failing: HashSet<Address>,
    /// After a write here, the next read of the address fails once.
    fail_read_after_write: HashSet<Address>,
    armed_read_failures: HashSet<Address>,
}

pub struct FakeBoard {
    state: RefCell<State>,
}

impl FakeBoard {
    /// A blank board (all `KC_NO`) shaped like `def`.
    pub fn new(def: &BoardDef) -> Self {
        let rows = usize::from(def.matrix.rows);
        let cols = usize::from(def.matrix.cols);
        let layers = usize::from(def.layers.count);
        FakeBoard {
            state: RefCell::new(State {
                layers: vec![vec![vec![0; cols]; rows]; layers],
                macro_slots: vec![0; usize::from(def.matrix.macro_slots)],
                macro_row: def.matrix.macro_row,
                encoders: HashMap::new(),
                macro_bytes: Vec::new(),
                key_writes: Vec::new(),
                macro_count: def.matrix.macro_slots,
                ignored: HashSet::new(),
                failing: HashSet::new(),
                fail_read_after_write: HashSet::new(),
                armed_read_failures: HashSet::new(),
            }),
        }
    }

    /// Seed a value directly (does not count as a write).
    pub fn seed_key(&self, layer: u8, row: u8, col: u8, value: u16) {
        let mut s = self.state.borrow_mut();
        let macro_row = s.macro_row;
        if row == macro_row {
            s.macro_slots[usize::from(col)] = value;
        } else {
            s.layers[usize::from(layer)][usize::from(row)][usize::from(col)] = value;
        }
    }

    pub fn seed_encoder(&self, layer: u8, id: u8, clockwise: bool, value: u16) {
        self.state
            .borrow_mut()
            .encoders
            .insert((layer, id, clockwise), value);
    }

    pub fn seed_macro_bytes(&self, bytes: &[u8]) {
        self.state.borrow_mut().macro_bytes = bytes.to_vec();
    }

    pub fn ignore_writes_at(&self, layer: u8, row: u8, col: u8) {
        self.state.borrow_mut().ignored.insert((layer, row, col));
    }

    pub fn fail_writes_at(&self, layer: u8, row: u8, col: u8) {
        self.state.borrow_mut().failing.insert((layer, row, col));
    }

    /// After a write to this address, the next read of it returns an error.
    pub fn fail_next_read_after_write_at(&self, layer: u8, row: u8, col: u8) {
        self.state
            .borrow_mut()
            .fail_read_after_write
            .insert((layer, row, col));
    }

    /// Every `set_key` call so far, in order.
    pub fn key_writes(&self) -> Vec<(u8, u8, u8, u16)> {
        self.state.borrow().key_writes.clone()
    }

    pub fn seed_macro_count(&self, count: u8) {
        self.state.borrow_mut().macro_count = count;
    }
}

fn slot(s: &mut State, layer: u8, row: u8, col: u8) -> Result<&mut u16> {
    if row == s.macro_row {
        match s.macro_slots.get_mut(usize::from(col)) {
            Some(v) => Ok(v),
            None => bail!("fake board: macro slot {col} out of range"),
        }
    } else {
        match s
            .layers
            .get_mut(usize::from(layer))
            .and_then(|l| l.get_mut(usize::from(row)))
            .and_then(|r| r.get_mut(usize::from(col)))
        {
            Some(v) => Ok(v),
            None => bail!("fake board: address {layer}/{row}/{col} out of range"),
        }
    }
}

impl Board for FakeBoard {
    fn get_key(&self, layer: u8, row: u8, col: u8) -> Result<u16> {
        let mut s = self.state.borrow_mut();
        if s.armed_read_failures.remove(&(layer, row, col)) {
            bail!("fake board: injected read failure at {layer}/{row}/{col}");
        }
        Ok(*slot(&mut s, layer, row, col)?)
    }

    fn set_key(&self, layer: u8, row: u8, col: u8, keycode: u16) -> Result<()> {
        let mut s = self.state.borrow_mut();
        let address = (layer, row, col);
        if s.failing.contains(&address) {
            bail!("fake board: injected write failure at {layer}/{row}/{col}");
        }
        s.key_writes.push((layer, row, col, keycode));
        if s.fail_read_after_write.contains(&address) {
            s.armed_read_failures.insert(address);
        }
        if s.ignored.contains(&address) {
            return Ok(());
        }
        *slot(&mut s, layer, row, col)? = keycode;
        Ok(())
    }

    fn layer_count(&self) -> Result<u8> {
        Ok(u8::try_from(self.state.borrow().layers.len())?)
    }

    fn protocol_version(&self) -> Result<u16> {
        Ok(12)
    }

    fn get_encoder(&self, layer: u8, id: u8, clockwise: bool) -> Result<u16> {
        Ok(*self
            .state
            .borrow()
            .encoders
            .get(&(layer, id, clockwise))
            .unwrap_or(&0))
    }

    fn macro_bytes(&self) -> Result<Vec<u8>> {
        Ok(self.state.borrow().macro_bytes.clone())
    }

    fn macro_count(&self) -> Result<u8> {
        Ok(self.state.borrow().macro_count)
    }
}
