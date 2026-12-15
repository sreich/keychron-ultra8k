//! The keyboard operations this tool needs, as a trait so the logic can run
//! against an in-memory fake in tests.
//!
//! Only plain keymap reads/writes, encoder reads/writes and a macro-buffer
//! read exist here. There is deliberately no way to reach the EEPROM-reset,
//! bootloader-jump or macro-write commands of the VIA protocol.

use anyhow::Result;
use qmk_via_api::api::KeyboardApi;

pub trait Board {
    fn get_key(&self, layer: u8, row: u8, col: u8) -> Result<u16>;
    /// Write one keymap entry. Callers must have `--yes` and a snapshot.
    fn set_key(&self, layer: u8, row: u8, col: u8, keycode: u16) -> Result<()>;
    fn layer_count(&self) -> Result<u8>;
    fn protocol_version(&self) -> Result<u16>;
    fn get_encoder(&self, layer: u8, id: u8, clockwise: bool) -> Result<u16>;
    /// Raw encoder write. Not used by any command: on the Q11 Ultra 8K the
    /// value reads back but does not change what the knob sends.
    fn set_encoder(&self, layer: u8, id: u8, clockwise: bool, keycode: u16) -> Result<()>;
    /// The whole macro buffer, macros separated by 0x00.
    fn macro_bytes(&self) -> Result<Vec<u8>>;
}

impl Board for KeyboardApi {
    fn get_key(&self, layer: u8, row: u8, col: u8) -> Result<u16> {
        Ok(KeyboardApi::get_key(self, layer, row, col)?)
    }

    fn set_key(&self, layer: u8, row: u8, col: u8, keycode: u16) -> Result<()> {
        KeyboardApi::set_key(self, layer, row, col, keycode)?;
        Ok(())
    }

    fn layer_count(&self) -> Result<u8> {
        Ok(KeyboardApi::get_layer_count(self)?)
    }

    fn protocol_version(&self) -> Result<u16> {
        Ok(KeyboardApi::get_protocol_version(self)?)
    }

    fn get_encoder(&self, layer: u8, id: u8, clockwise: bool) -> Result<u16> {
        Ok(KeyboardApi::get_encoder_value(self, layer, id, clockwise)?)
    }

    fn set_encoder(&self, layer: u8, id: u8, clockwise: bool, keycode: u16) -> Result<()> {
        KeyboardApi::set_encoder_value(self, layer, id, clockwise, keycode)?;
        Ok(())
    }

    fn macro_bytes(&self) -> Result<Vec<u8>> {
        Ok(KeyboardApi::get_macro_bytes(self)?)
    }
}
