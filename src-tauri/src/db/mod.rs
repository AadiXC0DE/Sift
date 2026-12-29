use anyhow::{Context, Result};
use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::params;
use rusqlite::{Connection, Transaction, TransactionBehavior};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub mod accounts;
pub mod attachment_text;
pub mod attachments;
pub mod bodies;
pub mod contacts;
pub mod drafts;
pub mod fts;
pub mod imap;
pub mod labels;
pub mod messages;
pub mod on_the_way;
pub mod outbox;
pub(crate) mod pages;
pub mod privacy;
pub mod raw_cache;
pub mod reminders;
pub mod rules;
pub mod saved_searches;
pub mod settings;
pub mod threads;
pub mod vips;

/// The schema version this build ships: the count of applied migrations.
/// Tests assert against this instead of a hardcoded number, which is what made
/// adding a migration break an unrelated assertion.
pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

static MIGRATIONS: &[(&str, &str)] = &[
    ("0001_init", include_str!("migrations/0001_init.sql")),
    (
        "0002_contacts_backfill",
        include_str!("migrations/0002_contacts_backfill.sql"),
    ),
    ("0003_imap", include_str!("migrations/0003_imap.sql")),
    (
        "0004_mail_rendering",
        include_str!("migrations/0004_mail_rendering.sql"),
    ),
    (
        "0005_remote_images_default",
        include_str!("migrations/0005_remote_images_default.sql"),
    ),
    (
        "0006_rerender_bodies",
        include_str!("migrations/0006_rerender_bodies.sql"),
    ),
    (
        "0007_attachment_cache",
        include_str!("migrations/0007_attachment_cache.sql"),
    ),
    (
        "0008_account_scoping",
        include_str!("migrations/0008_account_scoping.sql"),
    ),
    (
        "0009_draft_lifecycle",
        include_str!("migrations/0009_draft_lifecycle.sql"),
    ),
    (
        "0010_outbox_lifecycle",
        include_str!("migrations/0010_outbox_lifecycle.sql"),
    ),
    (
        "0011_saved_searches",
        include_str!("migrations/0011_saved_searches.sql"),
    ),
    (
        "0012_search_indexes",
        include_str!("migrations/0012_search_indexes.sql"),
    ),
    (
        "0013_remote_content_policy",
        include_str!("migrations/0013_remote_content_policy.sql"),
    ),
    (
        "0014_unsubscribe_auth",
        include_str!("migrations/0014_unsubscribe_auth.sql"),
    ),
    (
        "0015_mail_utilities",
        include_str!("migrations/0015_mail_utilities.sql"),
    ),
    (
        "0016_cache_retention",
        include_str!("migrations/0016_cache_retention.sql"),
    ),
    (
        "0017_fts_rows",
        include_str!("migrations/0017_fts_rows.sql"),
    ),
    (
        "0018_split_and_followups",
        include_str!("migrations/0018_split_and_followups.sql"),
    ),
    (
        "0019_calendar",
        include_str!("migrations/0019_calendar.sql"),
    ),
    (
        "0020_attachment_text",
        include_str!("migrations/0020_attachment_text.sql"),
    ),
    (
        "0021_prepared",
        include_str!("migrations/0021_prepared.sql"),
    ),
    ("0022_people", include_str!("migrations/0022_people.sql")),
    (
        "0023_address_book",
        include_str!("migrations/0023_address_book.sql"),
    ),
    (
        "0024_headers_again",
        include_str!("migrations/0024_headers_again.sql"),
    ),
    (
        "0025_imap_labels",
        include_str!("migrations/0025_imap_labels.sql"),
    ),
    (
        "0026_send_later_times",
        include_str!("migrations/0026_send_later_times.sql"),
    ),
    ("0027_sorted", include_str!("migrations/0027_sorted.sql")),
    (
        "0028_images_load",
        include_str!("migrations/0028_images_load.sql"),
    ),
    (
        "0029_follow_ups",
        include_str!("migrations/0029_follow_ups.sql"),
    ),
    (
        "0030_what_was_said",
        include_str!("migrations/0030_what_was_said.sql"),
    ),
    ("0031_faces", include_str!("migrations/0031_faces.sql")),
    ("0032_facts", include_str!("migrations/0032_facts.sql")),
    (
        "0033_rules_that_understand",
        include_str!("migrations/0033_rules_that_understand.sql"),
    ),
    (
        "0034_addresses",
        include_str!("migrations/0034_addresses.sql"),
    ),
    (
        "0035_quick_lists_and_searches",
        include_str!("migrations/0035_quick_lists_and_searches.sql"),
    ),
    ("0036_mutes", include_str!("migrations/0036_mutes.sql")),
    (
        "0037_body_versions",
        include_str!("migrations/0037_body_versions.sql"),
    ),
];

#[derive(Clone)]
pub struct Db {
    pool: Pool<SqliteConnectionManager>,
    write_lock: Arc<tokio::sync::Mutex<()>>,
    #[allow(dead_code)]
    pub path: PathBuf,
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Initial cache per pooled connection (8 MiB; measured in Phase 10).
const CACHE_SIZE_KIB: i64 = -8192;
/// How much of the file is read without copying it (1 GiB). A mailbox with
/// 100,000 messages takes 700 MB, and what lay behind the first 256 MB made the
/// numbers on the tabs three times as slow.
const MAPPED: i64 = 1 << 30;
/// Bounded busy timeout so a contended write fails fast instead of hanging.
const BUSY_TIMEOUT_MS: i64 = 5_000;
/// How many pre-migration snapshots to retain.
const BACKUP_KEEP: usize = 3;

/// Per-connection initialization. `foreign_keys`, `cache_size` and
/// `busy_timeout` are connection-scoped: applying them to a single pooled
/// connection left the other three without foreign-key enforcement (DB-01).
/// This runs through r2d2's init hook for every pooled connection and is also
/// applied to the bootstrap connection before the pool is exposed (P4.1).
fn init_connection(conn: &mut Connection) -> rusqlite::Result<()> {
    conn.execute_batch(&format!(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=NORMAL;
         PRAGMA foreign_keys=ON;
         PRAGMA temp_store=MEMORY;
         PRAGMA mmap_size={MAPPED};
         PRAGMA cache_size={CACHE_SIZE_KIB};
         PRAGMA busy_timeout={BUSY_TIMEOUT_MS};"
    ))?;
    crate::search::found::register(conn)
}

/// Startup repair for the outbox (P6.1).
///
/// The old version reset *every* `inflight` row to `pending`, which is exactly
/// how a message whose SMTP `DATA` had already been accepted was sent a second
/// time. Recovery is now per kind:
///
/// * label-set work (`modify_labels`, `trash`, `untrash`, `create_label`,
///   `label_rename`, `label_delete`) and identity-addressed `delete` are
///   idempotent: a crash between claim and acknowledgement only means the
///   change may already have been applied, so they are requeued and re-checked
///   against the server. A rule application is the same kind of work: its
///   `rule_applications` row is written before the operation is queued, so
///   requeueing it can only re-apply the identical label diff.
/// * a `draft_sync` is a push of one immutable revision: requeueing it can
///   only re-create the same remote draft.
/// * an `inflight` **send** never resubmits. Its acceptance is unknown, so it
///   becomes `uncertain` and is reconciled against the provider's Sent folder
///   by stable RFC Message-ID before any human decision.
///
/// Dependents of a terminally failed or cancelled op can never run: they are
/// cancelled here as well as at the transition that failed them.
fn recover_outbox(conn: &Connection) -> Result<()> {
    let now = now_ms();
    conn.execute(
        "UPDATE outbox_ops SET state='pending', attempts=0, not_before=0, started_at=NULL, last_error=NULL \
         WHERE state='inflight' AND kind IN ('modify_labels','trash','untrash','delete','draft_sync','draft_delete','create_label','label_rename','label_delete','rule_apply')",
        [],
    )?;
    conn.execute(
        "UPDATE outbox_ops SET state='uncertain', started_at=COALESCE(started_at, ?1), \
           reconcile_at=?1, reconcile_attempts=0, last_error=COALESCE(last_error, 'the app closed while this message was being handed to Gmail') \
         WHERE state='inflight' AND kind='send'",
        params![now],
    )?;
    conn.execute(
        "UPDATE outbox_ops SET state='cancelled', completed_at=?1, \
           failure_code='dependency_failed', last_error='the operation this waited on did not succeed' \
         WHERE state='pending' AND depends_on_op_id IS NOT NULL \
           AND EXISTS (SELECT 1 FROM outbox_ops d WHERE d.id=outbox_ops.depends_on_op_id AND d.state IN ('failed','cancelled','uncertain'))",
        params![now],
    )?;
    conn.execute(
        "DELETE FROM outbox_ops WHERE account_id NOT IN (SELECT id FROM accounts)",
        [],
    )?;
    Ok(())
}

/// Current schema version, or `None` when the database has no schema yet
/// (fresh install).
fn schema_version(conn: &Connection) -> Result<Option<i64>> {
    let has_version: bool = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='schema_version'",
        [],
        |r| r.get::<_, i64>(0),
    )? > 0;
    if !has_version {
        return Ok(None);
    }
    Ok(Some(conn.query_row(
        "SELECT version FROM schema_version",
        [],
        |r| r.get(0),
    )?))
}

/// Snapshot the database before an upgrade using SQLite's own consistent
/// writer (`VACUUM INTO`), never a raw copy of a live `.db` file. A fresh
/// install has nothing to preserve.
fn backup_before_migration(conn: &Connection, dir: &Path, from_version: i64) -> Result<PathBuf> {
    let backups = dir.join("backups");
    std::fs::create_dir_all(&backups)?;
    let dest = backups.join(format!("sift-v{from_version}-{}.db", now_ms()));
    let escaped = dest.to_string_lossy().replace('\'', "''");
    conn.execute_batch(&format!("VACUUM INTO '{escaped}'"))
        .with_context(|| format!("pre-migration backup to {}", dest.display()))?;
    prune_backups(&backups, BACKUP_KEEP);
    Ok(dest)
}

/// Keep the newest `keep` snapshots; a failed prune never blocks the upgrade.
fn prune_backups(dir: &Path, keep: usize) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = read
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "db"))
        .collect();
    files.sort();
    let drop_count = files.len().saturating_sub(keep);
    for old in files.into_iter().take(drop_count) {
        let _ = std::fs::remove_file(old);
    }
}

/// Register SQL helpers the migrations need. `zstd_text` decodes the
/// compressed body payload so the FTS rebuild can re-index cached mail without
/// a second copy of the plain text in the database.
fn register_migration_functions(conn: &Connection) -> Result<()> {
    use rusqlite::functions::FunctionFlags;
    conn.create_scalar_function(
        "zstd_text",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let raw: Option<Vec<u8>> = ctx.get(0)?;
            Ok(raw
                .and_then(|b| zstd::decode_all(b.as_slice()).ok())
                .map(|v| String::from_utf8_lossy(&v).into_owned()))
        },
    )
    .context("register zstd_text")?;
    // Label ids as 0025 wants them. The rules are the sync's own.
    for (name, repair) in [
        (
            "imap_label_id",
            crate::provider::imap::labels::repaired_id as fn(&str) -> String,
        ),
        (
            "imap_labels_json",
            crate::provider::imap::labels::repaired_json,
        ),
    ] {
        conn.create_scalar_function(
            name,
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            move |ctx| {
                let stored: Option<String> = ctx.get(0)?;
                Ok(stored.map(|s| repair(&s)))
            },
        )
        .with_context(|| format!("register {name}"))?;
    }
    Ok(())
}

/// Apply every migration past `limit`, one immediate transaction each:
/// `BEGIN IMMEDIATE` -> migration SQL -> `schema_version` -> `COMMIT`. Any
/// error rolls the transaction back and aborts, so a crash leaves the
/// pre-migration schema and version, never a half-applied one (P4.1). The
/// fresh-install path runs through this same loop instead of a hand-rolled
/// sequence that skipped/ignored errors.
///
/// `foreign_keys` is switched off around each migration (the documented SQLite
/// table-rebuild procedure; the PRAGMA is a no-op inside a transaction) and
/// `PRAGMA foreign_key_check` must come back empty before the commit, so a
/// migration that would strand a child row fails and rolls back instead.
fn apply_migrations(conn: &mut Connection, limit: i64, fail_after: Option<i64>) -> Result<()> {
    let mut current = schema_version(conn)?.unwrap_or(0);
    // Defense in depth alongside the guard in `Db::open`: every writer path
    // goes through here, and a newer schema must never be written through.
    if current > SCHEMA_VERSION {
        anyhow::bail!(
            "This mailbox was opened by a newer version of Sift (database \
             version {current}, this build understands {SCHEMA_VERSION}). \
             Update Sift to open it; your mail has not been changed."
        );
    }
    for (idx, (name, sql)) in MIGRATIONS.iter().enumerate() {
        let version = (idx + 1) as i64;
        if version > limit {
            break;
        }
        if version <= current {
            continue;
        }
        // Standard SQLite table-rebuild procedure: enforcement is disabled
        // outside the transaction (the PRAGMA is a no-op inside one) and the
        // rebuilt schema is checked before the commit.
        conn.execute_batch("PRAGMA foreign_keys=OFF")
            .context("disable foreign keys for migration")?;
        let applied: Result<()> = (|| {
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .with_context(|| format!("begin migration {name}"))?;
            tx.execute_batch(sql)
                .with_context(|| format!("apply migration {name}"))?;
            tx.execute("UPDATE schema_version SET version=?1", [version])
                .with_context(|| format!("record migration {name}"))?;
            if fail_after == Some(version) {
                anyhow::bail!("injected migration failure after {name}");
            }
            tx.commit()
                .with_context(|| format!("commit migration {name}"))?;
            Ok(())
        })();
        conn.execute_batch("PRAGMA foreign_keys=ON")
            .context("re-enable foreign keys")?;
        applied?;
        current = version;
    }
    // One clean-check after the whole sequence: earlier migrations may run
    // against a database that a pre-P4.1 delete left with orphans (foreign
    // keys were only enforced on one pooled connection), and reconciling those
    // is 0008's job. A violation that *survives* the sequence is a real failure
    // and stops the open before sync starts.
    let violations: i64 = conn
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .context("foreign_key_check")?;
    if violations > 0 {
        anyhow::bail!(
            "{violations} foreign-key violation(s) remain after migration to version {current}"
        );
    }
    Ok(())
}

fn run_migrations(conn: &mut Connection) -> Result<()> {
    register_migration_functions(conn)?;
    apply_migrations(conn, MIGRATIONS.len() as i64, None)
}

impl Db {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("sift.db");
        // Bootstrap on a dedicated connection *before* the pool exists: with a
        // single writer, initialization, the pre-migration snapshot and the
        // migrations all observe one coherent database (P4.1).
        let mut boot = Connection::open(&path).with_context(|| "open sift.db")?;
        init_connection(&mut boot)?;
        let current = schema_version(&boot)?.unwrap_or(0);
        // A database written by a newer app is refused rather than read with a
        // schema this build does not understand: sync and writes against
        // unknown columns are how an upgrade corrupts a mailbox (P10.3). The
        // message names both versions so the fix is obvious to the user.
        if current > SCHEMA_VERSION {
            anyhow::bail!(
                "This mailbox was opened by a newer version of Sift (database \
                 version {current}, this build understands {SCHEMA_VERSION}). \
                 Update Sift to open it; your mail has not been changed."
            );
        }
        if (current as usize) < MIGRATIONS.len() {
            if current > 0 {
                backup_before_migration(&boot, dir, current)?;
            }
            run_migrations(&mut boot)?;
            if (1..28).contains(&current) {
                threads::summarize_sent_again(&boot)?;
            }
        }
        // Startup repair for the outbox, also on the bootstrap connection.
        recover_outbox(&boot)?;
        drop(boot);
        Self::pooled(path, 4)
    }

    /// Open the database of an app that may be running. Nothing is created,
    /// migrated or repaired: the outbox repair of [`Db::open`] would change a
    /// message that the app is sending right now.
    pub fn open_beside_app(dir: &Path) -> Result<Self> {
        let path = dir.join("sift.db");
        anyhow::ensure!(path.is_file(), "no mailbox in this folder");
        let db = Self::pooled(path, 1)?;
        let version = schema_version(&*db.pool.get()?)?;
        anyhow::ensure!(
            version == Some(SCHEMA_VERSION),
            "the mailbox belongs to another version of Sift"
        );
        Ok(db)
    }

    fn pooled(path: std::path::PathBuf, connections: u32) -> Result<Self> {
        let manager = SqliteConnectionManager::file(&path).with_init(init_connection);
        let pool = Pool::builder().max_size(connections).build(manager)?;
        Ok(Self {
            pool,
            write_lock: Arc::new(tokio::sync::Mutex::new(())),
            path,
        })
    }

    pub fn open_in_memory() -> Result<Self> {
        // For tests that want isolation without tempdir plumbing we still use tempdir-backed file
        // because FTS5 + WAL behave differently on :memory:. Caller passes a temp dir.
        Err(anyhow::anyhow!("use Db::open with a temp dir"))
    }

    pub async fn read<T, F>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Connection) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let pool = self.pool.clone();
        tokio::task::spawn_blocking(move || {
            let conn = pool.get().map_err(|e| anyhow::anyhow!(e.to_string()))?;
            f(&conn)
        })
        .await?
    }

    /// Run `f` as one write: serialized with every other writer and atomic.
    ///
    /// The closure runs inside a transaction that commits only when it returns
    /// `Ok`. Besides making multi-statement closures all-or-nothing, this is
    /// what keeps them cheap: in autocommit mode each statement is its own
    /// commit, and storing one message used to cost a dozen of them.
    pub async fn write<T, F>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Connection) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        self.write_tx(move |tx| f(tx)).await
    }

    /// Serialized like [`Db::write`], but the closure manages its own
    /// transaction, for the few callers that decide to roll back while still
    /// returning a value.
    pub async fn write_manual<T, F>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Connection) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let _guard = self.write_lock.lock().await;
        let pool = self.pool.clone();
        tokio::task::spawn_blocking(move || {
            let conn = pool.get().map_err(|e| anyhow::anyhow!(e.to_string()))?;
            f(&conn)
        })
        .await?
    }

    pub fn pool(&self) -> &Pool<SqliteConnectionManager> {
        &self.pool
    }

    /// Run `f` inside one `BEGIN IMMEDIATE` transaction on a pooled
    /// connection. The write mutex only serializes writers; it does **not**
    /// make a multi-statement closure atomic, so any operation that must be
    /// all-or-nothing goes through here. The transaction commits only when
    /// `f` returns `Ok`; any error rolls back.
    pub async fn write_tx<T, F>(&self, f: F) -> Result<T>
    where
        F: FnOnce(&Transaction<'_>) -> Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let _guard = self.write_lock.lock().await;
        let pool = self.pool.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(|e| anyhow::anyhow!(e.to_string()))?;
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .context("begin write transaction")?;
            let out = f(&tx)?;
            tx.commit().context("commit write transaction")?;
            Ok(out)
        })
        .await?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn p1_t01_creates_schema() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let conn = db.pool.get().unwrap();
        let v: i64 = conn
            .query_row("SELECT version FROM schema_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        for t in [
            "accounts",
            "labels",
            "threads",
            "messages",
            "message_labels",
            "bodies",
            "attachments",
            "contacts",
            "outbox_ops",
            "drafts",
            "snoozes",
            "sender_prefs",
            "settings",
            "sync_log",
        ] {
            let c: i64 = conn
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?",
                    params![t],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(c, 1, "missing table {t}");
        }
    }
    #[test]
    fn p1_t02_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let _ = Db::open(dir.path()).unwrap();
        let _ = Db::open(dir.path()).unwrap();
    }

    #[tokio::test]
    async fn outbox_recovery_requeues_inflight_and_purges_orphans() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let acc = db
            .new_account("outbox@example.com", None, None)
            .await
            .unwrap();
        let aid = acc.id.clone();
        db.outbox_enqueue(
            &aid,
            "modify_labels",
            "{\"add\":[],\"remove\":[\"UNREAD\"]}",
            None,
            0,
        )
        .await
        .unwrap();
        db.outbox_enqueue(
            &aid,
            "modify_labels",
            "{\"add\":[\"STARRED\"],\"remove\":[]}",
            None,
            0,
        )
        .await
        .unwrap();
        // Simulate a send interrupted by app exit.
        let op = db.outbox_next(&aid).await.unwrap().unwrap();
        db.outbox_set(op.id, "inflight", 0, 0, None).await.unwrap();
        // Orphaned op from an account that no longer exists.
        db.outbox_enqueue("gone", "trash", "{}", None, 0)
            .await
            .unwrap();
        drop(db);

        let reopened = Db::open(dir.path()).unwrap();
        assert_eq!(reopened.outbox_pending_count(&aid).await.unwrap(), 2);
        assert_eq!(reopened.outbox_pending_count("gone").await.unwrap(), 0);
        let summary = reopened.outbox_summary(&aid).await.unwrap();
        assert!(
            summary.iter().any(|(l, _)| l == "Marking as read"),
            "{summary:?}"
        );
        assert!(summary.iter().any(|(l, _)| l == "Starring"), "{summary:?}");
    }

    #[tokio::test]
    async fn rendering_upgrade_invalidates_cached_bodies() {
        let dir = tempfile::tempdir().unwrap();
        // A genuine v5 database with a cached body: the upgrade path runs
        // 0006 (drop stale renderings) through 0008.
        {
            let conn = fixture_at(dir.path(), 5);
            conn.execute_batch(
                "INSERT INTO accounts (id,email,created_at) VALUES ('a1','mail@example.com',1);
                 INSERT INTO messages (id,account_id,thread_id,internal_date,body_state)
                   VALUES ('m1','a1','t1',1,'fetched');
                 INSERT INTO bodies (message_id,html_z,text_z) VALUES ('m1',NULL,NULL);",
            )
            .unwrap();
        }
        let account_id = "a1".to_string();

        // 0006 drops bodies rendered by older builds and lets them refetch, so
        // the leaked <title> and stale layout in cached mail are re-rendered.
        let reopened = Db::open(dir.path()).unwrap();
        assert!(reopened
            .bodies_get(&crate::dto::MessageRef::new(account_id.clone(), "m1"))
            .await
            .unwrap()
            .is_none());
        let conn = reopened.pool.get().unwrap();
        let state: String = conn
            .query_row(
                "SELECT body_state FROM messages WHERE account_id=? AND id='m1'",
                params![account_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(state, "none");
    }
    #[test]
    fn p1_t03_every_pooled_connection_is_initialized() {
        // DB-01: PRAGMAs are connection-scoped. Acquire all four connections
        // at once and assert each one, not just the first checkout.
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
        let mut handles = vec![];
        for _ in 0..4 {
            let pool = db.pool.clone();
            let barrier = barrier.clone();
            handles.push(std::thread::spawn(move || {
                let conn = pool.get().unwrap();
                barrier.wait();
                let fk: i64 = conn
                    .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
                    .unwrap();
                let jm: String = conn
                    .query_row("PRAGMA journal_mode", [], |r| r.get(0))
                    .unwrap();
                let bt: i64 = conn
                    .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
                    .unwrap();
                let cs: i64 = conn
                    .query_row("PRAGMA cache_size", [], |r| r.get(0))
                    .unwrap();
                (fk, jm.to_lowercase(), bt, cs)
            }));
        }
        for h in handles {
            assert_eq!(
                h.join().unwrap(),
                (1, "wal".to_string(), BUSY_TIMEOUT_MS, CACHE_SIZE_KIB)
            );
        }
    }

    /// Build a raw database at `upto` schema version, for upgrade fixtures.
    fn fixture_at(dir: &Path, upto: i64) -> Connection {
        let mut conn = Connection::open(dir.join("sift.db")).unwrap();
        init_connection(&mut conn).unwrap();
        register_migration_functions(&conn).unwrap();
        apply_migrations(&mut conn, upto, None).unwrap();
        conn
    }

    #[test]
    fn p4_t01_fresh_and_v1_fixtures_upgrade_cleanly() {
        // Fresh install.
        let fresh = tempfile::tempdir().unwrap();
        let db = Db::open(fresh.path()).unwrap();
        {
            let conn = db.pool.get().unwrap();
            let v: i64 = conn
                .query_row("SELECT version FROM schema_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(v, SCHEMA_VERSION);
            let violations: i64 = conn
                .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(violations, 0);
            let recovery: i64 = conn
                .query_row("SELECT count(*) FROM migration_recovery_rows", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(recovery, 0, "fresh install has nothing to rehome");
        }
        // v1 fixture: the ALTER in 0003 and every rebuild must run exactly once.
        let old = tempfile::tempdir().unwrap();
        {
            let conn = fixture_at(old.path(), 1);
            conn.execute_batch(
                "INSERT INTO accounts (id,email,created_at) VALUES ('a1','a@x.com',1);
                 INSERT INTO messages (id,account_id,thread_id,internal_date,subject)
                   VALUES ('m1','a1','t1',1,'hello');",
            )
            .unwrap();
        }
        let upgraded = Db::open(old.path()).unwrap();
        let conn = upgraded.pool.get().unwrap();
        let v: i64 = conn
            .query_row("SELECT version FROM schema_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        let auth_cols: i64 = conn
            .query_row(
                "SELECT count(*) FROM pragma_table_info('accounts') WHERE name='auth_kind'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(auth_cols, 1, "0003 ALTER must not be applied twice");
        let subject: String = conn
            .query_row(
                "SELECT subject FROM messages WHERE account_id='a1' AND id='m1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(subject, "hello");
        let violations: i64 = conn
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(violations, 0);
    }

    #[test]
    fn p10_t03_refuses_a_database_from_a_newer_app() {
        let dir = tempfile::tempdir().unwrap();
        fixture_at(dir.path(), SCHEMA_VERSION)
            .execute_batch(&format!(
                "INSERT INTO accounts (id,email,created_at) VALUES ('a1','a@x.com',1);
                 UPDATE schema_version SET version={};",
                SCHEMA_VERSION + 1
            ))
            .unwrap();

        let err = match Db::open(dir.path()) {
            Err(e) => e,
            Ok(_) => panic!("a newer database must be refused"),
        };
        let text = format!("{err:#}");
        assert!(
            text.contains("newer version of Sift"),
            "message was: {text}"
        );
        assert!(
            text.contains(&(SCHEMA_VERSION + 1).to_string()),
            "the message must name the database version: {text}"
        );

        // Refusing to open must not have touched the data or the version.
        let conn = Connection::open(dir.path().join("sift.db")).unwrap();
        let v: i64 = conn
            .query_row("SELECT version FROM schema_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION + 1);
        let accounts: i64 = conn
            .query_row("SELECT count(*) FROM accounts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(accounts, 1, "the refused database keeps its rows");
    }

    #[test]
    fn p4_t02_failed_migration_rolls_back_and_reopens() {
        let dir = tempfile::tempdir().unwrap();
        fixture_at(dir.path(), 7)
            .execute_batch(
                "INSERT INTO accounts (id,email,created_at) VALUES ('a1','a@x.com',1);
                 INSERT INTO messages (id,account_id,thread_id,internal_date,subject,body_state)
                   VALUES ('m1','a1','t1',1,'hello','fetched');
                 INSERT INTO message_labels (message_id,label_id) VALUES ('m1','INBOX');
                 INSERT INTO bodies (message_id,text_z) VALUES ('m1',NULL);
                 INSERT INTO attachments (id,message_id,part_id,mime) VALUES ('att1','m1','1','text/plain');",
            )
            .unwrap();

        // Inject a failure while 0008 is being applied.
        {
            let mut conn = Connection::open(dir.path().join("sift.db")).unwrap();
            init_connection(&mut conn).unwrap();
            register_migration_functions(&conn).unwrap();
            let err = apply_migrations(&mut conn, 8, Some(8));
            assert!(err.is_err(), "injected failure must propagate");
            let v: i64 = conn
                .query_row("SELECT version FROM schema_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(v, 7, "version must not advance on a rolled-back migration");
            let leftovers: i64 = conn
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE name IN
                       ('messages_new','message_labels_new','bodies_new','attachments_new')",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(leftovers, 0, "half-applied rebuild tables must roll back");
            // Old shape is intact.
            let account_pk: i64 = conn
                .query_row(
                    "SELECT count(*) FROM pragma_table_info('messages') WHERE name='account_id' AND pk>0",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(account_pk, 0);
            let n: i64 = conn
                .query_row("SELECT count(*) FROM messages", [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 1);
        }

        // Reopen: the upgrade completes on the coherent pre-migration database.
        let db = Db::open(dir.path()).unwrap();
        let conn = db.pool.get().unwrap();
        let v: i64 = conn
            .query_row("SELECT version FROM schema_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        let acc: String = conn
            .query_row(
                "SELECT account_id FROM attachments WHERE id='att1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(acc, "a1");
        let fts: i64 = conn
            .query_row("SELECT count(*) FROM messages_fts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fts, 1);
        let violations: i64 = conn
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(violations, 0);
        // A pre-migration snapshot was taken before the structural rebuild.
        let backups = std::fs::read_dir(dir.path().join("backups"))
            .unwrap()
            .count();
        assert_eq!(backups, 1);
    }

    #[test]
    fn messages_in_send_later_keep_their_time_when_sift_is_updated() {
        let dir = tempfile::tempdir().unwrap();
        fixture_at(dir.path(), 25)
            .execute_batch(
                "INSERT INTO accounts (id,email,created_at) VALUES ('a','a@x.com',1);
                 INSERT INTO drafts (local_id,account_id,mode,updated_at,state,not_before) VALUES
                   ('later','a','new',1,'queued',(strftime('%s','now')+3600)*1000),
                   ('undo','a','new',1,'queued',(strftime('%s','now')+10)*1000),
                   ('plain','a','new',1,'editing',NULL);",
            )
            .unwrap();
        Db::open(dir.path()).unwrap();
        let conn = Connection::open(dir.path().join("sift.db")).unwrap();
        let held: Vec<String> = conn
            .prepare("SELECT local_id FROM drafts WHERE scheduled_at=not_before")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(held, ["later"]);
    }

    #[test]
    fn labels_of_an_older_imap_mailbox_get_their_ids() {
        let dir = tempfile::tempdir().unwrap();
        fixture_at(dir.path(), 24)
            .execute_batch(
                r#"INSERT INTO accounts (id,email,created_at,auth_kind) VALUES
                     ('i','i@x.com',1,'app_password'), ('g','g@x.com',1,'oauth');
                   INSERT INTO labels (account_id,id,name,kind) VALUES ('i','imap:Büro','Büro','user');
                   INSERT INTO messages (id,account_id,thread_id,internal_date,label_ids) VALUES
                     ('m1','i','t1',1,'["INBOX","B&APw-ro"]'),
                     ('m2','i','t2',1,'["Receipts","imap:Receipts"]'),
                     ('m1','g','t1',1,'["Label_7"]');
                   INSERT INTO message_labels (account_id,message_id,label_id) VALUES
                     ('i','m1','INBOX'), ('i','m1','B&APw-ro'),
                     ('i','m2','Receipts'), ('i','m2','imap:Receipts'),
                     ('g','m1','Label_7');
                   INSERT INTO threads (account_id,id,last_message_at,first_message_at,label_ids) VALUES
                     ('i','t1',1,1,'["INBOX","B&APw-ro"]'), ('g','t1',1,1,'["Label_7"]');
                   INSERT INTO mail_rules (account_id,id,name,actions_json,created_at,updated_at) VALUES
                     ('i','r','r','[{"kind":"addLabel","labelId":"Receipts"},{"kind":"archive"}]',1,1);
                   INSERT INTO outbox_ops (account_id,kind,payload,previous_state_json,state,attempts,not_before,created_at) VALUES
                     ('i','modify_labels','{"add":["Receipts","name:Sift/Snoozed"],"ids":["m1"],"remove":["INBOX"]}',
                      '{"touched":["imap:Receipts"],"messages":[{"id":"m1","labels":["B&APw-ro"],"unread":false,"starred":false}]}','pending',0,0,1);
                   INSERT INTO imap_folders (account_id,role,name,uidvalidity,uidnext,highestmodseq) VALUES ('i','all','All',1,9,77);"#,
            )
            .unwrap();
        let check = |conn: &Connection| {
            let all = |sql: &str| -> Vec<String> {
                let mut s = conn.prepare(sql).unwrap();
                let rows = s.query_map([], |r| r.get(0)).unwrap();
                rows.collect::<rusqlite::Result<_>>().unwrap()
            };
            assert_eq!(
                all("SELECT account_id||message_id||' '||label_id FROM message_labels ORDER BY 1"),
                [
                    "gm1 Label_7",
                    "im1 INBOX",
                    "im1 imap:Büro",
                    "im2 imap:Receipts"
                ]
            );
            assert_eq!(
                all("SELECT label_ids FROM messages ORDER BY account_id, id"),
                [
                    r#"["Label_7"]"#,
                    r#"["INBOX","imap:Büro"]"#,
                    r#"["imap:Receipts"]"#
                ]
            );
            assert_eq!(
                all("SELECT label_ids FROM threads ORDER BY account_id"),
                [r#"["Label_7"]"#, r#"["INBOX","imap:Büro"]"#]
            );
            assert_eq!(
                all("SELECT actions_json FROM mail_rules"),
                [r#"[{"kind":"addLabel","labelId":"imap:Receipts"},{"kind":"archive"}]"#]
            );
            assert_eq!(
                all("SELECT payload FROM outbox_ops"),
                [
                    r#"{"add":["imap:Receipts","name:Sift/Snoozed"],"ids":["m1"],"remove":["INBOX"]}"#
                ]
            );
            let previous = &all("SELECT previous_state_json FROM outbox_ops")[0];
            assert!(previous.contains(r#""labels":["imap:Büro"]"#), "{previous}");
            assert_eq!(
                all("SELECT role FROM imap_folders WHERE highestmodseq IS NULL"),
                ["all"]
            );
        };
        let db = Db::open(dir.path()).unwrap();
        let conn = db.pool.get().unwrap();
        check(&conn);
        // Once more over its own result.
        conn.execute_batch(
            "ALTER TABLE bodies DROP COLUMN rendered; DROP TABLE mutes; DROP TRIGGER thread_labels_new; DROP TRIGGER thread_labels_changed; DROP TRIGGER thread_labels_gone; DROP TABLE thread_labels; DROP TABLE label_counts; DROP INDEX threads_inbox_unread_idx; DROP INDEX messages_mine_idx; DROP TRIGGER names_new; DROP TRIGGER names_changed; DROP TRIGGER names_moved; DROP TRIGGER names_gone; DROP INDEX fts_rows_thread_idx; ALTER TABLE fts_rows DROP COLUMN thread_id; DROP VIEW message_names; DROP TABLE names_fts; DROP VIEW own_addresses; DROP TABLE addresses; ALTER TABLE messages DROP COLUMN delivered_to; DROP TABLE facts; DROP TABLE facts_read; DROP TABLE faces; DROP TABLE promises; DROP TABLE changed_drafts; DROP TABLE lessons; DROP TABLE rule_asks; DROP TABLE rule_examples; DROP TABLE rule_log; DROP TABLE rule_replies; DROP TABLE body_retries; DROP TABLE sorted; DROP TABLE sort_examples; DROP TABLE follow_ups;
             UPDATE schema_version SET version=24;",
        )
        .unwrap();
        drop(conn);
        drop(db);
        let db = Db::open(dir.path()).unwrap();
        check(&db.pool.get().unwrap());
    }

    #[tokio::test]
    async fn p1_t04_write_lane_serializes() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        db.write(|c| {
            c.execute(
                "CREATE TABLE IF NOT EXISTS t_lane (id INTEGER PRIMARY KEY, v INTEGER)",
                [],
            )?;
            c.execute("DELETE FROM t_lane", [])?;
            Ok(())
        })
        .await
        .unwrap();
        let mut hs = vec![];
        for i in 0..100 {
            let d = db.clone();
            hs.push(tokio::spawn(async move {
                d.write(move |c| {
                    c.execute("INSERT INTO t_lane (v) VALUES (?)", params![i])?;
                    Ok(())
                })
                .await
                .unwrap()
            }));
        }
        for h in hs {
            h.await.unwrap();
        }
        let n: i64 = db
            .read(|c| Ok(c.query_row("SELECT count(*) FROM t_lane", [], |r| r.get(0))?))
            .await
            .unwrap();
        assert_eq!(n, 100);
    }
}
