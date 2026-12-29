//! Logos for the made-up companies in the demo mailbox. They were drawn for
//! it (`scripts/demo-faces.mjs`), and the browser fixture shows the same ones.

use crate::db::{now_ms, Db};
use anyhow::Result;
use base64::Engine;
use rusqlite::params;
use serde::Deserialize;

#[derive(Deserialize)]
struct DemoFace {
    domain: String,
    look: String,
    png: String,
}

/// What Gmail writes on mail that is from the address it names.
pub fn confirmed(address: &str) -> String {
    let domain = crate::unsubscribe::domain_of(address);
    format!("mx.google.com; dkim=pass header.i=@{domain}; dmarc=pass header.from={domain}")
}

pub async fn seed(db: &Db) -> Result<()> {
    let faces: Vec<DemoFace> = serde_json::from_str(include_str!("../../assets/demo-faces.json"))?;
    db.write(move |c| {
        for f in faces {
            let png = base64::engine::general_purpose::STANDARD.decode(f.png)?;
            c.execute(
                "INSERT INTO faces (domain, png, look, since, tried_at, found) VALUES (?,?,?,0,?,1)",
                params![f.domain, png, f.look, now_ms()],
            )?;
        }
        Ok(())
    })
    .await
}
