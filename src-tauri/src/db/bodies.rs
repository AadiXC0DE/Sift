use super::Db;
use crate::dto::MessageRef;
use anyhow::Result;
use rusqlite::params;

/// `List-Unsubscribe` and its authentication evidence, known only once a
/// message has been parsed (P9.4). Stored through the body pipeline because
/// that is the one place a transport holds both the headers and the message
/// identity.
#[derive(Debug, Clone, Default)]
pub struct UnsubscribeHeaders {
    pub list_unsubscribe: Option<String>,
    pub post_value: Option<String>,
    pub auth_results: Option<String>,
    pub trusted: bool,
}

pub struct BodyPut {
    pub account_id: String,
    pub message_id: String,
    pub html: Option<String>,
    pub text: Option<String>,
    pub remote_images: i64,
    pub trackers: i64,
    pub dark_safe: bool,
    pub quoted_from: Option<i64>,
    pub unsubscribe: UnsubscribeHeaders,
}

fn z(s: &str) -> Vec<u8> {
    zstd::encode_all(s.as_bytes(), 3).unwrap_or_default()
}
/// Decode a stored zstd body payload. Unknown bytes decode to an empty
/// string rather than failing a read (P2.2 behaviour, reused by the draft
/// import path).
pub fn uz(b: &[u8]) -> String {
    zstd::decode_all(b)
        .map(|v| String::from_utf8_lossy(&v).into_owned())
        .unwrap_or_default()
}

/// Longest body kept in the search index, in characters.
const INDEX_LIMIT: usize = 50_000;

fn searchable(html: Option<&str>, text: Option<&str>) -> String {
    let words = crate::render::text::body_text(html, text);
    words.chars().take(INDEX_LIMIT).collect()
}

fn index_body(
    c: &rusqlite::Connection,
    words: &str,
    account: &str,
    message: &str,
) -> rusqlite::Result<()> {
    c.prepare_cached(
        "UPDATE messages_fts SET body=? WHERE rowid=(SELECT id FROM fts_rows WHERE account_id=? AND message_id=?)",
    )?
    .execute(params![words, account, message])?;
    Ok(())
}

impl Db {
    pub async fn bodies_put(&self, b: BodyPut) -> Result<()> {
        let (aid, mid, hz, tz) = (
            b.account_id.clone(),
            b.message_id.clone(),
            b.html.as_deref().map(z),
            b.text.as_deref().map(z),
        );
        let (ri, tc, ds, qf) = (
            b.remote_images,
            b.trackers,
            b.dark_safe as i32,
            b.quoted_from,
        );
        let aid_w = aid.clone();
        let mid_w = mid.clone();
        let (lu, lup, ar, art) = (
            b.unsubscribe.list_unsubscribe.clone(),
            b.unsubscribe.post_value.clone(),
            b.unsubscribe.auth_results.clone(),
            b.unsubscribe.trusted as i32,
        );
        let one_click = crate::unsubscribe::post_is_one_click(lup.as_deref()) as i32;
        self.write(move |c| {
      c.execute("INSERT INTO bodies (account_id,message_id,html_z,text_z,remote_image_count,tracker_count,dark_safe,quoted_from,rendered) VALUES (?,?,?,?,?,?,?,?,?) ON CONFLICT(account_id,message_id) DO UPDATE SET html_z=excluded.html_z, text_z=excluded.text_z, remote_image_count=excluded.remote_image_count, tracker_count=excluded.tracker_count, dark_safe=excluded.dark_safe, quoted_from=excluded.quoted_from, rendered=excluded.rendered",
        params![aid_w, mid_w, hz, tz, ri, tc, ds, qf, crate::dto::RENDER_VERSION])?;
      c.execute("UPDATE messages SET body_state='fetched', fetched_at=?, list_unsubscribe=COALESCE(?,list_unsubscribe), list_unsubscribe_post_value=COALESCE(?,list_unsubscribe_post_value), auth_results=COALESCE(?,auth_results), auth_results_trusted=MAX(auth_results_trusted,?), list_unsubscribe_post=MAX(list_unsubscribe_post,?) WHERE account_id=? AND id=?", params![super::now_ms(), lu, lup, ar, art, one_click, aid_w, mid_w])?;
      Ok(())
    }).await?;
        let words = searchable(b.html.as_deref(), b.text.as_deref());
        self.write(move |c| Ok(index_body(c, &words, &aid, &mid)?))
            .await
    }

    /// Make stored messages that have no plain-text part findable by what they
    /// say. Earlier versions left them out; new ones are indexed on arrival.
    pub async fn index_html_only_bodies(&self) -> Result<usize> {
        const DONE: &str = "html_bodies_indexed";
        const BATCH: i64 = 200;
        if self.setting_get_raw(DONE).await?.is_some() {
            return Ok(0);
        }
        let (mut after, mut total) = (0i64, 0usize);
        loop {
            let batch = self
                .read(move |c| {
                    let mut s = c.prepare(
                        "SELECT rowid, account_id, message_id, html_z FROM bodies
                         WHERE rowid>? AND html_z IS NOT NULL AND text_z IS NULL ORDER BY rowid LIMIT ?",
                    )?;
                    let rows = s.query_map(params![after, BATCH], |r| {
                        let html: Vec<u8> = r.get(3)?;
                        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, html))
                    })?;
                    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
                })
                .await?;
            let Some(last) = batch.last() else { break };
            after = last.0;
            total += batch.len();
            self.write(move |c| {
                for (_, account, message, html) in &batch {
                    index_body(c, &searchable(Some(&uz(html)), None), account, message)?;
                }
                Ok(())
            })
            .await?;
        }
        self.setting_set_raw(DONE, "true").await?;
        Ok(total)
    }

    /// Whether an older version cleaned this body, and it has styles of its own,
    /// which is where those versions could go wrong.
    pub async fn body_is_dated(&self, r: &MessageRef) -> Result<bool> {
        let (aid, mid) = (r.account_id.clone(), r.message_id.clone());
        self.read(move |c| {
            let mut s = c.prepare(
                "SELECT html_z FROM bodies WHERE account_id=? AND message_id=? AND rendered<? AND html_z IS NOT NULL",
            )?;
            let mut rows = s.query_map(params![aid, mid, crate::dto::RENDER_VERSION], |r| {
                r.get::<_, Vec<u8>>(0)
            })?;
            Ok(rows.next().transpose()?.is_some_and(|z| uz(&z).contains("<style")))
        })
        .await
    }

    pub async fn bodies_get(
        &self,
        r: &MessageRef,
    ) -> Result<Option<(Option<String>, Option<String>, i64, i64, bool, Option<i64>)>> {
        let (aid, mid) = (r.account_id.clone(), r.message_id.clone());
        self.read(move |c| {
      let mut s = c.prepare("SELECT html_z,text_z,remote_image_count,tracker_count,dark_safe,quoted_from FROM bodies WHERE account_id=? AND message_id=?")?;
      let mut rows = s.query_map(params![aid, mid], |r| {
        let hz: Option<Vec<u8>> = r.get(0)?; let tz: Option<Vec<u8>> = r.get(1)?;
        Ok((hz.map(|b| uz(&b)), tz.map(|b| uz(&b)), r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)? != 0, r.get::<_, Option<i64>>(5)?))
      })?;
      let __out = rows.next().transpose()?; Ok(__out)
    }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::messages::MsgUpsert;

    #[tokio::test]
    async fn mail_without_a_plain_part_is_found_by_what_it_says() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let account = db.new_account("a@x.com", None, None).await.unwrap().id;
        db.messages_upsert(MsgUpsert {
            id: "m".into(),
            account_id: account.clone(),
            thread_id: "t".into(),
            ..Default::default()
        })
        .await
        .unwrap();
        let find = || async {
            let parsed = crate::search::query::parse("lighthouse");
            crate::search::local::search_count(&db, std::slice::from_ref(&account), &parsed)
                .await
                .unwrap()
        };
        db.bodies_put(BodyPut {
            account_id: account.clone(),
            message_id: "m".into(),
            html: Some("<p>Meet at the <b>lighthouse</b></p>".into()),
            text: None,
            remote_images: 0,
            trackers: 0,
            dark_safe: true,
            quoted_from: None,
            unsubscribe: Default::default(),
        })
        .await
        .unwrap();
        assert_eq!(find().await, 1);

        // As an earlier version left it.
        db.write(|c| Ok(c.execute("UPDATE messages_fts SET body=''", [])?))
            .await
            .unwrap();
        assert_eq!(find().await, 0);
        assert_eq!(db.index_html_only_bodies().await.unwrap(), 1);
        assert_eq!(find().await, 1);
        assert_eq!(db.index_html_only_bodies().await.unwrap(), 0, "only once");
    }
}
