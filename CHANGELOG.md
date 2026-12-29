# Changelog

## v2.5.0 (2026-12-29)

Sift has a new face. Your mail lies on the window as one clear sheet, there is something to see where there was nothing, and what you look for most is closer.

### New

- **Today.** While no message is open, Sift shows your day: what comes next in your calendar, who waits for you, and the parcels, trips and bills in your mail.
- **Files.** Every file anybody sent you, in one place and by month. Look for a name or a person, show only PDFs, pictures, documents or sheets, and look at a file without opening its message. `g f` takes you there.
- **A right-click menu** in the list, for one conversation or for all you chose.
- **A calendar worth opening.** A week on top shows which days hold something. Below it: what is on and how long it still takes, when you're free, and a button to join a call from ten minutes before it begins.
- **Search helps before you type.** Filters and your recent searches are there at once, and while you type, people, labels and files that match. Found words are marked, results are counted, and a filter goes away with a click.
- **Mute a conversation.** It leaves the inbox, and what others still write there doesn't come back or announce itself. Nothing is lost, and you can unmute it at any time.
- **Write and read at once.** Minimize the message you're writing to a small bar, look something up in your mail, and go on. Or make it large when there is much to say.
- **Quiet for a while.** Pause notifications for an hour, until the evening or until tomorrow, in Settings or with `⌘K`.
- **The list is grouped by day.** You can turn it off in Settings, Appearance.
- **Labels have colors**, the same in the sidebar, in the list and in a message. Change one in the label's menu.
- **Shortcuts from Outlook**, next to those from Gmail and Superhuman. Sift shows what will change before you switch.
- **Find a setting** by typing its name.

### Nicer

- Drafts, Send later, Reminders, Clean up and Catch up look like the list, with days and pictures.
- Recipients have pictures, attached files have tiles, and holding a file over a message shows where to drop it.
- Snippets show how they will look, with names filled in and gaps marked.
- Invitations show their day like a leaf of a calendar, with Yes, Maybe and No.
- A friendlier first start.
- Cooler, cleaner colors in light and dark, softer edges, and a sidebar that is easier to read.
- Choose several conversations, and you see which ones, with everything you can do with them.
- `⌘K` shows an icon for each command and begins with those you used last.
- Snoozed mail says when it comes back, the soonest first.
- Settings are in three groups, and there is more room for them.
- An empty inbox looks like something you did well.
- Underline and strikethrough while you write.

### Fixed

- **Text that could hardly be read.** Some mail showed white or light grey words on a white page and looked right in Gmail. There were several causes: a web font could swallow the color rule after it, dark backgrounds got lost, and with Sift in dark mode half-finished dark colors of a newsletter came through. All of them are fixed. Mail you already have is put right when you open it.
- A file can no longer hide what it is: a program named to look like a PDF is shown as what it is.
- A scheduled message that you edit and put aside keeps its time.
- Sift asks before a snippet leaves with a gap in its subject or text.
- The numbers in the sidebar follow your mail and your drafts at once.
- Sift no longer offers replies to a message that only brings a sign-in code.

## v2.4.0 (2026-12-29)

Your mail knows a lot about your life: codes, parcels, trips, bills, what was agreed. Now Sift knows it too, shows it where you need it, and uses it when it writes.

### New: at hand

- **Sign-in codes** stand in the list, ready to copy with one click or `⇧C`, and lead their notification.
- **Parcels, flights, trains, hotels, tables and bills** show what you need above the message: the day, the seat, the amount. Boarding passes and tickets can be shown large. All of it is read on your computer, without AI.
- **The calendar shows what your mail says is coming**, also if you never connected a calendar.
- **Logos.** Companies show their own logo, so you see at a glance who wrote. Each comes from the company's own website, never from an avatar service, and only when Gmail confirmed the sender and you've had mail from them before.

### New: your AI

- **Texts look things up.** When a reply needs a fact that isn't in the conversation, Sift finds it in your other mail or its files. What it took from there is underlined, and one click shows the sentence it is from. A number that isn't there says “Check this”.
- **It knows when you're taken.** If somebody proposes a time and you added your calendar, the reply takes it into account.
- **Big questions.** “How much did we pay Print Works this year?” becomes a list with a line for each payment. An invoice and its receipt count once, and Sift adds up, not the AI. Leave a line out, and the sum follows. Copy it into a spreadsheet.
- **What you said you would do.** “I'll send you the list by Friday” waits in “For you” until you did.
- **It learns from what you change**, and keeps a short list of it that you can read, change and add to.
- **Follow-ups wait for the right day** when somebody said they're away until then.
- **Rules in your own words.** “When a client asks for an invoice, label it and have a reply ready.” Try it on recent mail before you turn it on: Sift shows what it fits, what it just missed, and why. Every rule lists what it did, with one click to take it back. Rules never send or delete.
- **Sign-in codes are kept from your AI.** Sift takes them out of whatever it sends.

### New: writing

- **Every address you own.** Add your other addresses to an account, each with a name and a signature, and choose one in From. Replies go out from the address that was written to. If Gmail doesn't know an address and changes it, Sift tells you what to do and sends nothing more from it until it is right.
- **A signature editor**, in Settings, Accounts.
- **Drafts with files from your phone** appear in Sift, with their files.

### Faster

- **Fast with a very large mailbox.** With 100,000 messages, lists, tabs, searches and archiving answer many times faster than before, most of them within a few thousandths of a second. [How it was measured](docs/perf.md).
- New mail is stored much faster, so the first download of a large mailbox takes far less time.
- When Sift has nothing to do, it does even less.
- The first start after this update can take a few seconds longer.

### Fixed

- If you pressed Send while a version of the same draft from your phone was still arriving, that version could be lost, or the message sent twice. The one you sent goes out once, and the other stays in Gmail.
- Moving a draft to another account left its copy in the first one.
- After emptying the trash, a conversation could stand in the wrong tab.

### Changed

- A search for one or two letters finds words that begin with them, not every word that contains them.
- Choose for each inbox tab whether it announces new mail.
- Use any font that is installed on your computer.
- Rules read as a sentence, can snooze, remind you and tell you, and come along when you export your setup.
- “For you” clears away old codes.
- Reply all never includes your own other addresses, and invitations are answered as the address that was invited.
- When another app moved a conversation before Sift could, Sift says so.
- After this update Sift asks once what your AI may do by itself: remember what you promised, learn from what you change, and use other mail and your free hours for the replies it prepares. Until you say yes, none of that happens.

## v2.3.0 (2026-12-28)

Connect the AI you already have, and it gets to work. And the mail itself: what you send is there at once, and what you get looks the way it was made.

### New

- **For you.** One place for everything that waits for a word from you: replies that are ready, things to do, people who haven't answered, and mail you never open. You read what it would send and to whom, and say yes, change it, or say it isn't needed. Ctrl+Enter sends, `j` and `k` move, `d` is done. It takes the place of “Waiting for you”.
- **Asked once.** Right after you connect an AI, Sift asks what it may do: read new mail and have replies ready, finish your sentences, follow up, learn how you write, and tell you in the morning what needs you. Until you say yes, nothing of that happens. If you connected one before, you're asked after this update.
- **The next words while you write.** When you stop in the middle of a sentence, Sift offers the rest of it in grey. Tab takes it, Ctrl+→ takes one word, and going on writing passes it over. Never for something only you can know.
- **Follow-ups.** When somebody hasn't answered for three days and you're still waiting for something, a short nudge is ready to send.
- **You never open these.** Senders whose mail you never read, archived with one click.

### Changed

- **Images load** unless you switch them off in Settings, Privacy. New installations used to ask for every message, and mail looked broken. If yours was set to “Ask”, it now loads them too; “Never load” stays as it is. Tracking pixels are still removed.

### Fixed: sending

- A message you sent is in Sent and in its conversation at once, with Undo while there is time. It used to appear only after Gmail had filed its copy.
- The draft of a sent message stayed in Gmail for some seconds, and for good when the connection failed just then. It now goes as soon as the message is handed over, and is removed later if that isn't possible.
- Opening Reply and closing it again left an empty draft, here and in Gmail.
- A draft in a conversation looked like a message that had been sent. It now says that it is a draft, and can be continued or discarded there. It no longer counts as a message either.
- “Undo” opens the message again instead of only keeping it in Drafts.
- Sent mail is listed by who it went to, not by your own name.

### Fixed: reading

- Mail that was made for a wider window fits, instead of being cut off or squeezed.
- Pictures in a narrow window keep their shape.
- Pictures that were cut into pieces no longer have white lines between them.
- A forwarded message was folded away as if it were a quote. Quotes from Outlook on the web now fold completely.
- Very long messages were cut off at the end.
- New mail that arrived while you were at the top of a list was placed above the edge, out of sight.

### Security

- On Linux, another program on the same computer could cut Sift off from the desktop, so that notifications and opening links stopped working ([RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724), in a library). Mail was not at risk.

## v2.2.1 (2026-12-26)

- **A new mark**: a disc cut in half, with the halves moved apart. Sorted, and an S. It is the same everywhere now, from the taskbar to the browser tab.
- The [website](https://usesift.xyz) is new. You can throw its mail around, press its keys and try on its themes.

## v2.2.0 (2026-12-26)

Sift becomes yours: your own tabs, actions, themes and keys. And mail you can rely on: a review of everything between Sift and Gmail found faults that tests with made-up mail had hidden.

### New

- **Your own inbox tabs.** A tab is a search with a name, such as Clients or Bills. Every conversation is in exactly one, and what fits none stays where it was. `{` and `}` go from tab to tab.
- **Tabs in your own words.** Describe a tab, such as “Anybody who wants to invest in us”, and the AI you connected sorts new mail into it. Try it on recent mail first and correct it. Every conversation says why it is there, and one click takes it out. Off until you make such a tab.
- **Your own actions.** One key for several steps, such as label, mark as read and archive, with one undo. Also in the command palette and in the menu of a conversation.
- **Themes.** Ten to choose from, or make your own from four colors and send it to a friend as one line of text. Sift works out the other shades and keeps all text readable. Messages follow the theme.
- **Works while the window is closed.** Scheduled mail leaves, reminders come and new mail is announced. Sift can start with the computer. You can turn both off in Settings.
- **A daily brief.** At a time you choose, one notification says what waits for you, who wrote and what your first meeting is.
- **OpenCode.** Use whatever AI you connected to OpenCode. Your plugins and MCP servers stay out of it.
- **Sizes.** Make everything larger or smaller with Ctrl+= and Ctrl+-, choose the size of message text, and give the preview in the list a line of its own.
- **Snippets with a subject and gaps.** Write `[date]` in a snippet and Sift selects it for you, and asks before a message with an open gap leaves.
- **Take your setup along.** Settings, themes, tabs, actions, shortcuts and snippets are one file. It holds no mail, accounts or passwords.
- A click on a notification opens the conversation it is about. Switching back to Sift no longer jumps to one.

### Fixed: sending

- A message that may not have been sent could be shown as sent, and its draft was then deleted. Now only a copy in Sent counts as proof.
- Mail with two or more Bcc recipients could not be sent with an app password.
- Mail could be sent twice when the connection broke right after sending, over both ways of signing in.
- The five second undo gave no time to undo.
- Scheduled mail carried the date it was scheduled, not the date it left, and could lose its file when it was scheduled again.
- Editing a scheduled message cancelled it without a word. It now stays scheduled with your changes, or tells you why it can't.
- Sending a message again after a failure did nothing and said “Sent”.
- A click below your text now puts the cursor above the signature.
- “Send later” no longer lists mail that is only waiting for its undo.

### Fixed: your mailbox

- Mail that arrived while Sift was syncing could be missed for good. Mail that was missed before comes back.
- Your Gmail labels work with an app password: their lists, counts and search, and making, renaming and deleting them, with any characters in the name. Labels made or deleted in Gmail show up.
- After a short loss of connection or sleep, Sift goes on by itself. Before, it waited until you came back to the window.
- Undoing “move to Trash” could leave your own replies in Gmail's Trash.
- “Move to label” could archive conversations without the label.
- Some mail that isn't in English could not be opened and stopped older mail from loading.
- One message that can't be downloaded no longer blocks the older ones, and large messages arrive on slow connections.
- “Search Gmail” shows the newest results first and finds words with accents.
- Drafts you write on your phone or on the web appear in Sift, except those with attached files.
- New mail with attachments shows the paperclip right away.
- Mail deleted for good elsewhere disappears from Sift too.

### Fixed: the rest

- The window couldn't be closed while a message was open.
- Undoing a snooze left its label.
- On Linux, a local model works without a keyring.
- Enter presses the button you went to with Tab, instead of opening a conversation.
- Switching accounts could leave a label of the other account on screen.
- Words that are part of a command's name find that command in Ctrl+K instead of going to the AI.

## v2.1.0 (2026-12-26)

The AI you connect is now part of the mail app instead of a page beside it, and Sift knows your calendar.

### New

- **A reply is waiting.** In an empty reply, Tab suggests one in grey, in your style, and Tab again takes it. Ctrl+→ goes on from what you've written, or takes one word.
- **An inbox that says what it wants.** Turn on “Prepare new mail” and each message from a person has one line in the list that says what it brings or needs, with replies ready when you open it. “Waiting for you” shows only what needs you. Off until you turn it on, with a daily limit.
- **Say what to do.** Press Ctrl+K and type “archive newsletters older than two weeks” or “tell Priya the budget is fine”. You see which mail will change before it does, and one undo takes it all back.
- **Ask in the search field.** The answer appears above the mail it came from.
- **Change text in place.** Select words, press Ctrl+J, and the prompt opens right there.
- **Codex.** Use your ChatGPT plan through the Codex already on your computer, without another sign-in.
- **Calendar.** Answer invitations where you read them, see your week from any calendar's private address, offer free times in a message, and get ready for a meeting from your recent mail.
- **Attachments are searchable.** Words inside PDF, Word, Excel and text files are found, and summaries and answers can use them.
- **People.** Press `i` on a message to see where you stand with somebody, and keep a note that drafts can follow.
- **Clean up.** One list of everybody who sends you bulk mail: unsubscribe and archive in one go. Banks, receipts and codes are kept apart.
- **Sift for other AI apps.** Let Claude Code or Codex search your mail and save drafts. They can't send or change anything. Off until you turn it on.

### Fixed

- **Reply all reached only the sender.** Sift didn't keep who else a message from your mailbox was addressed to. Now it does, and it repairs the mail you already have in the background after updating.
- Names and subjects that weren't written in UTF-8, or were very long, came out garbled.
- Addresses are suggested as you type them. The address book was never filled, so there was nothing to suggest.
- Notifications name the sender instead of showing the raw address line.
- What you typed right after opening the command palette or a message could be lost.
- A new message starts at “To”. Before, an address typed quickly could end up in the text.
- Escape inside a small popup could close the whole message.
- Undoing a finished “move to Trash” could put mail that was archived into the inbox.
- A search started from the command palette left the search field empty.
- Unsubscribe emails were written from the wrong account when you had several.

## v2.0.0 (2026-12-25)

Sift now runs on Windows and Linux as well as macOS, and every switch in Settings does what it says.

### New

- Windows 10 and 11, and Linux (AppImage, deb, rpm). Shortcuts, wording, credentials, the unread badge and saved files follow each system.
- AI, if you want it: summarize a conversation, draft and rewrite in your own style, ask questions about your mail, catch up on what's unread or never answered, translate a message, and describe a rule in a sentence. It uses the ChatGPT or Claude plan, API key or local model you already have. Nothing is sent until you ask, and the model can't send or change mail.
- Split inbox: People, Notifications and Newsletters, each with its own unread count.
- Snippets: save text you use often and insert it with `;`.
- Reminders can end by themselves when somebody replies.
- Snooze to any time, typed the way you'd say it: “fri 3pm”, “2 days”, “jan 5”.
- Change any keyboard shortcut, or start from Gmail's or Superhuman's.
- The command palette reaches every account, label and settings page.
- Tracking pixels are found and removed, and each message says how many there were.
- A calmer look: one mark per message instead of three, labels in line with the mailboxes, and a Settings window that keeps its size.
- `mailto:` links open a new message.
- Interface fonts Inter and Geist, and a dark mode for designed emails.

### Fixed

- `[` and `]` archived the conversation after the one you were reading.
- `#` and `!` did nothing on keyboards that need Shift to type them.
- With the reading pane off, archive, star and snooze keys did nothing while reading.
- Mail with no plain-text version could not be found by what it says. Sift indexes the mail you already have once, after updating.
- The plain-text version of mail you send kept no line breaks.
- Downloaded attachments could not be previewed without a connection and a working sign-in.
- App shortcuts such as Ctrl+K did nothing while a field was active.
- Remote images were blocked with no way to load them.
- The label menu could add a label but never remove one.
- Unsubscribe gave no sign when a list needed a web page or an email instead.
- A first sync got slower the more mail you had, and wrote about ten times more to disk than it needed to.
- These settings had no effect: after archive, dark mode for emails, interface font, split inbox, strip trackers, remote images. The reading pane went back to the right on every launch.
- Removing an account happened without asking.

### Under the hood

- Every database write is now a single transaction.
- All packages updated, including Tiptap 3, Base UI 1, Vite 8 and mail-parser 1.
- White text on the orange, green, teal and rose accents now meets WCAG AA.

## v1.1.1 (2026-09-14)

- Fix packaged email frames staying at 160px because the app CSP blocked their sizing script.
- Preserve authored email styles under the release CSP, including Tauri’s style nonce injection.
- Add WebKit and Chromium release-policy regression coverage for sizing, styles and quote collapse.
- Explain first launch before downloading, including the missing “Open Anyway” fallback.
- This beta remains unnotarized; updater signatures remain enforced.

## v1.1.0 (2026-09-14)

- Sync recipientless drafts without treating them as failed sends or connection failures.
- Avoid startup IMAP lock inversion and drain queued changes before refreshing the mailbox.
- Align composer buttons, keep connection warnings readable and remove the title-bar inset in full screen.
- Preserve authored email body styles and size the reader when quoted content collapses.
- Quieter account markers and aligned unread indicators without an extra blue focus stripe.
- Settings → Updates: check, download, verify, install and restart with explicit controls.
- This release is not Apple Developer ID signed or notarized. Updater signatures remain enforced.

### Reliability hardening

### What changed

- **IMAP attachment transport.** The section FETCH is emitted as
  `(UID BODY.PEEK[<section>])`, dotted sections are used for nested parts and
  root section `1` for single-part messages, and the strict fake Gmail server
  rejects the previously malformed form. Downloads resolve the message's real
  identity (Gmail message id plus UIDVALIDITY epoch) instead of trusting a stale
  cached UID, and a disconnect after `SELECT` reselects the mailbox before the
  next command.
- **Attachment lifecycle.** Attachments carry an account-qualified identity, a
  cache state machine with metadata-then-body enrichment, collision-safe
  filenames, atomic streaming writes that never leave a half file or a false
  `ready` state, repair of a deleted cache file, corrupt-payload refetch, disk
  full and read-only destination handling, Save All, and a confirmation step
  before handing a downloaded executable to the system opener.
- **Account-scoped storage and IPC (migration 0008).** Messages, labels, bodies
  and attachments are keyed by account with real foreign keys; orphaned rows go
  into a recovery report rather than being discarded; FTS is rebuilt afterwards;
  inline images resolve through `sift-att://<account>/<message>/<key>` with an
  ownership check; removing an account cleans every scoped table.
- **Connection and migration integrity.** PRAGMAs, including `foreign_keys`, are
  applied by the SQLite pool's per-connection setup hook so every pooled
  connection behaves the same; migrations run on a dedicated bootstrap
  connection, each inside `BEGIN IMMEDIATE` with the version update in the same
  transaction, preceded by a `VACUUM INTO` snapshot under `backups/`; and
  `write_tx` exists for genuinely atomic multi-statement work.
- **Cancellable account work.** Each account's loops are owned by a generation
  with a cancellation token, so removal stops them and awaits them within a
  bound before secrets and rows are deleted, late network results are dropped,
  and re-authentication keeps the mailbox and drafts.
- **Thread list, reader and navigation.** Account-qualified reading and actions,
  a 1000-row window with page eviction, density-aware row heights, and a row
  marker that does not form a multi-row stripe between adjacent rows.
- **Composer.** Attachment staging reports per-file success and failure instead
  of swallowing errors, the native drag/drop listener registers only while the
  composer is mounted and only accepts drops inside it, the fake `attachHelper`
  module is gone, a queued autosave is flushed when the sheet unmounts, and
  recipient chips, Cc/Bcc-only sends, formatting and signature handling are
  complete.
- **Size and release gates.** `ComposerSheet`, `SettingsDialog`, the palette and
  shortcut help are lazy chunks behind an enforced eager-JS ceiling
  (`scripts/eager-js.mjs`, 250 KiB gzip; this branch measures 187.7 KiB), the
  release workflow generates `latest.json` and `SHA256SUMS` from the exact
  staged bytes, verifies the uploaded bytes while the release is still a draft,
  refuses a placeholder updater key, and re-runs the 13-scenario updater failure
  matrix plus artifact integrity and universality checks before publishing.
- **Settings → Storage.** `storage_usage` and `storage_clear_attachment_cache`
  are registered Rust commands; the cache cap defaults to 512 MiB.
- **Browser test suite.** The Playwright suite drives the real frontend against a
  deterministic fixture backend on chromium and webkit, and fails on unexpected
  console errors, unhandled rejections or commands the fixture does not
  implement, instead of asserting that `#root` exists.
- **Documentation.** README and `docs/architecture.md` no longer quote unmeasured
  performance or size figures, `docs/release.md` describes the current schema
  version and the upgrade path that actually exists, and the new
  `docs/acceptance-dossier.md` records what is proven, what is pending and what
  is not measured.

### Validation scope

Automated coverage includes account scoping, attachment transport, draft persistence,
undo and uncertain sends, search, privacy controls, and Chromium/WebKit rendering.
Native checks use a real Gmail mailbox. This does not certify every sender's HTML
or every live send scenario; no outgoing test email was sent during this review.
Apple Developer ID signing and notarization remain deferred for this release.
Measured performance and remaining measurement limits are recorded in `docs/perf.md`.

## v1.0.0 (2026-09-04)

- Initial release: multi-account Gmail, unified inbox, sync, reading, actions + undo, compose + drafts, search, palette, personalization, updater.
