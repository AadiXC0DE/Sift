# Roadmap: Sift 2.0

Working plan for the cross-platform overhaul on `overhaul/cross-platform`. Boxes are
ticked only when the change is committed and its check has been run.

Ground rules: commit locally in small steps, push once at the end, keep GitHub CI
light, and never tick something that was only assumed to work.

## 0. Baseline
- [x] Project builds on Windows; frontend lint, build and unit tests run
- [x] Rust suite result recorded on Windows
- [ ] App launched on Windows with the demo mailbox and inspected

## 1. Things that claim to work but do not
Found by tracing every setting from the UI to a reader of its value.
- [x] `stripTrackers`: the switch changes nothing; trackers are not removed
- [x] `afterArchive`: ignored after archiving
- [x] `darkModeEmails`: ignored by the mail frame
- [x] `uiFont`: ignored; no font is applied
- [ ] `splitInbox`: ignored; no split exists
- [x] `readingPane`: reset to "right" on every launch
- [x] `remoteImages`: "ask" is rewritten to "always" on launch, while the README says Sift asks
- [ ] `snippetLines`, `sidebarLabels`, `messageFont`, `messageFontSize`, `replyDefault`: stored, no UI, no effect
- [x] Shortcut remapping: advertised, but no UI and nothing reads saved bindings
- [x] Shortcuts tab: cut off at 24 rows and shows internal action names
- [x] "Reset local data" clears only localStorage
- [x] Hidden "bench" button pointing at localhost ships in Settings
- [x] Remove account has no confirmation

## 2. Windows and Linux
- [x] Credentials: Windows Credential Manager backend
- [ ] Credentials: Linux Secret Service backend, with a clear error when none runs
- [x] `⌘` bindings match only the Meta key; use Ctrl off macOS, and show Ctrl in labels
- [x] "Mac", "Keychain", "Dock" wording off macOS
- [x] Title bar spacing assumes macOS window buttons
- [ ] Unread badge: taskbar overlay on Windows, launcher count on Linux
- [ ] Second launch and `mailto:` reach the running window
- [ ] Attachment preview (PDF) under each WebView's CSP
- [x] Mark-of-the-Web on saved attachments (the Windows equivalent of quarantine)
- [ ] Installers: NSIS on Windows; AppImage, deb and rpm on Linux
- [ ] Updater metadata for all three platforms

## 3. Dependencies
- [x] npm: Base UI (package renamed), Tiptap 3, React, Vite, ESLint, Vitest, TypeScript
- [x] Rust: Tauri and plugins, rusqlite, mail-parser, reqwest, rand and the rest
- [ ] Unused packages removed; `cargo audit` and `pnpm audit` clean (issue 14)

## 4. Architecture
- [ ] Split `ComposerSheet`, `ThreadView`, `App` and `SettingsDialog`
- [x] One command registry behind palette, shortcuts and help
- [ ] Inline styles moved to shared classes and tokens
- [ ] Stale comments and dead code from the acceptance dossier

## 5. New features
Chosen from what people pay for in Superhuman, Shortwave, Spark and Mimestream,
limited to what works locally without a Sift server.
- [ ] Split inbox: People, Notifications, Newsletters, plus custom splits
- [ ] Snippets with variables, inserted with `;`
- [ ] Follow-up reminders that clear themselves when a reply arrives
- [ ] Tracking-pixel report per message
- [ ] Calendar invites shown as a card, with RSVP
- [ ] Bulk unsubscribe view
- [x] Command palette covers every action, account and label

## 6. Design
- [ ] Refresh tokens, type, list, reader, composer, settings and empty states
- [x] Contrast check runs with lint (issue 13)

## 7. Ship
- [ ] Landing page, README, screenshots, repo details
- [ ] Merge PR 12 and the overhaul; close issues 13 and 14
- [ ] Release for macOS, Windows and Linux
