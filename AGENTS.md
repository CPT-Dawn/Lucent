# Lucent

## Agent skills

### Issue tracker

Issues live in GitHub Issues for `CPT-Dawn/Lucent`, managed via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Default canonical labels: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one `GLOSSARY.md` and `docs/adr/` at the repo root. See `docs/agents/domain.md`.

## Commands

- Build: `cargo build --release`
- Test: `cargo test --all-targets` and `cargo test --all-targets --features test-hooks` (CI runs both; the second compiles in the hooks the bus tests click Popups with)
- Lint: `cargo clippy --all-targets -- -D warnings`, again with `--features test-hooks`; `cargo fmt --check`
- Run on the desktop: when nothing owns `org.freedesktop.Notifications` (`busctl --user status org.freedesktop.Notifications` fails), start `./target/release/lucent`, send with `notify-send`, then kill it; D-Bus activation goes back to `/usr/bin/lucent`. `lucent osd volume show` shows the OSD without changing the volume.
- Release: nothing to do. `security-release.yml` releases security fixes the same day and everything else weekly, and merging the release PR (`release-pr.yml` keeps it current) releases that day. A major version waits for the owner to merge that PR: never merge it for them. Never bump the version on `main` yourself: an untagged version there is released at once. CONTRIBUTING.md, Releases, has the undo, the dry run and the way to release by hand. AUR `lucent-git` is separate: run `aur-git.yml` (`publish=true`) once, and again only when `packaging/aur-git/PKGBUILD` changes; its pkgver follows `main` on its own.

<!-- gantry:begin: gantry init writes this section; edit outside it -->
## Gantry

- Agent-first: agents write, review, land and maintain the code here. The owner decides what the product does and does not read the code, so what no check proves, nobody has checked. A rule that matters is a check whose failure says the fix, and prose holds only what a check can't.
- The next agent starts cold and copies the code it finds. Keep one way to do each thing: a change moves every caller, deletes the path it replaces, and corrects the docs and comments that describe it. Keep an old path only for released builds, saved data or outside users that need it, and say which.
- Tests: take the expected value from the spec, never from what the code returns, and see each new test fail without its change. Loosening, skipping or deleting a check to get to green needs a reason from the spec, in the commit.
- Gate: `cargo fmt --all -- --check && cargo clippy --locked --all-targets -- -D warnings && cargo clippy --locked --all-targets --features test-hooks -- -D warnings && cargo test --locked && cargo test --locked --features test-hooks`
- Verify: `cargo fmt --all -- --check && cargo clippy --locked --all-targets -- -D warnings && cargo clippy --locked --all-targets --features test-hooks -- -D warnings && cargo test --locked && cargo test --locked --features test-hooks`
- Work is done when the gate passes. The verify is the full run: once, after review, before the push.
- Hooks: Gantry's hooks watch every tool call. A command they refuse says why: do what it says, never work around it.
- The repo keeps a pre-push hook in `.githooks`; enable it with `git config core.hooksPath .githooks`.
- Lab: this repo declares no stacks or devices, so it takes no devlab lease.
<!-- gantry:end -->
