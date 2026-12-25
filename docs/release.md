# Releasing Sift

A `v*` tag builds macOS (universal), Windows (x64) and Linux (x64), verifies every file, and publishes one GitHub release with `latest.json` for the in-app updater. The workflow is [`release.yml`](../.github/workflows/release.yml).

## Before you tag

GitHub only runs a quick check. The slower suites run on your machine:

```sh
pnpm lint && pnpm test
pnpm e2e:bundle && PW_PREVIEW=1 pnpm e2e
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
pnpm tauri build            # then open the app and use it
```

Try the packaged app with a made-up mailbox by setting `SIFT_DEMO=1` and pointing `SIFT_DATA_DIR` at an empty folder. The packaged content policy and web view differ from the browser suite, so look at a message, the composer and an attachment preview there.

## Cut the release

```sh
pnpm exec tsx scripts/bump-version.ts 2.1.0
# add a "## v2.1.0 (date)" section to CHANGELOG.md; it becomes the release notes
pnpm exec tsx scripts/check-versions.ts --tag v2.1.0
git commit -am "Sift 2.1.0" && git tag v2.1.0 && git push origin main v2.1.0
```

The release stays a draft until these pass:

| Check                                                                                   | Script                                                    |
| --------------------------------------------------------------------------------------- | --------------------------------------------------------- |
| Versions, changelog and tag agree                                                       | `check-versions.ts`                                       |
| macOS: both architectures, ad-hoc signature, DMG under 20 MiB, startup JS under 250 KiB | `compress-dmg.sh`, `verify-release.sh`, `check-bundle.sh` |
| All five installers exist, and each updater signature matches Sift's public key         | `release-metadata.ts`                                     |
| The uploaded files, downloaded again, match `SHA256SUMS`                                | `release-metadata.ts --verify-remote`                     |
| The updater refuses bad signatures, wrong platforms and older versions                  | `updater-dryrun.ts`                                       |
| The previous release can still be downloaded, for rolling back                          | `verify-release.sh --rollback-check`                      |

Afterwards, update the Homebrew cask in `AadiXC0DE/homebrew-tap` (a copy is in `Casks/sift.rb`) with the new version and the DMG's checksum.

## Secrets

| Actions secret                                                    | Needed for                                                 |
| ----------------------------------------------------------------- | ---------------------------------------------------------- |
| `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Signing updates. Losing this key strands every install.    |
| `VERCEL_DEPLOY_HOOK_URL`                                          | Rebuilding the site after a release. Optional.             |
| `SIFT_GOOGLE_CLIENT_ID`, `SIFT_GOOGLE_CLIENT_SECRET`              | “Sign in with Google”. Optional; see [oauth.md](oauth.md). |

The matching public key is in `src-tauri/tauri.conf.json`. Local builds have no private key, so pass `--config '{"bundle":{"createUpdaterArtifacts":false}}'`.

Builds are not yet notarized by Apple or signed with a Windows certificate. That needs an Apple Developer ID and a code-signing certificate; the site explains the resulting first-launch warnings.

## Rolling back

Install the previous version from its release page. Before upgrading a database, Sift saves a copy in `backups/` in its data folder and keeps the newest three. An older app refuses to open a newer database instead of damaging it, so restore that copy if it does.
