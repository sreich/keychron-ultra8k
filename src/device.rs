//! Finding and opening the real keyboard over HID.

use crate::board_def::{BoardDef, parse_number};
use crate::ui;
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
/// PID, else the first device whose PID is one of the definition's products.
/// Without `--pid`, other devices of the vendor are never opened.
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
    if let Some(device) = devices.iter().find(|d| d.product_id == preferred) {
        return Ok(device);
    }
    let known = def.product_pids()?;
    if let Some(device) = devices.iter().find(|d| known.contains(&d.product_id)) {
        return Ok(device);
    }
    let found: Vec<String> = devices
        .iter()
        .map(|d| format!("{:#06x}:{:#06x}", d.vendor_id, d.product_id))
        .collect();
    let wanted: Vec<String> = known.iter().map(|p| format!("{p:#06x}")).collect();
    bail!(
        "none of the connected {:#06x} devices is a {} (found {}; expected PID {}). \
         Pass --pid to open another device anyway.",
        def.vendor_id,
        def.name,
        found.join(", "),
        wanted.join(" or ")
    )
}

/// One line of `scan`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanRow {
    pub vendor_id: u16,
    pub product_id: u16,
    /// Role from the definition, or a note that the device is not this board.
    pub role: String,
    /// The definition lists this PID.
    pub known: bool,
    /// The device the other commands would open with the given `--pid`.
    pub selected: bool,
    pub product: String,
    pub serial: String,
}

/// Serial number exactly as reported; `-` only when it is missing or empty.
pub fn display_serial(serial: Option<&str>) -> String {
    match serial {
        Some(text) if !text.is_empty() => text.to_owned(),
        _ => "-".to_owned(),
    }
}

/// Describe `devices` for `scan`, marking the one `choose` would pick.
pub fn scan_rows(def: &BoardDef, devices: &[KeyboardDeviceInfo], pid: Option<u16>) -> Vec<ScanRow> {
    let chosen = choose(def, devices, pid).ok();
    devices
        .iter()
        .map(|d| {
            let product = def
                .products
                .iter()
                .find(|p| parse_number(&p.pid).ok() == Some(u32::from(d.product_id)));
            ScanRow {
                vendor_id: d.vendor_id,
                product_id: d.product_id,
                role: product.map_or_else(
                    || "other Keychron device (not this board; ignored unless --pid)".to_owned(),
                    |p| p.role.split(';').next().unwrap_or(&p.role).to_owned(),
                ),
                known: product.is_some(),
                selected: chosen.is_some_and(|c| std::ptr::eq(c, d)),
                product: d.product.clone().unwrap_or_else(|| "?".to_owned()),
                serial: display_serial(d.serial_number.as_deref()),
            }
        })
        .collect()
}

fn product_role(def: &BoardDef, pid: u16) -> &str {
    def.products
        .iter()
        .find(|p| parse_number(&p.pid).ok() == Some(u32::from(pid)))
        .map_or("unknown product", |p| {
            p.role.split(';').next().unwrap_or(&p.role)
        })
}

/// `Device: VID:PID (role)` line printed before any write command.
pub fn describe(def: &BoardDef, vendor_id: u16, pid: u16) -> String {
    format!(
        "Device: {vendor_id:04x}:{pid:04x} ({})",
        product_role(def, pid)
    )
}

/// [`describe`] with the label bold and the role in bold cyan.
pub fn describe_styled(def: &BoardDef, vendor_id: u16, pid: u16) -> String {
    format!(
        "{} {vendor_id:04x}:{pid:04x} ({})",
        ui::paint(ui::BOLD, "Device:"),
        ui::paint(ui::BOLD_CYAN, product_role(def, pid))
    )
}

/// An opened keyboard and the PID it was opened on.
pub struct Connection {
    pub api: KeyboardApi,
    pub vendor_id: u16,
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
        vendor_id: device.vendor_id,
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
    fn falls_back_to_other_listed_product_and_honours_pid() {
        let def = BoardDef::embedded().unwrap();
        let devices = [info(0xd028)];
        assert_eq!(choose(&def, &devices, None).unwrap().product_id, 0xd028);
        assert!(choose(&def, &devices, Some(0x12b0)).is_err());
        assert!(choose(&def, &[], None).is_err());
    }

    #[test]
    fn unlisted_device_is_refused_without_pid() {
        let def = BoardDef::embedded().unwrap();
        let devices = [info(0xd026)];
        let err = choose(&def, &devices, None).unwrap_err().to_string();
        assert!(err.contains("0x3434:0xd026"), "{err}");
        assert!(err.contains("--pid"), "{err}");
        assert_eq!(
            choose(&def, &devices, Some(0xd026)).unwrap().product_id,
            0xd026
        );
    }

    #[test]
    fn only_an_empty_serial_is_shown_as_a_dash() {
        assert_eq!(display_serial(None), "-");
        assert_eq!(display_serial(Some("")), "-");
        for exact in ["0000", "0123456789ABCDEF", "A1B2C3"] {
            assert_eq!(display_serial(Some(exact)), exact);
        }
    }

    #[test]
    fn scan_rows_label_unknown_devices_and_mark_the_selected_one() {
        let def = BoardDef::embedded().unwrap();
        let mut receiver = info(0xd026);
        receiver.product = Some("Keychron Link-KM".into());
        receiver.serial_number = Some("0123456789ABCDEF".into());
        let mut board = info(0x12b0);
        board.serial_number = Some("S123".into());
        let devices = [receiver, board];
        let rows = scan_rows(&def, &devices, None);
        assert!(!rows[0].known && !rows[0].selected);
        assert!(
            rows[0]
                .role
                .starts_with("other Keychron device (not this board")
        );
        assert_eq!(rows[0].serial, "0123456789ABCDEF");
        assert_eq!(rows[0].product, "Keychron Link-KM");
        assert!(rows[1].known && rows[1].selected);
        assert_eq!(rows[1].serial, "S123");
        // --pid moves the selection
        let rows = scan_rows(&def, &devices, Some(0xd026));
        assert!(rows[0].selected && !rows[1].selected);
        // nothing is selected when nothing would be opened
        assert!(
            scan_rows(&def, &devices[..1], None)
                .iter()
                .all(|r| !r.selected)
        );
    }

    #[test]
    fn describe_styled_is_describe_with_colour() {
        let def = BoardDef::embedded().unwrap();
        let styled = describe_styled(&def, 0x3434, 0x12b0);
        assert!(styled.contains('\x1b'));
        assert_eq!(ui::strip(&styled), describe(&def, 0x3434, 0x12b0));
        assert!(
            styled.contains("\x1b[1m\x1b[36m"),
            "bold cyan role: {styled:?}"
        );
    }

    #[test]
    fn describe_names_the_role() {
        let def = BoardDef::embedded().unwrap();
        assert!(describe(&def, 0x3434, 0x12b0).starts_with("Device: 3434:12b0 ("));
        assert_eq!(
            describe(&def, 0x3434, 0xd026),
            "Device: 3434:d026 (unknown product)"
        );
    }
}
