//! The fix in `vendor/zbus`, for the message bus of the Linux desktop.
#![cfg(target_os = "linux")]

use zbus::message::Header;
use zbus::zvariant::{
    serialized::{Context, Data},
    LE,
};

fn text(out: &mut Vec<u8>, code: u8, signature: u8, value: &str) {
    out.resize(out.len().next_multiple_of(8), 0);
    out.extend([code, 1, signature, 0]);
    out.extend((value.len() as u32).to_le_bytes());
    out.extend(value.as_bytes());
    out.push(0);
}

/// RUSTSEC-2026-0724: this was an error, and the connection was given up.
#[test]
fn a_field_with_an_unknown_code_is_ignored() {
    for code in [42, 255] {
        // The fields start at byte 16, so their own padding is right.
        let mut fields = Vec::new();
        text(&mut fields, 1, b'o', "/org/test");
        text(&mut fields, 2, b's', "org.test.Interface");
        text(&mut fields, code, b's', "from the future");
        text(&mut fields, 3, b's', "Changed");
        let mut bytes = vec![b'l', 4, 0, 1];
        bytes.extend(0u32.to_le_bytes());
        bytes.extend(7u32.to_le_bytes());
        bytes.extend((fields.len() as u32).to_le_bytes());
        bytes.extend(fields);
        bytes.resize(bytes.len().next_multiple_of(8), 0);

        let data = Data::new(bytes, Context::new_dbus(LE, 0));
        let (header, _) = data.deserialize::<Header<'_>>().unwrap();
        assert_eq!(header.path().unwrap().as_str(), "/org/test");
        assert_eq!(header.interface().unwrap().as_str(), "org.test.Interface");
        assert_eq!(header.member().unwrap().as_str(), "Changed");
    }
}
