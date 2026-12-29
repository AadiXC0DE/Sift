<p align="center"><img src="sift-site/public/logo.png" width="72" alt="" /></p>
<h1 align="center">Sift</h1>
<p align="center"><strong>Mail, sifted.</strong> A fast, open-source Gmail app for Mac, Windows and Linux.</p>
<p align="center"><a href="https://usesift.xyz/download"><strong>Download</strong></a> · <a href="https://usesift.xyz">Try it in your browser</a> · <a href="https://usesift.xyz/compare">Compare</a> · <a href="CHANGELOG.md">What’s new</a></p>

![Sift’s inbox: the People tab with unread conversations, and an open conversation](docs/images/sift-inbox.png)

<p align="center"><sub>The real app, showing a made-up mailbox.</sub></p>

Sift keeps your mail in a local database, so opening, searching and clearing it never waits for a web page. A Rust core does the work and your system's own web view draws it, so no browser is bundled. There is no Sift account, no Sift server and no telemetry: Sift counts and reports nothing.

## What it does

- **An inbox in tabs.** People, notifications and newsletters apart, and tabs of your own: from a search, or described in words such as “anybody who wants to invest in us”. Every conversation can say why it is where it is.
- **What you need, on top.** Sign-in codes, parcels, flights, tables and bills are read out of a message on your computer, without AI, and what is coming stands in your calendar.
- **Your day.** While no message is open, Sift shows what comes next, who waits for you, and what is on its way.
- **The next step is already there.** Replies in your style wait in grey, and Tab takes them. A fact they need is looked up in your mail, and you see where it is from. The inbox says what each message wants, and “For you” has your answers, follow-ups and what you promised. Uses the ChatGPT or Claude plan, API key or local model you have, or what you connected to OpenCode. [How it works](docs/ai.md).
- **Say what to do.** Ctrl+K, then “archive newsletters older than two weeks”. You see what will change first, and one undo takes it back.
- **Search that answers.** Words find mail, also inside attached files. Questions get an answer above the mail it came from, and “How much did we pay them this year?” gets a list with a sum.
- **Files.** Every file anybody sent you in one place, by month, kind, name or person.
- **Rules in your own words**, tried on real mail before you turn them on, with a list of everything they did.
- **Calendar.** Answer invitations, see your week, join a call, offer free times, and prepare for a meeting.
- **People and mailing lists.** See where you stand with somebody, and leave the lists you never read in one go.
- **Snooze and send later.** Type “fri 3pm” or “2 days”, or pick a time.
- **Follow-ups.** A reminder that disappears when somebody replies first.
- **Quiet.** Mute a conversation that goes on without you, or pause notifications until tomorrow.
- **Write and read at once.** Minimize a message you're writing, look something up, and go on.
- **Snippets.** Type `;` and a name to insert text you use often, with the recipient's name filled in. A `[gap]` has to be filled before the message leaves.
- **Make it yours.** Ten themes or your own from four colors, one key for several steps, and any shortcut changed. Start from Sift's, Gmail's, Superhuman's or Outlook's keys, and take your setup along in one file.
- **Every Gmail account in one list**, or one at a time, and every address you own with its own signature.
- **Privacy.** Tracking pixels are removed, and remote images can be switched off.
- **Works offline**, and while its window is closed: scheduled mail leaves, reminders come, and a daily brief says what waits.

## Install

Get the file for your system from the [download page](https://usesift.xyz/download), which also explains the warning you'll see the first time: Sift isn't registered with Apple or Microsoft yet.

| System                  | File                                                |
| ----------------------- | --------------------------------------------------- |
| macOS 13 or newer       | `.dmg`, or `brew install --cask aadixc0de/tap/sift` |
| Windows 10 and 11 (x64) | `-setup.exe`                                        |
| Linux (x64)             | `.AppImage`, `.deb` or `.rpm`                       |

Then connect Gmail:

1. Turn on [2-Step Verification](https://myaccount.google.com/signinoptions/two-step-verification).
2. Create an [app password](https://myaccount.google.com/apppasswords) named Sift.
3. Paste it into Sift.

Google says app passwords aren't available? [Here is why](https://usesift.xyz/connect).

Builds with their own Google client ID can offer “Sign in with Google” instead: see [docs/oauth.md](docs/oauth.md).

## Where your data goes

Mail travels directly between your computer and Google over TLS. Sign-ins are kept in the macOS Keychain, Windows Credential Manager or your Linux keyring, never in the database. Sift contacts GitHub to check for updates, which you can turn off, and loads the images in a message, and the logo of a company that writes to you, from its sender’s server, which you can turn off. Tracking pixels are removed either way. If you add a calendar, Sift reads it from the address you gave. If you connect an AI, the messages a task needs go straight to it when you ask for that task, or on its own for what you agreed to when you connected it. The [privacy page](https://usesift.xyz/privacy) lists all of it.

## Build it

You need Node 20+, pnpm 9+, stable Rust and [Tauri's system packages](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm install
pnpm tauri dev
```

To try it with a made-up mailbox instead of your own, set `SIFT_DEMO=1` and point `SIFT_DATA_DIR` at an empty folder.

```sh
pnpm lint && pnpm test                                # frontend
pnpm e2e:bundle && PW_PREVIEW=1 pnpm e2e              # in a browser
cargo test --manifest-path src-tauri/Cargo.toml       # Rust core
```

## Help

Bugs, ideas, themes and code are welcome: [CONTRIBUTING.md](CONTRIBUTING.md) says how to start. The [roadmap](docs/roadmap.md) says how Sift compares with other mail apps and what comes next. More to read: [architecture](docs/architecture.md), [AI in Sift](docs/ai.md), [releasing](docs/release.md), [security](SECURITY.md).

## License

[MIT](LICENSE)
