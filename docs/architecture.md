# Architecture

A short orientation for anyone working on the code. The UI never blocks on the
network; everything the user sees is read from a local database.

## Layout

- `src-tauri/` — Rust core: sync engines, MIME parsing, HTML sanitizing, search
  indexing, the outbox, and the OS integrations.
- `src/` — React 19 frontend, drawn by the system web view: WKWebView on macOS,
  WebView2 on Windows and WebKitGTK on Linux.
- `sift-site/` — the public site (`usesift.xyz`), built with Astro.

## Core ideas

- **Local-first reads.** Every mailbox is mirrored into SQLite (WAL, FTS5). List
  queries, search, and thread opens read from disk; the network is only touched
  by background sync, so an interaction never waits on a socket.
- **Optimistic writes.** An action mutates SQLite immediately, enqueues an
  outbox op, and reconciles with the server later. Undo cancels queued ops and
  inverts the ones already applied; it is an inversion of the queued change, not
  a restore of a recorded previous state, so a permanent delete is not undoable.
- **One write lane.** Every SQLite write goes through `Db::write`, which holds the
  write lock and runs the closure in one transaction, so it lands completely or
  not at all. `Db::write_manual` is for the few callers that manage their own.
  Reads use a four-connection pool. Search rows are found through `fts_rows`,
  because an FTS5 table can only be looked up by rowid.
- **No list reads the mailbox.** What a list, a number or a search needs is kept
  by triggers, so it can't differ from the mail (`0035_quick_lists_and_searches`):
  `thread_labels` has the conversations of each label in list order,
  `label_counts` how many there are, and `names_fts` every three letters of names,
  addresses and subjects. SQLite gets fixed statistics from the same migration.
  Without any it takes all indexes to be equally good; with ones it gathers itself
  its plans would differ from one computer to the next. `CROSS JOIN` in a query
  means: in this order.
- **Two ways through a search** (`search/local.rs`). The indexes say which
  messages have the words. When they are few, each is looked at. When they are
  many, Sift reads back from the newest message until the page is full.
  `search/found.rs` keeps these lists in memory until an index changes, for the
  next page, the next tab and the numbers on the tabs.
- **Small IPC payloads.** List rows are paged at 100 and never include bodies.
  Attachment bytes move over account-qualified
  `sift-att://<account>/<message>/<key>` URLs rather than JSON, and inline
  images referenced by a message are embedded as `data:` URIs inside the
  sandboxed frame's document.
- **Faithful mail rendering.** HTML is sanitized once at ingest, then rendered in
  a sandboxed iframe with the sender's CSS, tables, and layout preserved. Remote
  images wait for the user's choice. Each read applies the current policy to the
  stored body and removes tracking pixels, so changing a setting needs no re-render.
- **Mail in its own colors.** Many newsletters carry a second, half-finished set of
  colors for dark mode, which Gmail ignores. `thread-view/mailColors.ts` answers
  every `prefers-color-scheme` in a message with “light”, whatever the app looks
  like. The class and id of the message's `<body>` are kept by `render/sanitize.rs`
  and put on the frame's own page, because styles may be about them.

## Transports

Gmail is reached two ways:

- **IMAP/SMTP with an app password** (the default for public builds). No Google
  Cloud project or OAuth verification is needed.
- **Gmail REST API over OAuth** (optional, for builds that ship a client id).

Both are wired into production paths and write the same local rows, so the rest
of the app does not care which one is in use. An IMAP account holds at most
three connections: the sync worker, the IDLE slot, and one bounded foreground
lease that user-initiated fetches borrow and release after a short idle period.
See [`oauth.md`](oauth.md) if you want to enable the Google sign-in button.

## Drafts from elsewhere

A draft somebody began on a phone or on the web is listed with its text and the
names of its files. `outgoing/files.rs` brings the files when it is opened, and at
the latest before Sift writes to it: saving a draft puts a new message in place of
the old one, so a file that is missing would be gone. When one can't be brought,
the save waits and the draft in Gmail stays as it is.

## Calendar

`src-tauri/src/calendar/` reads calendars and never writes to one: an app password
gives access to mail only. An invitation in a message becomes a card, and its
answer is an iTIP reply (RFC 5546, RFC 6047) sent through the outbox like any
other message. A calendar is added by its private address, which is a password in
all but name: it is kept in the keychain, used only over https, and cut out of the
copy in the database and of every error. Repeating events are worked out in wall
clock time (`recur.rs`) and turned into moments by `zone.rs`.

## Logos

`src-tauri/src/faces/` finds the logo of an organization that writes to the user
on that organization's own site: `apple-touch-icon`, then the other icons its
front page names, then the usual two files. No avatar service is asked, because
it would learn who writes to whom. One minute after the start, two sites at a
time, each once and again after 30 days, and only while remote images load.

- **Whose.** `domain.rs` cuts an address down to its organization. The rules for
  endings such as `co.uk` are a short list there, not the public suffix list.
  Providers of private mail and shared senders never have a logo. Only the
  organization's name is asked for, never a subdomain, which could be made up for
  one person.
- **When.** `trust.rs` reads the topmost `Authentication-Results`, which Gmail
  writes above everything the sender sent. A row or message says `face` only when
  that confirms the domain and the organization itself speaks. The site is asked
  once there are two such messages and a day between the first and now.
- **What.** `picture.rs` decodes PNG and ICO in Rust and draws them again into 96
  pixels: transparent margins are cut, marks come out equally heavy, cut-off
  corners are filled. `Look` says which plate goes behind it. SVG is not read,
  so neither are BIMI records, which only hold SVG.
- **Look-alikes.** Of two organizations with the same picture, the one that has
  written for longer keeps it.

All logos go to the interface in one answer at the start, so a list has them in
its first paint; new ones come with `faces:changed`.

## At hand

`src-tauri/src/at_hand/` finds what somebody opens a mail for: a sign-in code, a parcel, a trip, a booking, a bill. It works on this computer, without AI, and sends nothing. The only extra downloads are from the user's own Gmail: a message that seems to bring a code is fetched before its notification, and up to five older ones at a time are read again when their markup or pass isn't here.

- **What is read.** First the schema.org markup a sender put into the HTML (`markup.rs`, `schema.rs`), before cleaning removes it. Then attached passes (`pass.rs`). Then the text, by rules for codes, carriers' numbers with a check digit, and bills. The markup is kept beside the facts, so that better rules can read it again: raise `VERSION`.
- **Wrong is worse than nothing.** Two different codes are none, a day that could be two days is none, and a time that contradicts the text is left out. `corpus/` holds mails with and without a fact in twelve languages. Add one for every mistake; `cargo test --lib at_hand::tests::the_corpus -- --nocapture` prints precision and recall.
- **When.** With the body, on the way every transport stores it (`provider::store_parsed`). Mail of the last 120 days that is here already is read once, slowly. Spam, Trash and the user's own mail say nothing.
- **Times** are kept on the clock of their place, with the moment where the zone is known. A card shows the clock of the place, and the calendar the reader's.
- **One thing, one card.** Mail about the same number or reference is merged, the newest first (`merged`).

## Files

`src-tauri/src/files/` lists every attachment, newest first, for `src/features/files/`. What counts as a file is decided there and nowhere else: small pictures in the text of a message, tiny ones that are attached, invitations and signatures of signed mail are left out, and so are drafts, Trash and Spam. It walks an index of the messages with attachments and stops when a page is full, so nothing is sorted or counted. The next page starts after the last file rather than at a number, so mail that arrives meanwhile moves nothing.

## The day

`src/features/today/` is what the reading pane shows while nothing is open. It has no data of its own: events come from the calendar, who waits from “For you”, and parcels, trips and bills from “At hand”. An event that the calendar and a message both have is shown once.

## Addresses

`src-tauri/src/addresses/` holds the addresses an account writes from, each with
a name and a signature. The main one stays in `accounts`. An address without a
name or a signature uses those of the main one.

- **Who is “me”.** The view `own_addresses` has every address of every account,
  and `src/features/addresses/senders.ts` knows them in the interface. Code that
  asks whether something is from or to the user asks one of the two, never
  `accounts.email`.
- **Where they come from.** With “Sign in with Google” from Gmail's own list,
  which `gmail.modify` can read. With an app password nobody says, so the user
  adds them, and Sift suggests those that mail was sent from in the last year.
- **Answers.** `reply.rs` takes the first own address in To and Cc, then one in
  `Delivered-To`, `X-Original-To`, `X-Forwarded-To` or `X-Forwarded-For`, which
  are stored with new mail, and else the address for new mail. The composer, “For
  you” and the MCP server all ask it. Only the user changes it afterwards.
- **What Gmail does with it.** Its SMTP server takes a message from an address it
  doesn't know and puts the main one in its place. `sent.rs` compares the copy in
  Sent, by Message-ID. When they differ, the user hears it once, and nothing more
  leaves from that address until they choose “Try again”.
- **Taken out.** A draft keeps the address and its text and isn't sent until
  another one is chosen. A scheduled message leaves from the address it was shown
  with; the question before removing says so.

## What the user makes themselves

All of it is data that Sift checks, never code.

- **Inbox tabs** (`tabs.rs`, `src/features/tabs/`). A tab is a search with a name. `tabs::condition` turns the list of tabs into a condition on a row of `threads`: in this one and in none before it. The built-in parts of the split inbox ask for “in none of them”. So a conversation is in exactly one tab, and lists and counts stay one query each.
  Each can be quiet: `notify/arrived.rs` asks which tab new mail is in before it shows a banner. A tab in words gets its mail when the AI has answered, so a message that may still land in a quiet one waits for that, two minutes at most. Codes are always shown.
- **Actions** (`src/features/own-actions/`, `src/features/actions/steps.ts`). Steps run as one gesture with one undo, the same way a sentence in the command palette does. The list of steps is closed: nothing in it sends, deletes for good or opens anything. An action or a step that Sift doesn't know is left out when the settings are read.
- **Rules** (`rules.rs`, `rules/`, `src/features/rules/`). When mail arrives, then label, star, archive and so on. New mail is noted in `rule_queue` in the transaction that stores it, and looked at a moment later. What a rule does is one entry in the outbox under an undo group of its own, so its log can take it back the way a gesture is undone. A condition in words is one more condition, decided by the user's AI: see [AI in Sift](ai.md).
- **Themes** (`src/features/themes/`). Four colors. `tokens()` works out the others in OKLab and moves each until it has enough contrast on every surface it is used on. Colors are parsed, so nothing somebody pasted reaches a stylesheet. Message frames can't see the app's variables and get theirs from `MailFrame`.
- **The setup as a file** (`portable.rs`). Everything above with settings, shortcuts and snippets, and the addresses with their signatures, which wait for their account when it isn’t connected yet. What belongs to a computer stays behind. A file is checked completely before the first change.

## When another app was first

`outbox/moved.rs` remembers for a while what Sift asked of the server. When the
next sync shows a conversation somewhere else than Sift put it, another app
decided, and what it did stays. The user is told once, because the list now looks
different from what they did. A rule that comes too late says nothing.

## Muted, and quiet

Gmail's own mute can't be set over IMAP, so `mute.rs` has one for both transports. Muting archives the conversation and notes it in `mutes`. A message that comes to it later loses the inbox in the transaction that stores it, so it is never shown there or announced, and the server hears of it through the outbox. That happens once for each message: one that the user moves back stays. The note has the id of its gesture, so one undo takes back both halves.

A pause of notifications is a time in the settings. `notify::paused` is the one question about it. Mail that came meanwhile isn't announced afterwards; the daily brief still comes when it isn't too late for it.

## A message set aside

Minimized, the composer is the same component in another shape (`composeSmall` in `uiStore.ts`). It stays mounted, so nothing is saved, closed or loaded again. As a bar it is no longer a surface that holds the keyboard, and leaves every key but `⌘⇧M` to the mail.

## Without the window

`background.rs`: closing the window hides it if the user wants that, and all loops go on. Windows and Linux get a tray icon; on a desktop without one, starting Sift again shows the window. The interface may not close windows itself: it asks with `window_close` after it saved what was open. A click on a notification carries the conversation it was about. `brief.rs` looks every half minute whether it is time for the daily brief.

## Startup

The Rust `setup` hook opens the database (bootstrap connection first, then the
pool), sets the window background to match the resolved theme (dark, light, or
the OS appearance), then starts the supervisor: one poll loop, outbox drain, and
body backfill per account, plus a snooze watcher. Per-account work is owned by a
generation with a cancellation token, so removing an account stops its loops and
awaits them before its secrets and rows are deleted. The frontend shows a small
themed splash until React paints the shell.

## Differences between platforms

|                                  | macOS                  | Windows                     | Linux                                   |
| -------------------------------- | ---------------------- | --------------------------- | --------------------------------------- |
| Sign-ins                         | Keychain               | Credential Manager          | Secret Service (GNOME Keyring, KWallet) |
| Primary key                      | ⌘                      | Ctrl                        | Ctrl                                    |
| Unread count                     | Dock badge             | Overlay drawn in `badge.rs` | Launcher count, where supported         |
| Downloads marked as from the web | `com.apple.quarantine` | `Zone.Identifier`           | no equivalent                           |
| `mailto:`                        | deep-link plugin       | program argument            | deep-link plugin                        |

Shortcuts are stored in one notation where `⌘` means the primary key;
`src/keymap/format.ts` prints it for the current keyboard. `src/lib/platform.ts`
is the only place the frontend asks which system it runs on.
