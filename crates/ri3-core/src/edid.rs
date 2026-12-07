//! Make, model and serial from an output's EDID, for matching
//! `[output."<make> <model> <serial>"]` (RFC 0007).
//!
//! Only the base block is read: the manufacturer id, the product code and
//! serial number, and the monitor name and serial string descriptors. A
//! few common manufacturer ids get their name; the rest stay as their
//! three letters, such as `DEL` without the table.

/// What an EDID says about the display.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    pub make: String,
    pub model: String,
    pub serial: String,
}

pub const UNKNOWN: &str = "Unknown";

impl Identity {
    pub fn unknown() -> Self {
        Self {
            make: UNKNOWN.into(),
            model: UNKNOWN.into(),
            serial: UNKNOWN.into(),
        }
    }
}

const HEADER: [u8; 8] = [0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00];

/// Manufacturer ids and the names their makers use.
const VENDORS: &[(&str, &str)] = &[
    ("ACR", "Acer Technologies"),
    ("AOC", "AOC"),
    ("APP", "Apple Computer Inc."),
    ("AUO", "AU Optronics"),
    ("AUS", "ASUSTek Computer Inc."),
    ("BNQ", "BenQ Corporation"),
    ("BOE", "BOE"),
    ("CMN", "Chimei Innolux Corporation"),
    ("DEL", "Dell Inc."),
    ("ENC", "Eizo Nanao Corporation"),
    ("GBT", "GIGA-BYTE TECHNOLOGY CO., LTD."),
    ("GSM", "LG Electronics"),
    ("HPN", "HP Inc."),
    ("HWP", "Hewlett Packard"),
    ("IVM", "Iiyama North America"),
    ("LEN", "Lenovo Group Limited"),
    ("LGD", "LG Display"),
    ("MSI", "Micro-Star International"),
    ("NEC", "NEC Corporation"),
    ("PHL", "Philips Consumer Electronics Company"),
    ("SAM", "Samsung Electric Company"),
    ("SDC", "Samsung Display Corp"),
    ("SHP", "Sharp Corporation"),
    ("SNY", "Sony"),
    ("VSC", "ViewSonic Corporation"),
];

/// Reads `edid`; `None` if it is not an EDID.
pub fn parse(edid: &[u8]) -> Option<Identity> {
    if edid.len() < 128 || edid[..8] != HEADER {
        return None;
    }
    let id = u16::from_be_bytes([edid[8], edid[9]]);
    let letter = |shift: u16| char::from(b'A' - 1 + ((id >> shift) & 0x1f) as u8);
    let code: String = [letter(10), letter(5), letter(0)].into_iter().collect();
    let make = VENDORS
        .iter()
        .find(|(c, _)| *c == code)
        .map_or(code.clone(), |(_, name)| (*name).to_owned());
    let product = u16::from_le_bytes([edid[10], edid[11]]);
    let number = u32::from_le_bytes([edid[12], edid[13], edid[14], edid[15]]);

    let mut name = None;
    let mut serial = None;
    for d in edid[54..126].chunks_exact(18) {
        // A display descriptor starts with three zero bytes and its tag.
        if d[..3] != [0, 0, 0] {
            continue;
        }
        let text = descriptor_text(&d[5..18]);
        match d[3] {
            0xfc => name = name.or(text),
            0xff => serial = serial.or(text),
            _ => {}
        }
    }
    Some(Identity {
        make,
        model: name.unwrap_or_else(|| format!("0x{product:04X}")),
        serial: serial.unwrap_or_else(|| {
            if number == 0 {
                UNKNOWN.into()
            } else {
                format!("0x{number:08X}")
            }
        }),
    })
}

/// A descriptor's text: up to 13 bytes, ended by a newline, padded with
/// spaces.
fn descriptor_text(bytes: &[u8]) -> Option<String> {
    let end = bytes
        .iter()
        .position(|&b| b == b'\n')
        .unwrap_or(bytes.len());
    let text: String = bytes[..end]
        .iter()
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' {
                char::from(b)
            } else {
                '?'
            }
        })
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A laptop panel: no name descriptor, no serial.
    const PANEL: [u8; 128] = [
        0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x09, 0xe5, 0x3e, 0x09, 0x00, 0x00, 0x00,
        0x00, 0x10, 0x1e, 0x01, 0x04, 0xa5, 0x22, 0x13, 0x78, 0x06, 0x1a, 0x05, 0xa6, 0x54, 0x4b,
        0x9e, 0x25, 0x0f, 0x50, 0x54, 0x00, 0x00, 0x00, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01,
        0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x28, 0x38, 0x80, 0xcc, 0x70, 0x38,
        0x30, 0x40, 0x30, 0x20, 0x36, 0x00, 0x58, 0xc2, 0x10, 0x00, 0x00, 0x1a, 0xed, 0x2c, 0x80,
        0xcc, 0x70, 0x38, 0x30, 0x40, 0x30, 0x20, 0x36, 0x00, 0x58, 0xc2, 0x10, 0x00, 0x00, 0x1a,
        0x00, 0x00, 0x00, 0xfe, 0x00, 0x56, 0x33, 0x4e, 0x50, 0x4d, 0x80, 0x4e, 0x56, 0x31, 0x35,
        0x4e, 0x36, 0x42, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x41, 0x21, 0xa8, 0x00, 0x11, 0x00,
        0x00, 0x0a, 0x01, 0x0a, 0x20, 0x20, 0x00, 0x53,
    ];

    #[test]
    fn a_panel_without_name_or_serial() {
        assert_eq!(
            parse(&PANEL),
            Some(Identity {
                make: "BOE".into(),
                model: "0x093E".into(),
                serial: UNKNOWN.into(),
            })
        );
    }

    #[test]
    fn a_monitor_with_name_and_serial() {
        let mut edid = PANEL;
        // DEL: D=4, E=5, L=12 → 0b0_00100_00101_01100.
        edid[8..10].copy_from_slice(&0x10ac_u16.to_be_bytes());
        let mut descriptor = |at: usize, tag: u8, text: &[u8]| {
            edid[at..at + 5].copy_from_slice(&[0, 0, 0, tag, 0]);
            let mut body = [b' '; 13];
            body[..text.len()].copy_from_slice(text);
            edid[at + 5..at + 18].copy_from_slice(&body);
        };
        descriptor(90, 0xfc, b"DELL U2720Q\n");
        descriptor(108, 0xff, b"3ZPBZ63\n");
        assert_eq!(
            parse(&edid),
            Some(Identity {
                make: "Dell Inc.".into(),
                model: "DELL U2720Q".into(),
                serial: "3ZPBZ63".into(),
            })
        );
    }

    #[test]
    fn not_an_edid() {
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&[0; 128]), None);
    }
}
