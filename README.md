<p align="center"><img src="sift-site/public/logo.png" width="72" alt="" /></p>
<h1 align="center">Sift</h1>
<p align="center">Gmail, without the browser tab. For Mac, Windows and Linux.</p>
<p align="center"><a href="https://usesift.xyz/download"><strong>Download</strong></a> · <a href="https://usesift.xyz">Website</a> · <a href="CHANGELOG.md">What’s new</a></p>

![Sift’s inbox: the People tab with unread conversations, and an open conversation](docs/images/sift-inbox.png)

<p align="center"><sub>The real app, showing a made-up mailbox.</sub></p>

Sift keeps your mail in a local database, so opening, searching and clearing it never waits for a web page. A Rust core does the work and your system's own web view draws it, so no browser is bundled. There is no Sift account and no Sift server.

## What it does

- **Split inbox.** People in one tab, notifications and newsletters in their own.
- **The next step is already there.** Replies in your style wait in grey, and Tab takes them. The inbox can say what each message wants. Uses the ChatGPT or Claude plan, API key or local model you have. [How it works](docs/ai.md).
- **Say what to do.** Ctrl+K, then “archive newsletters older than two weeks”. You see what will change first, and one undo takes it back.
- **Search that answers.** Words find mail, also inside attached files. Questions get an answer above the mail it came from.
- **Calendar.** Answer invitations, see your week, offer free times, and prepare for a meeting.
- **People and mailing lists.** See where you stand with somebody, and leave the lists you never read in one go.
- **Snooze and send later.** Type “fri 3pm” or “2 days”, or pick a time.
- **Follow-ups.** A reminder that disappears when somebody replies first.
- **Snippets.** Type `;` and a name to insert text you use often, with the recipient's name filled in.
- **Shortcuts you can change.** Start from Sift's, Gmail's or Superhuman's.
- **Every Gmail account in one list**, or one at a time.
- **Privacy.** Remote images wait for your OK, and tracking pixels are removed.
- **Works offline.** Search and read downloaded mail; changes sync when you reconnect.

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

Builds with their own Google client ID can offer “Sign in with Google” instead: see [docs/oauth.md](docs/oauth.md).

## Where your data goes

Mail travels directly between your computer and Google over TLS. Sign-ins are kept in the macOS Keychain, Windows Credential Manager or your Linux keyring, never in the database. Sift contacts GitHub to check for updates, which you can turn off, and loads a sender's images only when you allow it. If you add a calendar, Sift reads it from the address you gave. If you connect an AI, the messages a task needs go straight to it when you ask for that task, or when new mail arrives if you turned that on. The [privacy page](https://usesift.xyz/privacy) lists all of it.

## Build it

You need Node 20+, pnpm 9+, stable Rust and [Tauri's system packages](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm install
pnpm tauri dev
```

To try it with a made-up mailbox instead of your own, set `SIFT_DEMO=1` and point `SIFT_DATA_DIR` at an empty folder.

```sh
pnpm lint && pnpm test                                # frontend
pnpm e2e                                              # browser suite
cargo test --manifest-path src-tauri/Cargo.toml       # Rust core
```

More: [architecture](docs/architecture.md), [releasing](docs/release.md), [roadmap](docs/roadmap.md). Bugs and ideas are welcome in [issues](https://github.com/AadiXC0DE/Sift/issues).

## License

[MIT](LICENSE)
