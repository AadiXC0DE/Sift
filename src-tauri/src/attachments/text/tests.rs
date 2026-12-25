use super::*;
use crate::db::attachments::AttPut;
use crate::db::messages::MsgUpsert;
use crate::search::{local::search_page, query};
use lopdf::encryption::{EncryptionState, EncryptionVersion, Permissions};
use lopdf::{dictionary, Document, Object, Stream};
use std::io::Write;

fn read_now(kind: Kind, bytes: &[u8]) -> Outcome {
    read_with(kind, bytes, MAX_TEXT, TIME_LIMIT)
}

fn text_of(kind: Kind, bytes: &[u8]) -> String {
    match read_now(kind, bytes) {
        Outcome::Text(text) => text,
        other => panic!("no text: {other:?}"),
    }
}

/// A PDF whose pages draw `pages`, with one font and one picture to use.
fn pdf_document(pages: &[&str]) -> Document {
    let mut doc = Document::with_version("1.5");
    let tree = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
        "FirstChar" => 32, "LastChar" => 126,
        "Widths" => vec![Object::Integer(500); 95],
    });
    let picture = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1,
            "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
        },
        vec![0],
    ));
    let form = doc.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form" },
        b"BT /F1 10 Tf 50 50 Td (Inside a form) Tj ET".to_vec(),
    ));
    let resources = doc.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font },
        "XObject" => dictionary! { "Im1" => picture, "Fm1" => form },
    });
    let kids: Vec<Object> = pages
        .iter()
        .map(|page| {
            let mut content = Stream::new(dictionary! {}, page.as_bytes().to_vec());
            content.compress().unwrap();
            let content = doc.add_object(content);
            doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => tree, "Contents" => content, "Resources" => resources,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            })
            .into()
        })
        .collect();
    let count = kids.len() as i64;
    doc.objects.insert(
        tree,
        dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }.into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", catalog);
    doc
}

fn saved(mut doc: Document) -> Vec<u8> {
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

fn pdf(pages: &[&str]) -> Vec<u8> {
    saved(pdf_document(pages))
}

fn encrypted(owner: &str, user: &str) -> Vec<u8> {
    let mut doc = pdf_document(&["BT /F1 12 Tf 72 700 Td (The secret clause) Tj ET"]);
    let id = Object::string_literal("0123456789abcdef");
    doc.trailer.set("ID", vec![id.clone(), id]);
    let version = EncryptionVersion::V2 {
        document: &doc,
        owner_password: owner,
        user_password: user,
        key_length: 128,
        permissions: Permissions::all(),
    };
    let state = EncryptionState::try_from(version).unwrap();
    doc.encrypt(&state).unwrap();
    saved(doc)
}

fn zipped(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, content) in parts {
        zip.start_file(*name, options).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const WORD: &str = r#"<?xml version="1.0"?><w:document xmlns:w="w" xmlns:mc="mc"><w:body>"#;

fn docx(body: &str) -> Vec<u8> {
    let document = format!("{WORD}{body}</w:body></w:document>");
    zipped(&[
        ("[Content_Types].xml", "<Types/>"),
        ("word/document.xml", &document),
        (
            "word/footnotes.xml",
            r#"<w:footnotes xmlns:w="w"><w:footnote><w:p><w:r><w:t>Without VAT</w:t></w:r></w:p></w:footnote></w:footnotes>"#,
        ),
    ])
}

fn xlsx() -> Vec<u8> {
    zipped(&[
        (
            "xl/workbook.xml",
            r#"<workbook xmlns:r="r"><sheets><sheet name="Q3 &amp; Q4" sheetId="1" r:id="rId7"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships><Relationship Id="rId7" Target="worksheets/first.xml"/></Relationships>"#,
        ),
        (
            "xl/sharedStrings.xml",
            "<sst><si><t>Supplier</t></si><si><r><t>Print </t></r><r><t>Works</t></r></si></sst>",
        ),
        (
            "xl/styles.xml",
            r#"<styleSheet><numFmts><numFmt numFmtId="170" formatCode="dd\.mm\.yyyy"/></numFmts>
               <cellStyleXfs><xf numFmtId="0"/></cellStyleXfs>
               <cellXfs><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="170"/></cellXfs></styleSheet>"#,
        ),
        (
            "xl/worksheets/first.xml",
            r#"<worksheet><sheetData>
               <row><c t="s"><v>0</v></c><c t="inlineStr"><is><t>Paid on</t></is></c><c t="str"><v>Total</v></c></row>
               <row/>
               <row><c t="s"><v>1</v></c><c s="2"><v>46094</v></c><c><v>1249.9000000000001</v></c><c t="b"><v>1</v></c><c s="1"><v>46094.75</v></c></row>
               </sheetData></worksheet>"#,
        ),
    ])
}

#[test]
fn files_are_known_by_name_and_then_by_type() {
    let of = |name: &str, mime: &str| kind(Some(name).filter(|n| !n.is_empty()), mime);
    assert_eq!(of("Offer.PDF", "application/octet-stream"), Some(Kind::Pdf));
    assert_eq!(of("", "text/plain; charset=utf-8"), Some(Kind::Plain));
    assert_eq!(of("invite.ics", "text/calendar"), Some(Kind::Calendar));
    assert_eq!(of("photo.jpg", "image/jpeg"), None);
    assert_eq!(of("old.doc", "application/msword"), None);
}

#[test]
fn a_pdf_gets_its_words_and_lines_back() {
    let text = text_of(
        Kind::Pdf,
        &pdf(&[
            // Letters pushed apart within a word, words apart without a space,
            // a word that goes on in a second piece, a new line, and a form.
            "BT /F1 10 Tf 72 700 Td [(No)-20(tice) -400 (period)] TJ 0 -14 Td (sixty) Tj 30 0 Td (days) Tj ET
             BT /F1 10 Tf 1 0 0 1 72 600 Tm (Agree) Tj 1 0 0 1 97 600 Tm (ment) Tj ET
             q 1 0 0 1 0 100 cm /Fm1 Do Q",
            "BT /F1 10 Tf 72 700 Td (Page two \\251 2026) Tj ET",
        ]),
    );
    assert_eq!(
        text,
        "Notice period\nsixty days\nAgreement\nInside a form\n\nPage two © 2026"
    );
    // The one from the demo mailbox has no table of widths.
    let demo = crate::demo::one_page_pdf(&["First line", "Second line"]);
    assert_eq!(text_of(Kind::Pdf, &demo), "First line\nSecond line");
}

#[test]
fn a_scan_a_password_and_damage_are_told_apart() {
    let scan = pdf(&["q 595 0 0 842 0 0 cm /Im1 Do Q"]);
    assert_eq!(read_now(Kind::Pdf, &scan), Outcome::Empty);
    assert_eq!(
        read_now(Kind::Pdf, &encrypted("o", "open sesame")),
        Outcome::Locked
    );
    // Only printing is restricted: every reader opens it.
    assert_eq!(text_of(Kind::Pdf, &encrypted("o", "")), "The secret clause");
    let whole = pdf(&["BT /F1 12 Tf (x) Tj ET"]);
    for broken in [&whole[..whole.len() / 3], b"%PDF-1.7", b"", b"<html>"] {
        assert_eq!(read_now(Kind::Pdf, broken), Outcome::Failed);
    }
    for kind in [Kind::Word, Kind::Excel] {
        assert_eq!(read_now(kind, b"PK\x03\x04 not really"), Outcome::Failed);
        assert_eq!(
            read_now(kind, &zipped(&[("a.txt", "hello")])),
            Outcome::Failed
        );
        let mut locked = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1".to_vec();
        locked.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(read_now(kind, &locked), Outcome::Locked);
    }
    assert_eq!(
        read_now(Kind::Plain, b"\x7fELF\0\0\x01\x02"),
        Outcome::Failed
    );
}

/// Every cut and every changed byte of a small file: nothing may crash.
#[test]
fn damaged_files_never_panic() {
    let files = [
        (
            Kind::Pdf,
            pdf(&["BT /F1 12 Tf 72 700 Td [(ab) -900 (c)] TJ ET /Fm1 Do"]),
        ),
        (
            Kind::Word,
            docx("<w:p><w:r><w:t>a &amp; b</w:t></w:r></w:p>"),
        ),
        (Kind::Excel, xlsx()),
    ];
    for (kind, file) in files {
        for at in (0..file.len()).step_by(7) {
            read_with(kind, &file[..at], 1_000, Duration::from_secs(1));
            let mut changed = file.clone();
            changed[at] = changed[at].wrapping_add(0x55);
            read_with(kind, &changed, 1_000, Duration::from_secs(1));
        }
    }
}

#[test]
fn word_keeps_paragraphs_tables_and_notes() {
    let cell = |text: &str| format!("<w:tc><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>");
    let body = format!(
        "<w:p><w:r><w:t>Fee &amp; ter</w:t></w:r><w:r><w:t>ms &#8364;5</w:t></w:r></w:p>
         <w:p><w:r><w:t>Kept</w:t><w:tab/><w:t>here</w:t></w:r><w:del><w:r><w:delText>struck out</w:delText></w:r></w:del></w:p>
         <w:tbl><w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl>
         <mc:AlternateContent><mc:Choice><w:p><w:r><w:t>Once</w:t></w:r></w:p></mc:Choice>
         <mc:Fallback><w:p><w:r><w:t>Once</w:t></w:r></w:p></mc:Fallback></mc:AlternateContent>",
        cell("Design"),
        cell("4,000"),
        cell("Build"),
        cell("9,000"),
    );
    assert_eq!(
        text_of(Kind::Word, &docx(&body)),
        "Fee & terms €5\nKept here\nDesign \t4,000\nBuild \t9,000\nOnce\n\nWithout VAT"
    );
}

#[test]
fn excel_shows_what_the_cells_show() {
    assert_eq!(
        text_of(Kind::Excel, &xlsx()),
        "Q3 & Q4\nSupplier\tPaid on\tTotal\nPrint Works\t2026-03-13\t1249.9\tTRUE\t2026-03-13 18:00"
    );
    assert!(!is_date("0.00\" days\"") && !is_date("[Red]0") && is_date("d mmm yy"));
}

fn is_date(code: &str) -> bool {
    office::is_date_format(code)
}

#[test]
fn plain_files_in_old_and_new_encodings() {
    assert_eq!(text_of(Kind::Plain, "a;b\r\nü;2".as_bytes()), "a;b\nü;2");
    assert_eq!(text_of(Kind::Plain, b"caf\xe9"), "café");
    assert_eq!(
        text_of(Kind::Plain, b"Fees ........ 3  \n\n\n\n_______\n"),
        "Fees ... 3\n\n___"
    );
    let utf16: Vec<u8> = [0xfeff]
        .into_iter()
        .chain("Größe".encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(text_of(Kind::Plain, &utf16), "Größe");
    let ics = "BEGIN:VCALENDAR\r\nPRODID:-//x\r\nBEGIN:VEVENT\r\nUID:77\r\nSUMMARY:Handover\\, part 2\r\nATTENDEE;CN=\"Lee, Ana\";ROLE=REQ-PARTICIPANT:mailto:ana@x.example\r\nLOCATION:The old har\r\n bour\r\nEND:VEVENT\r\n";
    assert_eq!(
        text_of(Kind::Calendar, ics.as_bytes()),
        "SUMMARY: Handover, part 2\nATTENDEE: Lee, Ana ana@x.example\nLOCATION: The old harbour"
    );
}

#[test]
fn files_made_to_explode_are_refused() {
    let started = std::time::Instant::now();
    // 200 MB of spaces in 200 kB.
    let blank = " ".repeat(200 * 1024 * 1024);
    let bomb = zipped(&[("word/document.xml", &format!("{WORD}{blank}"))]);
    assert!(bomb.len() < 1024 * 1024);
    assert_eq!(read_now(Kind::Word, &bomb), Outcome::TooLarge);

    // The same in a PDF: one page that is too large does not hide the others.
    let page = format!("BT /F1 12 Tf (never read) Tj ET{}", &blank[..20 << 20]);
    let bomb = pdf(&[&page, "BT /F1 12 Tf (a normal page) Tj ET"]);
    assert_eq!(text_of(Kind::Pdf, &bomb), "a normal page");

    // Millions of values in a packed group, which would be read at once.
    let mut doc = pdf_document(&["BT /F1 12 Tf (x) Tj ET"]);
    let mut group = Stream::new(
        dictionary! { "Type" => "ObjGroup", "N" => 1, "First" => 5 },
        format!("99 0 [{}]", "0 ".repeat(3_000_000)).into_bytes(),
    );
    group.compress().unwrap();
    doc.add_object(group);
    let mut bomb = saved(doc);
    // Under its real name it would not be saved. Escapes are looked through.
    let name = bomb.windows(8).position(|w| w == b"ObjGroup").unwrap();
    bomb[name..name + 8].copy_from_slice(b"ObjSt#6d");
    assert_eq!(read_now(Kind::Pdf, &bomb), Outcome::TooLarge);
    assert!(started.elapsed() < Duration::from_secs(60));
}

#[test]
fn a_form_that_draws_itself_ends() {
    let mut doc = pdf_document(&["/Loop Do BT /F1 12 Tf 72 700 Td (after) Tj ET"]);
    let form = doc.new_object_id();
    let looped = dictionary! { "XObject" => dictionary! { "Loop" => form } };
    doc.objects.insert(
        form,
        Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "Resources" => looped.clone() },
            b"/Loop Do /Loop Do /Loop Do".to_vec(),
        )
        .into(),
    );
    for object in doc.objects.values_mut() {
        if let Ok(resources) = object.as_dict_mut() {
            if let Ok(group) = resources.get_mut(b"XObject").and_then(Object::as_dict_mut) {
                group.set("Loop", form);
            }
        }
    }
    assert_eq!(text_of(Kind::Pdf, &saved(doc)), "after");
}

#[test]
fn deep_nesting_does_not_use_up_the_stack() {
    let deep = |n: usize| {
        format!(
            "%PDF-1.4\n1 0 obj\n<< /Type /Catalog /X {}{} >>\nendobj\ntrailer\n<< /Root 1 0 R >>\n",
            "[".repeat(n),
            "]".repeat(n)
        )
    };
    assert_ne!(
        read_now(Kind::Pdf, deep(100_000).as_bytes()),
        Outcome::Text(String::new())
    );
    let body = "<w:p>".repeat(200_000);
    let _ = read_now(Kind::Word, &docx(&body));
}

#[test]
fn a_reader_stops_at_its_limits() {
    let long = "word ".repeat(1_000);
    let Outcome::Text(text) = read_with(Kind::Plain, long.as_bytes(), 100, TIME_LIMIT) else {
        panic!("the start of a long file is kept");
    };
    assert_eq!(text.len(), 99, "without the last space");
    let file = docx("<w:p><w:r><w:t>slow</w:t></w:r></w:p>");
    assert_eq!(
        read_with(Kind::Word, &file, 100, Duration::ZERO),
        Outcome::Failed
    );
}

#[tokio::test]
async fn too_large_a_file_is_not_even_opened() {
    assert_eq!(
        read(Kind::Plain, vec![b'a'; MAX_INPUT + 1]).await,
        Outcome::TooLarge
    );
}

// ------------------------------------------------------------- stored and found

struct Mailbox {
    db: Db,
    account: String,
    _dir: tempfile::TempDir,
}

async fn mailbox() -> Mailbox {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let account = db.new_account("a@x.com", None, None).await.unwrap().id;
    Mailbox {
        db,
        account,
        _dir: dir,
    }
}

impl Mailbox {
    async fn message(&self, id: &str, thread: &str, subject: &str) {
        self.db
            .messages_upsert(MsgUpsert {
                id: id.into(),
                account_id: self.account.clone(),
                thread_id: thread.into(),
                subject: subject.into(),
                from_name: Some("Ana".into()),
                has_attachments: true,
                ..Default::default()
            })
            .await
            .unwrap();
    }

    async fn attach(&self, message: &str, name: &str, data: Option<&[u8]>) {
        self.db
            .attachments_put(AttPut {
                id: format!("{message}-{name}"),
                account_id: self.account.clone(),
                message_id: message.into(),
                gmail_att_id: None,
                part_id: name.into(),
                filename: Some(name.into()),
                mime: "application/octet-stream".into(),
                size: 10,
                content_id: None,
                is_inline: false,
                data: data.map(<[u8]>::to_vec),
            })
            .await
            .unwrap();
    }

    /// Conversations a search finds, with the file it was found in.
    async fn find(&self, q: &str) -> Vec<(String, Option<String>)> {
        let accounts = std::slice::from_ref(&self.account);
        let page = search_page(&self.db, accounts, &query::parse(q), None, "t", 50)
            .await
            .unwrap();
        page.rows
            .into_iter()
            .map(|r| (r.id, r.matched_file))
            .collect()
    }

    async fn rows(&self) -> (i64, i64) {
        self.db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT (SELECT count(*) FROM attachment_text), (SELECT count(*) FROM attachment_fts)",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?)
            })
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_search_finds_words_that_are_only_in_a_file() {
    let m = mailbox().await;
    m.message("m1", "t1", "The contract").await;
    let file = pdf(&["BT /F1 12 Tf (Notice period: 60 days, contract C-19) Tj ET"]);
    m.attach("m1", "terms.pdf", Some(&file)).await;
    m.attach("m1", "photo.jpg", Some(b"\xff\xd8 notice")).await;
    m.attach("m1", "later.pdf", None).await;
    m.message("m2", "t2", "Nothing here").await;
    assert!(m.find("notice").await.is_empty(), "not read yet");

    assert_eq!(read_new_files(&m.db).await.unwrap(), 1);
    assert_eq!(read_new_files(&m.db).await.unwrap(), 0, "only once");
    let in_file = vec![("t1".to_string(), Some("terms.pdf".to_string()))];
    let in_mail = vec![("t1".to_string(), None)];
    assert_eq!(m.find("notice").await, in_file);
    assert_eq!(m.find("noti").await, in_file, "while typing");
    assert_eq!(m.find("\"notice period\"").await, in_file);
    assert_eq!(m.find("from:ana days").await, in_file);
    // One word in the message, one in the file.
    assert_eq!(m.find("contract notice").await, in_file);
    assert_eq!(m.find("contract").await, in_mail, "the message says it too");
    assert_eq!(m.find("contract OR notice").await, in_mail);
    assert_eq!(m.find("from:bob notice").await, vec![]);
    assert_eq!(m.find("\"period notice\"").await, vec![]);
    assert_eq!(
        m.find("has:attachment -notice").await,
        vec![("t2".into(), None)]
    );
}

#[tokio::test]
async fn the_words_go_with_the_message_the_account_or_the_file() {
    let m = mailbox().await;
    for id in ["m1", "m2", "m3"] {
        m.message(id, id, id).await;
        m.attach(id, "a.txt", Some(format!("harbour {id}").as_bytes()))
            .await;
    }
    read_new_files(&m.db).await.unwrap();
    assert_eq!(m.rows().await, (3, 3));
    let first = MessageRef::new(&m.account, "m1");
    m.db.messages_delete(&first, "m1").await.unwrap();
    assert_eq!(m.rows().await, (2, 2));
    assert_eq!(m.find("harbour").await.len(), 2);

    // Read again, by a better reader: still one row.
    m.db.write(|c| Ok(c.execute("UPDATE attachment_text SET reader=0", [])?))
        .await
        .unwrap();
    assert_eq!(read_new_files(&m.db).await.unwrap(), 2);
    assert_eq!(m.rows().await, (2, 2));

    // “Clear downloaded attachments” clears what was in them, except for the
    // ones that are kept offline.
    m.db.attachment_pin(&m.account, "m2-a.txt", true)
        .await
        .unwrap();
    crate::commands::storage::clear_attachment_cache(&m.db, m._dir.path())
        .await
        .unwrap();
    assert_eq!(m.rows().await, (1, 1));
    m.db.accounts_remove(&m.account).await.unwrap();
    assert_eq!(m.rows().await, (0, 0));
}

#[tokio::test]
async fn a_file_that_ended_the_app_twice_is_not_tried_again() {
    let m = mailbox().await;
    m.message("m1", "t1", "x").await;
    m.attach("m1", "a.txt", Some(b"hello")).await;
    let key = AttachmentRefKey {
        account_id: m.account.clone(),
        attachment_id: "m1-a.txt".into(),
    };
    m.db.attachment_text_begin(&key).await.unwrap();
    let state = || async {
        let files = m.db.attached_files(&m.account, &["m1".into()]).await;
        files.unwrap().remove(0).outcome
    };
    assert_eq!(state().await, None, "being read right now");
    let restart = || {
        m.db.write(|c| Ok(c.execute("UPDATE attachment_text SET read_at=1", [])?))
    };
    restart().await.unwrap();
    // Closing Sift at that moment looks the same, so it gets one more try.
    assert_eq!(state().await, None);
    let again = m.db.attachment_texts_missing(0, 9).await.unwrap();
    assert_eq!(again.len(), 1);
    m.db.attachment_text_begin(&key).await.unwrap();
    restart().await.unwrap();
    assert_eq!(read_new_files(&m.db).await.unwrap(), 0);
    assert_eq!(state().await, Some(Outcome::Failed));
}

/// Shows what comes out of a file, for judging the readers by eye:
/// `SIFT_FILE=x.pdf cargo test --lib show_a_file -- --ignored --nocapture`
#[tokio::test]
#[ignore = "needs a file"]
async fn show_a_file() {
    let path = std::env::var("SIFT_FILE").unwrap();
    let kind = kind(Some(&path), "").unwrap();
    let started = std::time::Instant::now();
    let outcome = read(kind, std::fs::read(&path).unwrap()).await;
    if let Outcome::Text(text) = &outcome {
        println!("{text}\n--- {} characters", text.chars().count());
    } else {
        println!("{outcome:?}");
    }
    println!("--- {:?}", started.elapsed());
}
