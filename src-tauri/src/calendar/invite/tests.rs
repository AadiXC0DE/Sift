use super::*;
use crate::db::attachments::AttPut;
use crate::db::messages::MsgUpsert;

const STOCKHOLM: Tz = chrono_tz::Europe::Stockholm;

/// From Google Calendar, shortened. London is an hour behind Stockholm.
const GOOGLE: &str = "BEGIN:VCALENDAR
PRODID:-//Google Inc//Google Calendar 70.9054//EN
VERSION:2.0
METHOD:REQUEST
BEGIN:VTIMEZONE
TZID:Europe/London
X-LIC-LOCATION:Europe/London
BEGIN:STANDARD
TZOFFSETFROM:+0100
TZOFFSETTO:+0000
TZNAME:GMT
DTSTART:19701025T020000
RRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU
END:STANDARD
END:VTIMEZONE
BEGIN:VEVENT
DTSTART;TZID=Europe/London:20990122T140000
DTEND;TZID=Europe/London:20990122T150000
RRULE:FREQ=WEEKLY;BYDAY=TH
DTSTAMP:20990110T090000Z
ORGANIZER;CN=\"Raman, Priya\":mailto:priya@studio.example
UID:abc123@google.com
ATTENDEE;CUTYPE=INDIVIDUAL;ROLE=REQ-PARTICIPANT;PARTSTAT=ACCEPTED;RSVP=TRUE;CN=Priya;X-NUM-GUESTS=0:mailto:priya@studio.example
ATTENDEE;CUTYPE=INDIVIDUAL;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:Nora@Studio.example
ATTENDEE;CUTYPE=ROOM;PARTSTAT=ACCEPTED;CN=Room 4:mailto:room4@studio.example
X-GOOGLE-CONFERENCE:https://meet.google.com/abc-defg-hij
LOCATION:Room 4\\, second floor
SEQUENCE:0
STATUS:CONFIRMED
SUMMARY:Design review\\; booking
END:VEVENT
END:VCALENDAR
";

struct Mailbox {
    state: AppState,
    account: String,
    _dir: tempfile::TempDir,
}

impl Mailbox {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let account = db
            .new_account("nora@studio.example", Some("Nora Lindqvist".into()), None)
            .await
            .unwrap();
        Self {
            state: AppState::new(db, dir.path().to_path_buf()),
            account: account.id,
            _dir: dir,
        }
    }

    async fn message(&self, id: &str, from: &str, at: i64, file: &str) -> MessageRef {
        let db = &self.state.db;
        db.messages_upsert(MsgUpsert {
            id: id.into(),
            account_id: self.account.clone(),
            thread_id: id.into(),
            internal_date: at,
            from_email: Some(from.into()),
            to_json: "[]".into(),
            subject: "Invitation".into(),
            rfc_message_id: Some(format!("<{id}@mail.example>")),
            ..Default::default()
        })
        .await
        .unwrap();
        db.attachments_put(AttPut {
            id: format!("{id}-ics"),
            account_id: self.account.clone(),
            message_id: id.into(),
            gmail_att_id: None,
            part_id: "1.3".into(),
            filename: None,
            mime: "text/calendar".into(),
            size: file.len() as i64,
            content_id: None,
            is_inline: true,
            data: Some(file.replace('\n', "\r\n").into_bytes()),
        })
        .await
        .unwrap();
        MessageRef::new(self.account.clone(), id)
    }

    async fn card(&self, message: &MessageRef) -> Invitation {
        get(&self.state, message, STOCKHOLM).await.unwrap().unwrap()
    }

    /// The prepared message of an operation: who gets it, and its bytes.
    async fn queued(&self, op_id: i64) -> (serde_json::Value, Vec<u8>) {
        let op = self.state.db.outbox_get(op_id).await.unwrap().unwrap();
        let payload: serde_json::Value = serde_json::from_str(&op.payload).unwrap();
        let raw = std::fs::read(payload["rawPath"].as_str().unwrap()).unwrap();
        (payload, raw)
    }
}

#[tokio::test]
async fn a_card_says_what_the_invitation_says() {
    let mailbox = Mailbox::new().await;
    let message = mailbox
        .message("m1", "priya@studio.example", 1, GOOGLE)
        .await;
    let card = mailbox.card(&message).await;
    assert_eq!(card.kind, Kind::Request);
    assert_eq!(card.title, "Design review; booking");
    assert_eq!(card.location, "Room 4, second floor");
    assert_eq!(card.repeats.as_deref(), Some("Every week on Thursday"));
    assert_eq!(card.join.unwrap().service, "Google Meet");
    let theirs = card.theirs.unwrap();
    assert_eq!(
        (theirs.place.as_str(), theirs.start.as_str()),
        ("London", "2099-01-22T14:00")
    );
    assert_eq!(card.when.first_day, "2099-01-22");
    assert_eq!(card.people.len(), 2, "a room is not a guest");
    assert_eq!(card.invited.as_deref(), Some("Nora@Studio.example"));
    assert!(card.can_answer && !card.changed && !card.outdated && !card.mine);
    assert_eq!((card.answer, card.delivery), (Answer::None, None));

    // Someone in London sees one time.
    let london = get(&mailbox.state, &message, chrono_tz::Europe::London).await;
    assert_eq!(london.unwrap().unwrap().theirs, None);
}

#[tokio::test]
async fn an_answer_is_a_reply_a_calendar_understands() {
    let mailbox = Mailbox::new().await;
    let message = mailbox
        .message("m1", "priya@studio.example", 1, GOOGLE)
        .await;
    let before = crate::db::now_ms();
    let (handle, card) = answer(&mailbox.state, &message, Answer::Accepted, STOCKHOLM)
        .await
        .unwrap();
    assert_eq!(
        (card.answer, card.delivery),
        (Answer::Accepted, Some(Delivery::Waiting))
    );
    assert!(
        handle.not_before >= before + 10_000,
        "the usual time to undo"
    );

    let (payload, raw) = mailbox.queued(handle.op_id).await;
    assert_eq!(
        payload["envelopeRecipients"],
        serde_json::json!(["priya@studio.example"])
    );
    assert_eq!(payload["from"], "nora@studio.example");
    let mail = mail_parser::MessageParser::new().parse(&raw).unwrap();
    assert_eq!(mail.subject(), Some("Accepted: Design review; booking"));
    assert!(String::from_utf8_lossy(&raw).contains("In-Reply-To: <m1@mail.example>"));
    let text = String::from_utf8_lossy(&raw);
    let head = text.to_lowercase();
    assert!(head.contains("content-type: multipart/alternative"));
    assert!(
        head.contains("content-type: text/calendar; method=\"reply\"")
            || head.contains("text/calendar; method=reply"),
        "{text}"
    );
    assert!(mail
        .body_text(0)
        .unwrap()
        .contains("Nora Lindqvist accepted “Design review; booking”."));

    let parts = crate::provider::imap::convert::parse_raw(&raw).unwrap();
    let file = &parts.inline[0];
    assert_eq!(file.mime, "text/calendar");
    let ics = String::from_utf8(file.data.clone()).unwrap();
    for line in [
        "METHOD:REPLY",
        "UID:abc123@google.com",
        "SEQUENCE:0",
        "DTSTART;TZID=Europe/London:20990122T140000",
        "TZID:Europe/London",
        "ORGANIZER;CN=\"Raman, Priya\":mailto:priya@studio.example",
    ] {
        assert!(
            ics.lines().any(|l| l == line),
            "{line} is missing in\n{ics}"
        );
    }
    let unfolded = crate::calendar::ics::unfold(ics.as_bytes());
    let people: Vec<&str> = unfolded
        .lines()
        .filter(|l| l.starts_with("ATTENDEE"))
        .collect();
    assert_eq!(
        people,
        ["ATTENDEE;PARTSTAT=ACCEPTED;CN=\"Nora Lindqvist\":mailto:Nora@Studio.example"],
        "only the user's own line"
    );
    assert!(unfolded.contains("\nDTSTAMP:20"));

    // Sift understands its own reply.
    let read = Invite::read(&file.data).unwrap();
    assert_eq!(
        (read.kind, read.event.people[0].answer),
        (Kind::Reply, Answer::Accepted)
    );
}

#[tokio::test]
async fn a_changed_mind_replaces_what_has_not_left_and_undo_forgets() {
    let mailbox = Mailbox::new().await;
    let message = mailbox
        .message("m1", "priya@studio.example", 1, GOOGLE)
        .await;
    let yes = answer(&mailbox.state, &message, Answer::Accepted, STOCKHOLM);
    let (first, _) = yes.await.unwrap();
    let (second, card) = answer(&mailbox.state, &message, Answer::Declined, STOCKHOLM)
        .await
        .unwrap();
    assert_eq!(card.answer, Answer::Declined);
    let db = &mailbox.state.db;
    assert_eq!(state(db, first.op_id).await, "cancelled");
    assert_eq!(state(db, second.op_id).await, "pending");
    assert!(take_back(&mailbox.state, second.op_id).await.unwrap());
    let card = mailbox.card(&message).await;
    assert_eq!(
        (card.answer, card.delivery, card.can_answer),
        (Answer::None, None, true)
    );
    let drafts = mailbox
        .state
        .db
        .drafts_count(&mailbox.account)
        .await
        .unwrap();
    assert_eq!(drafts, 0, "nothing is left in Drafts");
    assert!(!take_back(&mailbox.state, second.op_id).await.unwrap());
}

async fn state(db: &Db, id: i64) -> String {
    db.outbox_get(id).await.unwrap().unwrap().state
}

#[tokio::test]
async fn a_change_says_what_was_before_and_makes_the_old_card_silent() {
    let mailbox = Mailbox::new().await;
    let old = mailbox
        .message("m1", "priya@studio.example", 1, GOOGLE)
        .await;
    let (sent, _) = answer(&mailbox.state, &old, Answer::Accepted, STOCKHOLM)
        .await
        .unwrap();
    // It leaves.
    mailbox
        .state
        .db
        .outbox_set(sent.op_id, "done", 0, 0, None)
        .await
        .unwrap();
    let changed = GOOGLE
        .replace("SEQUENCE:0", "SEQUENCE:1")
        .replace("DTSTAMP:20990110", "DTSTAMP:20990111")
        .replace("0122T14", "0123T15")
        .replace("0122T15", "0123T16");
    let new = mailbox
        .message("m2", "priya@studio.example", 2, &changed)
        .await;
    let card = mailbox.card(&new).await;
    assert!(card.changed && card.can_answer);
    let before = card.before.unwrap();
    assert_eq!(before.when.unwrap().first_day, "2099-01-22");
    assert_eq!(before.location, None, "the place is the same");
    assert_eq!(
        (card.answer, card.earlier),
        (Answer::None, Answer::Accepted)
    );

    let card = mailbox.card(&old).await;
    assert!(card.outdated && !card.can_answer);
    assert_eq!(card.answer, Answer::Accepted);
    assert!(answer(&mailbox.state, &old, Answer::Declined, STOCKHOLM)
        .await
        .is_err());

    let cancelled = changed
        .replace("METHOD:REQUEST", "METHOD:CANCEL")
        .replace("SEQUENCE:1", "SEQUENCE:2");
    let gone = mailbox
        .message("m3", "priya@studio.example", 3, &cancelled)
        .await;
    let card = mailbox.card(&gone).await;
    assert_eq!(card.kind, Kind::Cancel);
    assert!(!card.can_answer);
    assert!(mailbox.card(&new).await.outdated);
}

#[tokio::test]
async fn a_stranger_cannot_replace_an_invitation() {
    let mailbox = Mailbox::new().await;
    let real = mailbox
        .message("m1", "priya@studio.example", 1, GOOGLE)
        .await;
    let forged = GOOGLE
        .replace("METHOD:REQUEST", "METHOD:CANCEL")
        .replace("SEQUENCE:0", "SEQUENCE:9")
        .replace(
            "ORGANIZER;CN=\"Raman, Priya\":mailto:priya@",
            "ORGANIZER:mailto:x@",
        );
    mailbox
        .message("m2", "priya@studio.example", 2, &forged)
        .await;
    let card = mailbox.card(&real).await;
    assert!(!card.outdated && card.can_answer);
}

#[tokio::test]
async fn one_day_of_a_series_is_answered_as_that_day() {
    let mailbox = Mailbox::new().await;
    let one = GOOGLE
        .replace(
            "RRULE:FREQ=WEEKLY;BYDAY=TH\n",
            "RECURRENCE-ID;TZID=Europe/London:20990129T140000\n",
        )
        .replace("0122T", "0130T");
    let message = mailbox.message("m1", "priya@studio.example", 1, &one).await;
    let card = mailbox.card(&message).await;
    assert!(card.single && card.repeats.is_none());
    let (handle, _) = answer(&mailbox.state, &message, Answer::Tentative, STOCKHOLM)
        .await
        .unwrap();
    let (_, raw) = mailbox.queued(handle.op_id).await;
    let parts = crate::provider::imap::convert::parse_raw(&raw).unwrap();
    let ics = String::from_utf8(parts.inline[0].data.clone()).unwrap();
    assert!(
        ics.contains("RECURRENCE-ID;TZID=Europe/London:20990129T140000\r\n"),
        "{ics}"
    );
    assert!(ics.contains("PARTSTAT=TENTATIVE"));
    // The series itself was not answered.
    let series = mailbox
        .message("m2", "priya@studio.example", 0, GOOGLE)
        .await;
    assert_eq!(mailbox.card(&series).await.answer, Answer::None);
}

#[tokio::test]
async fn only_somebody_who_was_invited_can_answer() {
    let mailbox = Mailbox::new().await;
    let without_me = GOOGLE.replace("Nora@Studio.example", "team@studio.example");
    // From the organizer: the user is in the group.
    let direct = mailbox
        .message("m1", "priya@studio.example", 1, &without_me)
        .await;
    let card = mailbox.card(&direct).await;
    assert!(card.can_answer);
    assert_eq!(card.invited.as_deref(), Some("nora@studio.example"));
    // Passed on by somebody else.
    let forwarded = mailbox
        .message("m2", "tom@else.example", 2, &without_me)
        .await;
    let card = mailbox.card(&forwarded).await;
    assert!(!card.can_answer && card.invited.is_none());
    assert!(
        answer(&mailbox.state, &forwarded, Answer::Accepted, STOCKHOLM)
            .await
            .is_err()
    );

    // The mail of another account that arrives here is answered from there.
    let home = mailbox
        .state
        .db
        .new_account("home@post.example", None, None)
        .await
        .unwrap();
    let theirs = GOOGLE.replace("Nora@Studio.example", "home@post.example");
    let message = mailbox.message("m3", "tom@else.example", 3, &theirs).await;
    let (handle, _) = answer(&mailbox.state, &message, Answer::Accepted, STOCKHOLM)
        .await
        .unwrap();
    let (payload, _) = mailbox.queued(handle.op_id).await;
    assert_eq!(payload["from"], "home@post.example");
    let op = mailbox
        .state
        .db
        .outbox_get(handle.op_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(op.account_id, home.id);
}

/// Invited under another address, the user answers under that one: the calendar
/// of the organizer has no other guest to put it to.
#[tokio::test]
async fn an_answer_comes_from_the_address_that_was_invited() {
    let mailbox = Mailbox::new().await;
    let studio = crate::addresses::Change {
        email: "studio@studio.example".into(),
        name: Some("The Studio".into()),
        is_new: true,
        ..Default::default()
    };
    crate::addresses::save(&mailbox.state.db, &mailbox.account, studio)
        .await
        .unwrap();
    let file = GOOGLE.replace("Nora@Studio.example", "Studio@studio.example");
    let message = mailbox
        .message("m1", "priya@studio.example", 1, &file)
        .await;
    let card = mailbox.card(&message).await;
    assert!(card.can_answer && !card.mine);
    assert_eq!(card.invited.as_deref(), Some("Studio@studio.example"));
    let (handle, card) = answer(&mailbox.state, &message, Answer::Accepted, STOCKHOLM)
        .await
        .unwrap();
    assert_eq!(card.answer, Answer::Accepted);
    let (payload, raw) = mailbox.queued(handle.op_id).await;
    assert_eq!(payload["from"], "studio@studio.example");
    let mail = mail_parser::MessageParser::new().parse(&raw).unwrap();
    let from = mail.from().unwrap().first().unwrap();
    assert_eq!(
        (from.name(), from.address()),
        (Some("The Studio"), Some("studio@studio.example"))
    );
    assert!(String::from_utf8_lossy(&raw).contains("mailto:Studio@studio.example"));
    let db = &mailbox.state.db;
    let op = db.outbox_get(handle.op_id).await.unwrap().unwrap();
    let draft = db.drafts_get(&op.draft_id.unwrap()).await.unwrap().unwrap();
    assert_eq!(draft.from_email.as_deref(), Some("studio@studio.example"));
}

#[tokio::test]
async fn what_cannot_be_answered_has_no_buttons() {
    let mailbox = Mailbox::new().await;
    let over = GOOGLE
        .replace("2099", "2020")
        .replace("RRULE:FREQ=WEEKLY;BYDAY=TH\n", "");
    for (id, file, why) in [
        ("a", over, "over"),
        (
            "b",
            GOOGLE.replace("METHOD:REQUEST", "METHOD:PUBLISH"),
            "nobody asks",
        ),
        (
            "c",
            GOOGLE.replace("mailto:priya@studio.example", "https://x.example"),
            "no address",
        ),
        (
            "d",
            GOOGLE.replace(
                "mailto:priya@studio.example",
                "mailto:a@b.example%0d%0aBcc:%20c@d.example",
            ),
            "a trick",
        ),
        (
            "e",
            GOOGLE.replace("UID:abc123@google.com\n", ""),
            "no identity",
        ),
        (
            "f",
            GOOGLE.replace(
                "ORGANIZER;CN=\"Raman, Priya\":mailto:priya",
                "ORGANIZER:mailto:nora",
            ),
            "the user's own",
        ),
    ] {
        let message = mailbox.message(id, "priya@studio.example", 1, &file).await;
        let card = mailbox.card(&message).await;
        assert!(!card.can_answer, "{why}");
        assert!(
            answer(&mailbox.state, &message, Answer::Accepted, STOCKHOLM)
                .await
                .is_err(),
            "{why}"
        );
    }
    let broken = mailbox
        .message("z", "x@y.example", 1, "BEGIN:VCALENDAR\nnonsense")
        .await;
    assert!(get(&mailbox.state, &broken, STOCKHOLM)
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn an_answer_that_failed_is_shown_as_not_sent() {
    let mailbox = Mailbox::new().await;
    let message = mailbox
        .message("m1", "priya@studio.example", 1, GOOGLE)
        .await;
    let (sent, _) = answer(&mailbox.state, &message, Answer::Accepted, STOCKHOLM)
        .await
        .unwrap();
    let db = &mailbox.state.db;
    db.outbox_mark_failed(sent.op_id, "smtp", "no")
        .await
        .unwrap();
    let card = mailbox.card(&message).await;
    assert_eq!(
        (card.answer, card.delivery),
        (Answer::Accepted, Some(Delivery::Failed))
    );
    assert!(card.can_answer);

    // Another answer takes its place: the old one can't be sent afterwards.
    answer(&mailbox.state, &message, Answer::Declined, STOCKHOLM)
        .await
        .unwrap();
    assert!(db.outbox_retry(sent.op_id, false).await.is_err());
    let card = mailbox.card(&message).await;
    assert_eq!(
        (card.answer, card.delivery),
        (Answer::Declined, Some(Delivery::Waiting))
    );
}

/// A guest knows the identity and the organizer of the event, and can write
/// both into a file of their own.
#[tokio::test]
async fn a_guest_cannot_cancel_the_meeting_for_somebody_else() {
    let mailbox = Mailbox::new().await;
    let message = mailbox
        .message("m1", "priya@studio.example", 1, GOOGLE)
        .await;
    let forged = GOOGLE
        .replace("METHOD:REQUEST", "METHOD:CANCEL")
        .replace("SEQUENCE:0", "SEQUENCE:9");
    assert_ne!(forged, GOOGLE);
    mailbox
        .message("m2", "mallory@else.example", 2, &forged)
        .await;
    let card = mailbox.card(&message).await;
    assert!(!card.outdated && card.can_answer);
    mailbox
        .message("m3", "priya@studio.example", 3, &forged)
        .await;
    assert!(mailbox.card(&message).await.outdated);
}

/// How Outlook and an app password account deliver one: no name, no
/// disposition, beside the text.
#[test]
fn an_unnamed_calendar_part_is_kept_when_mail_is_read() {
    let raw = format!(
        "From: Priya <priya@studio.example>\r\nSubject: Invitation\r\nMessage-ID: <1@x.example>\r\nContent-Type: multipart/alternative; boundary=\"A\"\r\n\r\n--A\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nPlease come.\r\n--A\r\nContent-Type: text/calendar; charset=\"utf-8\"; method=REQUEST\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n--A--\r\n",
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, GOOGLE)
    );
    let parsed = crate::provider::imap::convert::parse_raw(raw.as_bytes()).unwrap();
    assert_eq!(parsed.text.as_deref().map(str::trim), Some("Please come."));
    assert_eq!((parsed.attachments.len(), parsed.inline.len()), (0, 1));
    assert_eq!(parsed.inline[0].part_id, "2");
    let invite = Invite::read(&parsed.inline[0].data).unwrap();
    assert_eq!(invite.kind, Kind::Request);
}
