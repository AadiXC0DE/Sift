# Roadmap

Goal: the best mail app there is, open source, on your own computer, with the AI you already pay for. A box is ticked only when the change is merged and its check has been run.

The comparison below was made on 26 December 2026 from the makers' own pages and from reviews. None of the other apps was tested here. Corrections are welcome, with a link.

## Is Sift better than the others?

Not everywhere yet.

**Where it is ahead.** Your mail stays on your computer, with no server and no telemetry. You choose the AI, including one that runs locally. The AI has no way to send, delete or open anything, so a message that tries to give it orders gets nothing. Shortcuts can be changed. It runs on Linux. It costs nothing.

**Where it is behind.**

|                            | Best today                                                         | Sift 2.5                               | Planned |
| -------------------------- | ------------------------------------------------------------------ | -------------------------------------- | ------- |
| Drafts that look things up | Superhuman: other mail, calendar, web                              | Other mail, files and free times       |         |
| Automations                | Slashy: mail, meetings, times. Spark tries them on real mail first | Rules in words, tried first; mail only | 2.6     |
| Mail that isn't Gmail      | Every desktop rival                                                | No                                     | 2.6     |
| Sign in with Google        | Every paid rival                                                   | App password                           | 2.6     |
| Creating events            | Superhuman, Mailspring                                             | Read-only calendar                     | 2.6     |
| PGP                        | Thunderbird, Hylki                                                 | No                                     | 2.6     |
| Phone                      | Superhuman, Shortwave, Spark                                       | No                                     | 3.0     |

**Not planned.** Tracking who opens your mail: Sift removes such pixels from the mail you get. Team inboxes and CRM: they need a server, and others do them well. Plugins that run code, and CSS snippets: an app that shows strangers' HTML and holds private mail can't keep them in check. The [MCP server](ai.md#sift-for-other-ai-apps) is the way to extend Sift.

## 2.2: mail you can rely on

A review of the whole core found faults that demo data had hidden. They come before anything new.

- [x] A message that may not have gone out is never shown as sent, and one that did is never sent twice
- [x] Several Bcc recipients
- [x] Mail that arrives while Sift is syncing
- [x] Labels over IMAP, with spaces, accents and any alphabet
- [x] Background work comes back by itself after sleep or a lost connection
- [x] A test server that is as strict as Gmail, so that this kind of fault can't hide again

## 2.2: and yours

Everything here is data, never code: small JSON files that Sift checks, and a settings page that writes the same files.

- [x] **OpenCode.** Any AI you connected there, version 1 and 2.
- [x] **Runs in the background.** An icon in the tray or menu bar, start at login, and Send later, reminders and new mail while the window is closed.
- [x] **Inbox tabs.** A tab is a search with a name: reorder, rename, count. What fits no tab stays where it was, so nothing disappears.
- [x] **Tabs in words.** “Investors: anybody who wants to fund us.” Sift shows matches from recent mail, you say which are right, and it says why it chose each one.
- [x] **Actions.** One key for several steps, such as label, mark read and archive, with one undo. In Ctrl+K, in the menu and on a key. An action can't send, delete forever or open anything.
- [x] **Themes.** Four colours make a theme; Sift works out the rest and checks that text can be read. Ten to start with, share one as a line of text, add yours with a pull request.
- [x] **Reading.** Text size for lists and for messages, zoom, one or two lines a row, and a choice of fonts.
- [x] **Keys in a file**, with a warning for conflicts, and all settings exported and imported without secrets.
- [x] **A brief** at a time you choose: what needs you, who wrote, and today's meetings.
- [x] **Templates** with a subject and gaps to fill in.
- [x] **Mail notifications for chosen tabs**, and any installed font.
- [ ] Formatting in templates.
- [x] **Speed that is measured.** Opening the app, moving in a list, opening a message, archiving and searching 100,000 messages, each with a limit that a build can't break.

## 2.3: ready when you are

- [x] **For you.** Replies, things to do and follow-ups in one place, each with the text it would send. One yes each.
- [x] **Asked once.** What a newly connected AI may do by itself, with every switch in sight.
- [x] **The next words while you write.**
- [x] **Follow-ups by themselves.** Sift notices which of your messages wait for an answer.
- [x] **Sent means sent.** The message is there at once, its draft is gone from Gmail, and an untouched reply leaves none.
- [x] **Mail looks the way it was made.** 172 open-source templates and four messages written for it are drawn as written and as Sift shows them, and compared: `scripts/mail-render-check.mjs`.

## 2.4: it knows

- [x] **At hand.** Codes, parcels, trips, bookings and bills, read on this computer without AI, and in the calendar.
- [x] **Drafts that look things up**: other mail, attached files, and when you are taken, with the sources shown.
- [x] **What you said you would do**, until it is done.
- [x] **Follow-ups that understand time**, such as “not before spring”.
- [x] **It learns from what you change**, in a list you can read and edit.
- [x] **Rules in words.** Tried on real mail before you turn one on. Everything a rule did is listed and can be undone.
- [x] **Big questions.** “How much did we pay Print Works this year?” reads every matching message in parts and shows a list with its sources and a sum.
- [x] **Aliases and signatures**, one for each address.
- [x] **Logos**, from the companies' own sites.

## 2.5: a nicer place to be

- [x] **Today**: the day, who waits and what is coming, while no message is open.
- [x] **Files**: every attachment in the mailbox, by kind, name or person.
- [x] **A right-click menu**, a list grouped by day, labels in color, and a view of what is chosen.
- [x] **A message being written can be put aside** while you read, or made large.
- [x] **Notifications can be paused, and a conversation muted.**
- [x] **A calendar with a week on top**, and a search that offers filters, people and files.
- [x] **Mail keeps the colors it was made with**, also while Sift is dark.
- [x] Icons and recent commands in Ctrl+K, a search in Settings, Outlook's shortcuts.

## 2.6: everywhere

- [ ] **Other mail.** iCloud, Fastmail and any IMAP server, then Outlook and Microsoft 365. Needs an app registration with Microsoft. Gmail stops fetching such mail in January 2027, so people need a place for it.
- [ ] **Sign in with Google.** Needs Google's review of the app.
- [ ] **Automations at a time or before a meeting**, next to those for new mail.
- [ ] Scanned documents, read on this computer, and older Office files.
- [ ] Dictation, on this computer.
- [ ] **Gmail's own filters and vacation reply**, edited in Sift, so they work while it is closed.
- [ ] **Creating and moving events.** Google’s calendar interface wants “Sign in with Google”; its older one may still take an app password, but Google calls it unsupported, so Sift doesn’t build on it.
- [ ] **PGP**, with the GnuPG that is on the computer.
- [ ] **Languages**, translated by people who speak them.
- [ ] **Slack and Telegram** through your own bot; **Notion** and task lists with your own key.

## 3.0

- [ ] iPhone and Android

## For the project

- [ ] Signed apps, so the first launch shows no warning. Needs an Apple developer account and a Windows certificate.
- [ ] winget, AUR (`sift-mail-bin`), Flathub, Homebrew's main catalogue once the Mac app is notarized
- [ ] Windows and Linux on ARM
- [x] Guide for contributors, issue forms, security policy, first issues that are real
- [x] The app itself on the website, to try before installing
- [ ] User documentation on the website: connecting Gmail is done

## Not checked on real hardware

Reports are welcome.

- Linux: Wayland, GNOME and KDE docks, Fedora and other rpm systems
- AI with a Gemini key and with a ChatGPT plan: tested against recorded formats, not live accounts
- OpenCode with a paid provider: tested with both programs and a stand-in for the model
- Updating from 1.1.1 on a Mac

## Rules every feature follows

1. **Nothing leaves the computer unless the user asked or switched it on**, and the privacy page lists it. An account that is excluded from AI stays excluded everywhere.
2. **A model never gets a tool that sends, deletes or opens anything.** Sift does the work; the model only returns text. Text from mail, files, calendars and web feeds is data in `Request::data`, never in instructions.
3. **The user presses Send.**
4. **Mail is never hidden without a trace.** Whatever sorts it can say why.
5. **It belongs where it is needed.** A verb in place, no assistant name, sparkles, gradients or chat bubbles. One mark says one thing; nothing overlaps; labels line up. Works in light and dark, at 860 px wide, and by keyboard.
6. **Plain words.** Short sentences, no dashes for drama, errors that say what to do.
7. **Three systems.** macOS, Windows and Linux, or a sentence saying why not.
8. **Proof.** Rust tests for logic, through the stand-in mail server where mail is involved, a fixture command and browser test for each flow, and a look at screenshots.

## Working on it in parallel

- One feature is one module (`src-tauri/src/<name>/`, `commands/<name>.rs`, `src/features/<name>/`, `src/styles/<name>.css`), so branches rarely touch the same lines. Add registrations at the end of their lists.
- Database migrations are numbered in one list in `src-tauri/src/db/mod.rs`. Take the next free number and say so in the pull request.
- Give each checkout its own test port: `SIFT_E2E_PORT=4410`, `PW_WORKERS=1`.
- Don't push, tag, or edit the changelog, README, site or this file from a feature branch. That happens once, when features come together.
