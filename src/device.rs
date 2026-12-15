//! Finding and opening the real keyboard over HID.

use crate::board_def::BoardDef;
use anyhow::{Context, Result, bail};
use qmk_via_api::api::KeyboardApi;
use qmk_via_api::scan::{KeyboardDeviceInfo, scan_keyboards};

const TIMEOUT_MS: i32 = 2000;

/// VIA devices from the definition's vendor.
pub fn scan(def: &BoardDef) -> Result<Vec<KeyboardDeviceInfo>> {
    let devices = scan_keyboards().context("scanning HID devices")?;
    Ok(devices
        .into_iter()
        .filter(|d| d.vendor_id == def.vendor_id)
        .collect())
}

/// Pick the device to open: the requested PID, else the preferred (wired)
/// PID, else the first one found.
pub fn choose<'a>(
    def: &BoardDef,
    devices: &'a [KeyboardDeviceInfo],
    pid: Option<u16>,
) -> Result<&'a KeyboardDeviceInfo> {
    if devices.is_empty() {
        bail!(
            "no {:#06x} keyboard found; is it plugged in and awake?",
            def.vendor_id
        );
    }
    if let Some(pid) = pid {
        return devices
            .iter()
            .find(|d| d.product_id == pid)
            .with_context(|| format!("no device with PID {pid:#06x} found"));
    }
    let preferred = def.preferred_pid()?;
    Ok(devices
        .iter()
        .find(|d| d.product_id == preferred)
        .unwrap_or(&devices[0]))
}

/// An opened keyboard and the PID it was opened on.
pub struct Connection {
    pub api: KeyboardApi,
    pub pid: u16,
}

pub fn connect(def: &BoardDef, pid: Option<u16>) -> Result<Connection> {
    let devices = scan(def)?;
    let device = choose(def, &devices, pid)?;
    let api = KeyboardApi::from_device(device, Some(TIMEOUT_MS)).with_context(|| {
        format!(
            "opening {:#06x}:{:#06x} (HID permissions? see the udev note in the README)",
            device.vendor_id, device.product_id
        )
    })?;
    Ok(Connection {
        api,
        pid: device.product_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(pid: u16) -> KeyboardDeviceInfo {
        KeyboardDeviceInfo {
            vendor_id: 0x3434,
            product_id: pid,
            usage_page: 0xff60,
            manufacturer: None,
            product: None,
            serial_number: None,
        }
    }

    #[test]
    fn prefers_wired_pid() {
        let def = BoardDef::embedded().unwrap();
        let devices = [info(0xd028), info(0x12b0)];
        assert_eq!(choose(&def, &devices, None).unwrap().product_id, 0x12b0);
    }

    #[test]
    fn falls_back_to_first_and_honours_pid() {
        let def = BoardDef::embedded().unwrap();
        let devices = [info(0xd028)];
        assert_eq!(choose(&def, &devices, None).unwrap().product_id, 0xd028);
        assert!(choose(&def, &devices, Some(0x12b0)).is_err());
        assert!(choose(&def, &[], None).is_err());
    }
}
