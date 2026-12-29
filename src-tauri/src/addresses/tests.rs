use super::*;
use crate::provider::SendAs;
use serde_json::json;

const MAIN: &str = "ada@gmail.com";
const SHOP: &str = "hello@lovelace.example";

async fn open() -> (Db, tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let account = db
        .new_account(MAIN, Some("Ada Lovelace".into()), None)
        .await;
    (db, dir, account.unwrap().id)
}

fn new(email: &str, name: &str, signature: Option<&str>) -> Change {
    Change {
        email: email.into(),
        name: Some(name.into()),
        signature_html: signature.map(str::to_string),
        is_default: false,
        is_new: true,
    }
}

async fn account(db: &Db, id: &str) -> Account {
    db.accounts_get(id).await.unwrap().unwrap()
}

fn draft(account: &str, from: &str) -> Draft {
    Draft {
        account_id: account.into(),
        from_email: Some(from.into()),
        to_json: vec![crate::dto::Address {
            n: None,
            e: "bob@example.org".into(),
            me: None,
        }],
        ..Default::default()
    }
}

#[tokio::test]
async fn an_address_has_a_name_and_a_signature_of_its_own_or_those_of_the_account() {
    let (db, _dir, id) = open().await;
    save(
        &db,
        &id,
        new(
            " Hello@Lovelace.example ",
            " Lovelace & Co ",
            Some("<p>L&amp;C</p>"),
        ),
    )
    .await
    .unwrap();
    save(&db, &id, new("ada+shop@gmail.com", " ", None))
        .await
        .unwrap();
    let a = account(&db, &id).await;
    let known: Vec<_> = a.addresses.iter().map(|o| o.email.as_str()).collect();
    assert_eq!(known, [SHOP, "ada+shop@gmail.com"]);
    assert_eq!(
        a.addresses[0].signature_html.as_deref(),
        Some("<p>L&amp;C</p>")
    );
    assert_eq!(a.addresses[1].signature_html, None);

    let shown = |from: Option<&str>| {
        let i = a.identity(from);
        (i.email, i.display_name.unwrap_or_default())
    };
    let ada = "Ada Lovelace".to_string();
    assert_eq!(shown(None), (MAIN.into(), ada.clone()));
    assert_eq!(shown(Some("ADA@gmail.com")), (MAIN.into(), ada.clone()));
    assert_eq!(shown(Some(SHOP)), (SHOP.into(), "Lovelace & Co".into()));
    assert_eq!(
        shown(Some("ada+shop@gmail.com")),
        ("ada+shop@gmail.com".into(), ada)
    );

    // The main one is edited in the same form, and stays where it was.
    let main = Change {
        is_new: false,
        ..new(MAIN, "Ada L.", Some("<p>Ada</p>"))
    };
    save(&db, &id, main).await.unwrap();
    let a = account(&db, &id).await;
    assert_eq!(
        (a.display_name.as_deref(), a.signature_html.as_deref()),
        (Some("Ada L."), Some("<p>Ada</p>"))
    );
    assert_eq!(a.addresses.len(), 2);
}

#[tokio::test]
async fn one_address_is_for_new_mail_and_the_main_one_when_none_is() {
    let (db, _dir, id) = open().await;
    assert_eq!(account(&db, &id).await.writes_from(), MAIN);
    for email in [SHOP, "ada@old.example"] {
        let change = Change {
            is_default: true,
            ..new(email, "", None)
        };
        save(&db, &id, change).await.unwrap();
        assert_eq!(account(&db, &id).await.writes_from(), email);
    }
    remove(&db, &id, "ada@old.example").await.unwrap();
    assert_eq!(account(&db, &id).await.writes_from(), MAIN);
    let again = |email: &str| Change {
        is_new: false,
        is_default: true,
        ..new(email, "", None)
    };
    save(&db, &id, again(SHOP)).await.unwrap();
    save(&db, &id, again(MAIN)).await.unwrap();
    assert_eq!(account(&db, &id).await.writes_from(), MAIN);
}

#[tokio::test]
async fn what_makes_no_sense_is_refused_in_words() {
    let (db, _dir, id) = open().await;
    db.new_account("home@post.example", None, None)
        .await
        .unwrap();
    save(&db, &id, new(SHOP, "", None)).await.unwrap();
    for (email, why) in [
        ("hello", "typo"),
        ("hello@lovelace", "typo"),
        ("a@b.example\r\nBcc: x@y.example", "typo"),
        (MAIN, "already"),
        ("HELLO@lovelace.example", "already"),
        ("home@post.example", "of its own"),
    ] {
        let e = save(&db, &id, new(email, "", None)).await.unwrap_err();
        assert!(e.to_string().contains(why), "{email}: {e}");
    }
    let long = new("b@lovelace.example", &"x".repeat(101), None);
    assert!(save(&db, &id, long).await.is_err());
    let long = new("b@lovelace.example", "", Some(&"x".repeat(20_001)));
    assert!(save(&db, &id, long).await.is_err());
    assert_eq!(account(&db, &id).await.addresses.len(), 1);
}

#[test]
fn a_signature_is_text_with_links_and_lists() {
    let kept = r#"<p><strong>Ada</strong><br><a href="https://lovelace.example">Site</a></p><ul><li>One</li></ul>"#;
    assert_eq!(clean_signature(kept), kept);
    let bad = r#"<p onclick="x()" style="position:fixed">Hi<script>alert(1)</script><img src="https://t.example/p.gif"><a href="javascript:x()">link</a></p>"#;
    assert_eq!(clean_signature(bad), "<p>Hi<a>link</a></p>");
    assert_eq!(clean_signature("<p></p><p><br></p>"), "");
}

/// A draft must survive that its address is taken out, and must not leave.
#[tokio::test]
async fn a_draft_keeps_its_address_and_only_the_users_own_are_sent_from() {
    let (db, _dir, id) = open().await;
    let home = db
        .new_account("home@post.example", None, None)
        .await
        .unwrap()
        .id;
    save(&db, &id, new(SHOP, "Shop", None)).await.unwrap();
    let e = db
        .drafts_upsert(&draft(&id, "boss@corp.example"), None)
        .await;
    assert!(e.unwrap_err().to_string().contains("boss@corp.example"));

    // Named with another account, it goes to the one that has it.
    let moved = db.drafts_upsert(&draft(&home, SHOP), None).await.unwrap();
    assert_eq!(moved.account_id, id);
    let own = db.drafts_upsert(&draft(&id, SHOP), None).await.unwrap();
    assert_eq!(own.account_id, id);
    assert_eq!(identity_for(&db, &own).await.unwrap().email, SHOP);

    remove(&db, &id, SHOP).await.unwrap();
    let edited = Draft {
        subject: "More".into(),
        ..own
    };
    let kept = db.drafts_upsert(&edited, Some(1)).await.unwrap();
    assert_eq!(
        (kept.from_email.as_deref(), kept.subject.as_str()),
        (Some(SHOP), "More")
    );
    let e = identity_for(&db, &kept).await.unwrap_err();
    assert_eq!(e.code(), "from_not_authorized");
}

#[tokio::test]
async fn an_address_goes_with_its_account_and_another_account_keeps_the_same_one() {
    let (db, _dir, id) = open().await;
    let home = db
        .new_account("home@post.example", None, None)
        .await
        .unwrap()
        .id;
    for account in [&id, &home] {
        save(&db, account, new(SHOP, "", None)).await.unwrap();
    }
    db.accounts_remove(&id).await.unwrap();
    assert_eq!(account(&db, &home).await.addresses.len(), 1);
    let count =
        db.read(|c| Ok(c.query_row("SELECT count(*) FROM addresses", [], |r| r.get::<_, i64>(0))?));
    assert_eq!(count.await.unwrap(), 1);
}

async fn sent_from(db: &Db, account: &str, id: &str, from: &str, days_ago: i64, by_me: bool) {
    db.messages_upsert(crate::db::messages::MsgUpsert {
        id: id.into(),
        account_id: account.into(),
        thread_id: id.into(),
        internal_date: now_ms() - days_ago * 86_400_000,
        from_name: Some("Ada at work".into()),
        from_email: Some(from.into()),
        is_sent_by_me: by_me,
        ..Default::default()
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn only_addresses_that_were_sent_from_are_suggested_and_a_no_is_remembered() {
    let (db, _dir, id) = open().await;
    db.accounts_set_auth_kind(&id, "app_password")
        .await
        .unwrap();
    for (n, (from, days, mine)) in [
        (SHOP, 3, true),
        ("Hello@Lovelace.example", 2, true),
        ("sales@lovelace.example", 20, true),
        (MAIN, 1, true),
        ("bob@example.org", 1, false),
        ("old@job.example", 700, true),
    ]
    .into_iter()
    .enumerate()
    {
        sent_from(&db, &id, &format!("m{n}"), from, days, mine).await;
    }
    let found = |s: Vec<Suggestion>| s.into_iter().map(|s| s.email).collect::<Vec<_>>();
    let all = suggestions(&db, &id).await.unwrap();
    assert_eq!(all[0].name.as_deref(), Some("Ada at work"));
    assert_eq!(found(all), [SHOP, "sales@lovelace.example"]);
    remove(&db, &id, "sales@lovelace.example").await.unwrap();
    save(&db, &id, new(SHOP, "", None)).await.unwrap();
    assert!(suggestions(&db, &id).await.unwrap().is_empty());
    remove(&db, &id, SHOP).await.unwrap();
    assert!(suggestions(&db, &id).await.unwrap().is_empty());

    // Not wanted is not "me" either, and it can still be added by hand.
    let own = db.read(all_own).await.unwrap();
    assert_eq!(own, HashSet::from([MAIN.to_string()]));
    save(&db, &id, new("sales@lovelace.example", "", None))
        .await
        .unwrap();
    assert_eq!(account(&db, &id).await.addresses.len(), 1);
}

/// Gmail's list, without a Gmail.
fn listed(all: &[(&str, bool, bool)]) -> Vec<SendAs> {
    all.iter()
        .map(|(email, is_primary, verified)| SendAs {
            email: email.to_string(),
            display_name: Some("From Gmail".into()),
            is_primary: *is_primary,
            verified: *verified,
        })
        .collect()
}

#[tokio::test]
async fn gmails_list_is_followed_and_what_was_written_here_stays() {
    let (db, _dir, id) = open().await;
    let all = [
        (MAIN, true, true),
        (SHOP, false, true),
        ("new@lovelace.example", false, false),
    ];
    assert!(gmail::adopt(&db, &id, listed(&all)).await.unwrap());
    let a = account(&db, &id).await;
    assert_eq!(
        a.addresses.len(),
        1,
        "an address that isn't confirmed can't be used"
    );
    assert_eq!(a.addresses[0].name.as_deref(), Some("From Gmail"));

    let own = Change {
        is_new: false,
        ..new(SHOP, "The shop", Some("<p>S</p>"))
    };
    save(&db, &id, own).await.unwrap();
    assert!(!gmail::adopt(&db, &id, listed(&all)).await.unwrap());
    // Gone from Gmail: kept, marked and not sent from.
    assert!(gmail::adopt(&db, &id, listed(&all[..1])).await.unwrap());
    let a = account(&db, &id).await;
    assert!(a.addresses[0].gone);
    assert_eq!(a.addresses[0].name.as_deref(), Some("The shop"));
    let e = check(&db, &id, SHOP).await.unwrap_err();
    assert_eq!(e.code(), "from_changed");
    assert!(gmail::adopt(&db, &id, listed(&all)).await.unwrap());
    assert!(check(&db, &id, SHOP).await.is_ok());

    // Taken out here, it can be had back without a visit to Gmail.
    remove(&db, &id, SHOP).await.unwrap();
    assert!(!gmail::adopt(&db, &id, listed(&all)).await.unwrap());
    assert!(account(&db, &id).await.addresses.is_empty());
    assert_eq!(suggestions(&db, &id).await.unwrap()[0].email, SHOP);
}

#[tokio::test]
async fn addresses_travel_in_the_setup_and_wait_for_their_account() {
    let (old, _a, id) = open().await;
    old.new_account("home@post.example", None, None)
        .await
        .unwrap();
    save(
        &old,
        &id,
        Change {
            is_default: true,
            ..new(SHOP, "Shop", Some(""))
        },
    )
    .await
    .unwrap();
    save(&old, &id, new("ada+x@gmail.com", "", None))
        .await
        .unwrap();
    let main = Change {
        is_new: false,
        ..new(MAIN, "Ada", Some("<p>Ada</p>"))
    };
    save(&old, &id, main).await.unwrap();
    let file = crate::portable::export(&old).await.unwrap();
    assert!(
        !file.contains("home@post.example"),
        "nothing to say about it"
    );

    let dir = tempfile::tempdir().unwrap();
    let new_computer = Db::open(dir.path()).unwrap();
    let other = new_computer
        .new_account("bo@example.org", None, None)
        .await
        .unwrap();
    crate::portable::import(&new_computer, &file).await.unwrap();
    assert!(account(&new_computer, &other.id).await.addresses.is_empty());
    let ada = new_computer.new_account(MAIN, None, None).await.unwrap();
    setup::connected(&new_computer, &ada).await.unwrap();
    let (before, after) = (
        account(&old, &id).await,
        account(&new_computer, &ada.id).await,
    );
    assert_eq!(before.addresses, after.addresses);
    assert_eq!(
        (after.display_name, after.signature_html),
        (before.display_name, before.signature_html)
    );
    // Only once: what is changed afterwards stays changed.
    remove(&new_computer, &ada.id, SHOP).await.unwrap();
    setup::connected(&new_computer, &ada).await.unwrap();
    assert_eq!(account(&new_computer, &ada.id).await.addresses.len(), 1);

    // Where it came from nothing changes, and a bad file changes nothing.
    crate::portable::import(&old, &file).await.unwrap();
    assert_eq!(account(&old, &id).await.addresses, before.addresses);
    let bad = json!({ "format": "sift-setup", "version": 1, "settings": { "theme": "dark" },
        "addresses": [{ "account": MAIN, "others": [{ "email": "not one" }] }] });
    assert!(crate::portable::import(&old, &bad.to_string())
        .await
        .is_err());
    assert_eq!(old.settings_get().await.unwrap().theme, "system");
}
