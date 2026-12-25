# Roadmap

Goal: everything a paid AI mail service such as Slashy does that is worth having, on your own computer, with the AI you already pay for. A box is ticked only when the change is merged and its check has been run.

## Where we stand

|                              | Slashy                 | Sift 2.1                                               | Planned                                    |
| ---------------------------- | ---------------------- | ------------------------------------------------------ | ------------------------------------------ |
| Drafts in your voice         | Yes                    | Yes, waiting in grey, with a style note you can edit   |                                            |
| Questions about your mail    | Yes                    | Yes, in search, with sources and attached files        | Totals over many emails (2.2)              |
| What needs you               | Sorted before you look | The same, if you turn it on: a line and replies        | Your own labels in words (2.2)             |
| Doing it in a sentence       | Yes                    | Yes, and you see what changes first                    |                                            |
| Follow-ups                   | Yes                    | Reply-aware reminders, “No answer yet”                 |                                            |
| Calendar and meeting prep    | Yes                    | Invitations, week, free times, preparation (read-only) |                                            |
| Use from Claude, Codex, etc. | Hosted MCP server      | Local MCP server: reads and drafts, never sends        |                                            |
| Memory of people             | Yes                    | A card and a note you can read and edit                |                                            |
| Mailing lists                | Unsubscribe            | One view to leave many and archive what they sent      |                                            |
| Automations                  | Yes                    | Rules, also written from a sentence                    | With AI steps, times and meetings (2.2)    |
| Slack, iMessage              | Yes                    | No                                                     | Slack and Telegram with your own bot (2.3) |
| CRM and notes                | HubSpot, Attio, Notion | No                                                     | 2.3                                        |
| Outlook                      | Yes                    | No                                                     | 2.3                                        |
| Phone                        | iPhone                 | No                                                     | 3.0                                        |
| Windows and Linux apps       | No                     | Yes                                                    |                                            |
| Works offline                | Not stated             | Yes                                                    |                                            |
| Price                        | About $30 a month      | Free                                                   |                                            |
| Tracks who opens your mail   | Yes                    | No, and it removes other people's                      | Not planned, on purpose                    |

## 2.2

- [ ] **Automations.** When (mail arrives, a time, before a meeting), then (label, draft, brief, notify). Everything it did is listed and can be undone.
- [ ] **Your own labels, in words.** “Investors: anybody who wants to fund us” is applied while new mail is prepared.
- [ ] **Big questions.** “How much did we pay Print Works this year?” reads every matching message in parts and shows a table with its sources.
- [ ] Scanned documents (reading text from pictures, on this computer), and older Office files.

## 2.3: everywhere

- [ ] **Other mail.** iCloud, Fastmail and any IMAP server. Outlook and Microsoft 365 need an app registration with Microsoft.
- [ ] **Slack and Telegram**, through your own bot, while Sift is running.
- [ ] **HubSpot, Attio and Notion**, with your own key.
- [ ] **Dictation**, on this computer.
- [ ] Google AI plans through the Antigravity program.

## 3.0

- [ ] iPhone and Android
- [ ] Apple notarization and a Windows certificate, so the first launch shows no warning

## Not checked on real hardware

Reports are welcome.

- Linux: Wayland, GNOME and KDE docks, Fedora and other rpm systems
- AI with a Gemini key and with a ChatGPT plan: tested against recorded formats, not live accounts
- Updating from 1.1.1 on a Mac

## Rules every feature follows

1. **Nothing leaves the computer unless the user asked or switched it on**, and the privacy page lists it. An account that is excluded from AI stays excluded everywhere.
2. **A model never gets a tool that sends, deletes or opens anything.** Sift does the work; the model only returns text. Text from mail, files, calendars and web feeds is data in `Request::data`, never in instructions.
3. **The user presses Send.**
4. **It belongs where it is needed.** A verb in place, no assistant name, sparkles, gradients or chat bubbles. One mark says one thing; nothing overlaps; labels line up. Works in light and dark, at 860 px wide, and by keyboard.
5. **Plain words.** Short sentences, no dashes for drama, errors that say what to do.
6. **Three systems.** macOS, Windows and Linux, or a sentence saying why not.
7. **Proof.** Rust tests for logic, a fixture command and browser test for each flow, and a look at screenshots.

## Working on it in parallel

- Branch from `next`. One feature is one module (`src-tauri/src/<name>/`, `commands/<name>.rs`, `src/features/<name>/`, `src/styles/<name>.css`), so branches rarely touch the same lines. Add registrations at the end of their lists.
- Database migrations are numbered in one list. 0019 to 0022 are taken (calendar, attached files, prepared inbox, people).
- Use one build folder for every checkout: `CARGO_TARGET_DIR=C:/Projects/sift/src-tauri/target` on the main PC. Builds then wait for each other instead of filling the memory.
- Give each checkout its own test port: `SIFT_E2E_PORT=4410`, `PW_WORKERS=1`.
- Don't push, tag, or edit the changelog, README, site or this file from a feature branch. That happens once, when features come together.
