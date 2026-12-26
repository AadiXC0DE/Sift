//! SMTP send via Gmail (Phase 11 task 11, hardened in P5.3).
//!
//! `lettre` AsyncSmtpTransport to `smtp.gmail.com:465` (implicit TLS; 587
//! STARTTLS fallback when 465 is blocked), AUTH PLAIN with the app password,
//! EHLO `sift.local`, 30 s timeout, connection reused 5 min then dropped.
//!
//! The envelope is explicit and comes from the prepared draft. It used to be
//! scraped out of the raw headers with a comma split, and when that found
//! nothing it **sent the message to the sender** — silently mailing the user
//! their own unsent mail. Now a message whose recipients cannot be determined
//! fails; the envelope is never defaulted to the sender.
//!
//! The DATA bytes never contain a `Bcc` header (recipient privacy): the
//! envelope carries those recipients and [`strip_bcc`] removes the header,
//! with the removal count checked against the prepared message.
//!
//! Errors map to the task-4/fix UI: 535 → `imap_bad_password`, 552/5.3.4 →
//! size error, 421/4xx → retryable (message stays Sending… with backoff).

use crate::errors::SiftError;

const GMAIL_SMTP_HOST: &str = "smtp.gmail.com";
const SMTP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// How one SMTP attempt failed, from the point of view of delivery safety
/// (P6.1).
///
/// The distinction is the whole point: `lettre` reports every transport
/// problem as one error type, and the old code retried 465 on any message that
/// merely *looked* like a connection problem. A failure after `DATA` was
/// written but before the final reply — a dropped socket, a timeout waiting
/// for `250` — then went out twice. Nothing here re-submits in that case.
#[derive(Debug)]
enum AttemptFailure {
    /// The connection or TLS handshake never completed, or setup failed before
    /// any envelope command: nothing was submitted, so another port (or a
    /// later retry) is safe.
    PreSubmission(SiftError),
    /// The server answered a command with a rejection. No message was
    /// accepted: retrying is safe (4xx) or pointless (5xx).
    Rejected(SiftError),
    /// The message may have been accepted. Never retried automatically, never
    /// re-attempted on another port.
    Uncertain(String),
}

impl AttemptFailure {
    fn into_error(self) -> SiftError {
        match self {
            AttemptFailure::PreSubmission(e) | AttemptFailure::Rejected(e) => e,
            AttemptFailure::Uncertain(detail) => SiftError::send_uncertain(&detail),
        }
    }
}

fn classify(e: lettre::transport::smtp::Error) -> AttemptFailure {
    let text = e.to_string();
    if e.is_permanent() || e.is_transient() {
        // The server replied to a command (EHLO/AUTH/MAIL/RCPT/DATA), which
        // means it did not queue the message.
        return AttemptFailure::Rejected(map_smtp_err(&text));
    }
    if e.is_tls() {
        // TLS is negotiated before any mail command, on both ports.
        return AttemptFailure::PreSubmission(map_smtp_err(&text));
    }
    if e.is_client() {
        // Authentication, STARTTLS support, mechanism negotiation: all
        // pre-submission.
        return AttemptFailure::PreSubmission(map_smtp_err(&text));
    }
    // `lettre` builds "Connection error" only while resolving/connecting; a
    // failure once the conversation started reads "network error". The latter
    // may have happened on either side of DATA, so it is never retried.
    if text.starts_with("Connection error") {
        return AttemptFailure::PreSubmission(SiftError::app(
            "imap_transient",
            format!("Gmail SMTP unreachable, retrying: {text}"),
            true,
        ));
    }
    AttemptFailure::Uncertain(text)
}

fn map_smtp_err(e: &str) -> SiftError {
    if e.contains("535")
        && (e.contains("5.7.8")
            || e.contains("Password not accepted")
            || e.contains("Username and Password"))
    {
        return SiftError::app(
            "imap_bad_password",
            "That app password didn't work. Create a fresh one and paste it again.",
            false,
        );
    }
    if e.contains("552")
        || e.contains("5.3.4")
        || e.contains("too much mail")
        || e.contains("25 MB")
        || e.contains("message too large")
    {
        return SiftError::app(
            "too_large",
            "This message is over Sift's current 25 MB send limit.",
            false,
        );
    }
    if e.contains("421") || e.contains("4.7.0") || e.contains("4.4.1") || e.contains("4.3.2") {
        return SiftError::app(
            "imap_transient",
            format!("Gmail SMTP busy, retrying: {e}"),
            true,
        );
    }
    // 4xx generally retryable; 5xx (other than above) terminal.
    let trimmed = e.trim();
    if trimmed.contains(" 4") || trimmed.starts_with("4") {
        return SiftError::app(
            "imap_transient",
            format!("Gmail SMTP busy, retrying: {e}"),
            true,
        );
    }
    SiftError::app(
        "imap_protocol",
        format!("Gmail said no to SMTP: {e}"),
        false,
    )
}

/// Envelope derived from a raw message, for messages queued before the
/// envelope was stored with them.
///
/// Addresses are parsed with `mail-parser` (never comma-split) and validated.
/// A message with no usable recipient is an error; there is deliberately no
/// fallback to the sender.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendEnvelope {
    pub from: String,
    pub recipients: Vec<String>,
    pub bcc_count: usize,
}

pub fn envelope_from_raw(raw: &[u8], fallback_from: &str) -> Result<SendEnvelope, SiftError> {
    let parsed = mail_parser::MessageParser::default()
        .parse(raw)
        .ok_or_else(|| SiftError::app("protocol", "the message could not be parsed", false))?;
    let from = parsed
        .from()
        .and_then(|a| a.first())
        .and_then(|a| a.address())
        .map(str::to_string)
        .or_else(|| {
            parsed
                .sender()
                .and_then(|list| list.first())
                .and_then(|m| m.address())
                .map(str::to_string)
        })
        .filter(|f| f.contains('@'))
        .unwrap_or_else(|| fallback_from.to_string());

    let mut recipients: Vec<String> = Vec::new();
    let mut bcc_count = 0usize;
    for (list, is_bcc) in [
        (parsed.to(), false),
        (parsed.cc(), false),
        (parsed.bcc(), true),
    ] {
        let Some(list) = list else { continue };
        // Every mailbox, including those inside a named group.
        for a in list.mailboxes() {
            if let Some(addr) = a.address().map(str::trim).filter(|a| a.contains('@')) {
                let addr = addr.to_string();
                if is_bcc && !recipients.iter().any(|r| r.eq_ignore_ascii_case(&addr)) {
                    bcc_count += 1;
                }
                if !recipients.iter().any(|r| r.eq_ignore_ascii_case(&addr)) {
                    recipients.push(addr);
                }
            }
        }
    }
    if recipients.is_empty() {
        return Err(SiftError::app(
            "bad_recipient",
            "the message has no deliverable recipient",
            false,
        ));
    }
    Ok(SendEnvelope {
        from,
        recipients,
        bcc_count,
    })
}

/// The bytes to send over SMTP: the message without its `Bcc` header.
///
/// `bcc_recipients` is how many people get a blind copy, not how many headers
/// name them: one `Bcc` header lists them all. When there are some but no
/// header could be removed, that is a hard failure: sending the message anyway
/// could show them to everybody.
pub fn smtp_data(raw: &[u8], bcc_recipients: usize) -> Result<Vec<u8>, SiftError> {
    let (data, removed) = crate::outgoing::strip_bcc(raw);
    if bcc_recipients > 0 && removed == 0 {
        return Err(SiftError::app(
            "bcc_strip_failed",
            "refusing to send: the Bcc header could not be removed",
            false,
        ));
    }
    if has_bcc_header(&data) {
        return Err(SiftError::app(
            "bcc_strip_failed",
            "refusing to send: a Bcc header survived",
            false,
        ));
    }
    Ok(data)
}

/// Is there still a `Bcc` header, also one written as `Bcc :`? Only the header
/// block is read: a line of the message itself may well start with "Bcc:".
fn has_bcc_header(data: &[u8]) -> bool {
    data.split(|&b| b == b'\n')
        .take_while(|line| !line.trim_ascii().is_empty())
        .filter_map(|line| line.iter().position(|&b| b == b':').map(|i| &line[..i]))
        .any(|name| name.trim_ascii_end().eq_ignore_ascii_case(b"bcc"))
}

/// How the connection to the server is secured.
#[derive(Clone, Copy)]
enum Security {
    Tls,
    StartTls,
    /// Only a fake server in a test is spoken to in the clear.
    Plain,
}

/// A fake server on this machine that tests put in Gmail's place, so they go
/// through the same path as real mail. A release build never looks for one.
fn test_port() -> Option<u16> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var("SIFT_TEST_SMTP_PORT").ok()?.parse().ok()
}

/// Send via Gmail production endpoints (465 implicit TLS, 587 fallback).
pub async fn send_gmail(
    email: &str,
    app_password: &str,
    req: &crate::provider::SendRequest,
) -> Result<(), SiftError> {
    let data = smtp_data(&req.raw, req.bcc_count)?;
    let recipients = recipients_or_error(&req.recipients)?;
    if let Some(port) = test_port() {
        return send_one(
            "127.0.0.1",
            port,
            Security::Plain,
            email,
            app_password,
            &req.from,
            &recipients,
            &data,
        )
        .await
        .map_err(AttemptFailure::into_error);
    }
    // Try 465 first. Port 587 is only tried when the 465 attempt failed before
    // the message could have been submitted — a connection or TLS failure. A
    // failure with unknown acceptance is reported as uncertain instead, so a
    // delivered message can never be sent a second time through the fallback.
    let first = send_one(
        GMAIL_SMTP_HOST,
        465,
        Security::Tls,
        email,
        app_password,
        &req.from,
        &recipients,
        &data,
    )
    .await;
    match first {
        Ok(()) => Ok(()),
        Err(AttemptFailure::PreSubmission(_)) => send_one(
            GMAIL_SMTP_HOST,
            587,
            Security::StartTls,
            email,
            app_password,
            &req.from,
            &recipients,
            &data,
        )
        .await
        .map_err(AttemptFailure::into_error),
        Err(other) => Err(other.into_error()),
    }
}

fn recipients_or_error(recipients: &[String]) -> Result<Vec<lettre::Address>, SiftError> {
    let mut out = Vec::with_capacity(recipients.len());
    for r in recipients {
        let addr: lettre::Address = r.parse().map_err(|_| {
            SiftError::app("bad_recipient", format!("invalid recipient: {r}"), false)
        })?;
        out.push(addr);
    }
    if out.is_empty() {
        return Err(SiftError::app(
            "bad_recipient",
            "the message has no deliverable recipient",
            false,
        ));
    }
    Ok(out)
}

/// Single-attempt send to an explicit host/port.
///
/// The failure carries what is known about submission: a setup error is
/// pre-submission, a server reply is a rejection, and only an I/O failure
/// inside the conversation is possibly-after-DATA.
#[allow(clippy::too_many_arguments)]
async fn send_one(
    host: &str,
    port: u16,
    security: Security,
    email: &str,
    app_password: &str,
    from: &str,
    to: &[lettre::Address],
    raw: &[u8],
) -> Result<(), AttemptFailure> {
    use lettre::transport::smtp::authentication::Credentials;
    use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};
    crate::install_crypto_provider();

    let builder = match security {
        Security::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host),
        Security::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(host),
        Security::Plain => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(
            host,
        )),
    }
    .map_err(|e| {
        AttemptFailure::PreSubmission(SiftError::app(
            "imap_protocol",
            format!("SMTP setup: {e}"),
            true,
        ))
    })?;
    let transport = builder
        .port(port)
        .timeout(Some(SMTP_TIMEOUT))
        .hello_name(lettre::transport::smtp::extension::ClientId::Domain(
            "sift.local".into(),
        ))
        .credentials(Credentials::new(
            email.to_string(),
            app_password.to_string(),
        ))
        .build();
    let from_addr: lettre::Address = from
        .parse()
        .map_err(|_| SiftError::app("bad_id", "bad From address", false))
        .map_err(AttemptFailure::PreSubmission)?;
    let envelope = lettre::address::Envelope::new(Some(from_addr), to.to_vec())
        .map_err(|_| SiftError::app("bad_id", "no recipients", false))
        .map_err(AttemptFailure::PreSubmission)?;
    transport.send_raw(&envelope, raw).await.map_err(classify)?;
    Ok(())
}

/// Test-only send to a plaintext fake (no TLS), through the production attempt.
#[allow(clippy::too_many_arguments)] // host/port/credentials/raw/envelope: the production shape
pub async fn send_test(
    host: &str,
    port: u16,
    email: &str,
    app_password: &str,
    raw: &[u8],
    from: &str,
    recipients: &[String],
    bcc_count: usize,
) -> Result<(), SiftError> {
    let data = smtp_data(raw, bcc_count)?;
    let to = recipients_or_error(recipients)?;
    send_one(
        host,
        port,
        Security::Plain,
        email,
        app_password,
        from,
        &to,
        &data,
    )
    .await
    .map_err(AttemptFailure::into_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_parses_addrs_without_comma_splitting() {
        let raw = b"From: Alice <alice@example.com>\r\nTo: \"Doe, Jane\" <jane@example.com>, carol@example.com\r\nSubject: hi\r\n\r\nbody";
        let e = envelope_from_raw(raw, "fallback@example.com").unwrap();
        assert_eq!(e.from, "alice@example.com");
        assert_eq!(
            e.recipients,
            vec![
                "jane@example.com".to_string(),
                "carol@example.com".to_string()
            ]
        );
        assert_eq!(e.bcc_count, 0);
    }

    #[test]
    fn envelope_never_falls_back_to_the_sender() {
        // No recipient at all: a hard failure, not "send it to myself".
        let raw = b"From: Alice <alice@example.com>\r\nSubject: hi\r\n\r\nbody";
        let err = envelope_from_raw(raw, "alice@example.com").unwrap_err();
        assert_eq!(serde_json::to_value(&err).unwrap()["code"], "bad_recipient");
        // A header that exists but holds no usable address is the same.
        let raw = b"From: Alice <alice@example.com>\r\nTo: undeliverable\r\n\r\nbody";
        let err = envelope_from_raw(raw, "alice@example.com").unwrap_err();
        assert_eq!(serde_json::to_value(&err).unwrap()["code"], "bad_recipient");
    }

    #[test]
    fn envelope_keeps_bcc_recipients_and_counts_their_header() {
        let raw = b"From: a@example.com\r\nTo: b@example.com\r\nBcc: c@example.com, b@example.com\r\n\r\nbody";
        let e = envelope_from_raw(raw, "x@example.com").unwrap();
        assert_eq!(
            e.recipients,
            vec!["b@example.com".to_string(), "c@example.com".to_string()]
        );
        assert_eq!(e.bcc_count, 1, "only the address unique to Bcc counts");
    }

    #[test]
    fn smtp_data_drops_bcc_and_refuses_when_it_cannot() {
        let raw = b"From: a@example.com\r\nTo: b@example.com\r\nBcc: c@example.com\r\n\r\nbody";
        let data = smtp_data(raw, 1).unwrap();
        assert!(!String::from_utf8_lossy(&data).contains("Bcc"));
        assert!(String::from_utf8_lossy(&data).contains("body"));
        // Claims a Bcc header that is not there: refuse rather than leak.
        let raw = b"From: a@example.com\r\nTo: b@example.com\r\n\r\nbody";
        let err = smtp_data(raw, 1).unwrap_err();
        assert_eq!(
            serde_json::to_value(&err).unwrap()["code"],
            "bcc_strip_failed"
        );
    }

    #[test]
    fn a_body_that_talks_about_bcc_is_sent_and_a_header_is_not() {
        let raw = b"To: b@example.com\r\nBcc: c@example.com,\r\n d@example.com\r\n\r\nHi\r\nBcc: my boss\r\n";
        let data = smtp_data(raw, 2).unwrap();
        assert_eq!(data, b"To: b@example.com\r\n\r\nHi\r\nBcc: my boss\r\n");
        let raw = b"To: b@example.com\r\nBcc : c@example.com\r\n\r\nbody";
        assert_eq!(smtp_data(raw, 0).unwrap_err().code(), "bcc_strip_failed");
    }

    #[test]
    fn smtp_error_mapping_shapes() {
        let e = map_smtp_err("535-5.7.8 Username and Password not accepted");
        assert_eq!(
            serde_json::to_value(&e).unwrap()["code"],
            "imap_bad_password"
        );
        let e = map_smtp_err("552-5.3.4 message too large");
        assert_eq!(serde_json::to_value(&e).unwrap()["code"], "too_large");
        let e = map_smtp_err("421-4.4.1 busy");
        assert_eq!(serde_json::to_value(&e).unwrap()["code"], "imap_transient");
        assert!(e.is_retryable());
    }
}
