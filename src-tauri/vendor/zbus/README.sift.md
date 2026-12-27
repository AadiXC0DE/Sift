# zbus 5.19.0, with one fix

A copy of [zbus](https://github.com/z-galaxy/zbus) 5.19.0 (MIT, see `LICENSE`) without its tests, examples and benchmarks.

Before 6.9.0 zbus stops reading from the connection when a message has a header field it doesn't know ([RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724)). There is no 5.x with the fix, and Tauri's notification, opener and single-instance plugins need 5.x. So `FieldCode::Unknown` was added in `src/message/field_code.rs` and is skipped in `src/message/fields.rs`, the way 6.9.0 does it. `tests/linux_message_bus.rs` checks it. Nothing else was changed.

Remove this folder, its two entries in `Cargo.toml`, the test and the line in `.cargo/audit.toml` when the plugins move to zbus 6.
