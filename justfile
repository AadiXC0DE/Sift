default: dev

dev:
  pnpm tauri dev

dev-vite:
  pnpm dev:vite

test:
  pnpm test
  cargo test --manifest-path src-tauri/Cargo.toml

lint:
  pnpm lint
  cargo fmt --check --manifest-path src-tauri/Cargo.toml
  cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings

build:
  pnpm build
  pnpm tauri build

build-debug:
  pnpm tauri build --debug

bench:
  ./scripts/bench-start.sh

bench-start:
  ./scripts/bench-start.sh

# Lists, counts and searches with 100,000 made-up messages. Filling them in takes
# minutes the first time. `just bench-100k --only searches` measures one part.
bench-100k *args:
  cargo bench --manifest-path src-tauri/Cargo.toml --bench mailbox -- {{args}}

bench-mem:
  ./scripts/bench-mem.sh

screenshots:
  pnpm tsx scripts/screenshots.ts

check-dto:
  pnpm tsx scripts/check-dto-sync.ts

check-versions:
  pnpm exec tsx scripts/check-versions.ts

release-dryrun:
  pnpm exec tsx scripts/updater-dryrun.ts

verify-release:
  bash scripts/verify-release.sh --selftest
