# Contributing to Sift

Thank you for wanting to help. You don't need to ask before fixing a bug, adding a theme or correcting a text. For a new feature, please open an issue first, so that nobody builds something that doesn't fit. The [roadmap](docs/roadmap.md) says what is planned, what is not, and the rules every feature follows.

## Start

You need Node 20+, pnpm 9+, stable Rust and [Tauri's system packages](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm install
SIFT_DEMO=1 SIFT_DATA_DIR=/tmp/sift-demo pnpm tauri dev
```

On Windows, in PowerShell:

```powershell
$env:SIFT_DEMO = "1"; $env:SIFT_DATA_DIR = "$env:TEMP\sift-demo"; pnpm tauri dev
```

That starts Sift with a made-up mailbox. Nothing is sent and your own mail isn't touched.

For the interface alone you don't need Rust: `pnpm exec vite --config e2e/vite.e2e.config.ts`, then open <http://127.0.0.1:4399/e2e/fixture/index.e2e.html?scenario=demo&ai=1&ready=1>. It runs the real interface with a stand-in for the Rust side.

[Architecture](docs/architecture.md) explains how the parts fit together, and [AI in Sift](docs/ai.md) what a model may and may not do.

## Good places to begin

- **A theme.** Four colours for light and four for dark. See below; no code needed.
- **A mail that looks wrong.** Open its menu, “View source”, remove what is private, and attach it to an issue.
- **A shortcut set** of another mail app, in [`src/keymap/defaults.ts`](src/keymap/defaults.ts).
- **[Good first issues](https://github.com/AadiXC0DE/Sift/labels/good%20first%20issue).**

## Add a theme

1. In Sift: Settings, Appearance, “Make your own”.
2. Copy one of the files in [`src/features/themes/gallery`](src/features/themes/gallery) and put your colours, its name and yours in it.
3. Run `pnpm test themes`. It checks that all text can be read. Sift moves shades that are hard to read by itself, so this nearly always passes.
4. Open a pull request with a screenshot in light and in dark. For a palette somebody else made, name them as the author and check that they allow it.

## Before a pull request

```sh
pnpm lint && pnpm test                                # interface
pnpm e2e:bundle && PW_PREVIEW=1 pnpm e2e              # in a browser
cargo test --manifest-path src-tauri/Cargo.toml       # Rust
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

- **One thing at a time.** A small pull request is looked at sooner.
- **A test that fails without your change.** Where mail is involved it goes through the stand-in mail server in `src-tauri/tests/support/fake_imap.rs`: tests that only used made-up data in the database have hidden serious bugs before.
- **For something people see:** a screenshot in light and dark, and it works by keyboard and in a window 860 px wide.
- **Plain words in the interface.** Short sentences, no exclamation marks, errors that say what to do.
- **Comments say why**, not what.
- Write the title of the pull request as something a user would understand, if they notice the change.

Using an AI to write code is fine. You answer for it: you have read it, you understand it and you have tried it. Say so in the pull request.

## Never

- Something that sends mail, or deletes it for good, without the user pressing the button.
- A request to a server that the [privacy page](https://usesift.xyz/privacy) doesn't list. Sift counts and reports nothing.
- A tool for a model that can send, delete or open something.
- Real mail, addresses or passwords in tests, screenshots or issues.

By contributing you agree that your work is published under the [MIT license](LICENSE). Please be kind; the [code of conduct](CODE_OF_CONDUCT.md) applies.
