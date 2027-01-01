# Contributing

Issues and pull requests are welcome. This page has the setup, the checks CI runs, how to try a build on your desktop, and how the README's images are made.

## Setup

You need Rust 1.92 or newer and the development files for Cairo, Pango, Wayland and D-Bus (Debian and Ubuntu: `pkg-config libcairo2-dev libpango1.0-dev libwayland-dev libdbus-1-dev dbus`).

```sh
git clone https://github.com/CPT-Dawn/Lucent.git && cd Lucent
cargo build --release
```

## Checks

CI ([`ci.yml`](.github/workflows/ci.yml)) runs these on every push and pull request. Run them before you open one:

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --all-targets --features test-hooks -- -D warnings
cargo test --locked
cargo test --locked --features test-hooks
```

The pre-push hook in `.githooks` runs the same five before every push. Enable it once per clone: `git config core.hooksPath .githooks`.

The `test-hooks` feature adds a D-Bus interface the bus tests use to click Popups without a compositor. Plain `cargo test` proves release builds lack it. Never enable it in a build you install.

## Trying a build on your desktop

Only one daemon can own the notification bus name. When nothing owns it (`busctl --user status org.freedesktop.Notifications` fails), start your build and send it a Notification:

```sh
LUCENT_LOG=debug ./target/release/lucent
notify-send "Hello" "from my build"
./target/release/lucent osd volume show   # the OSD, without changing the volume
```

Once your build exits, D-Bus activation goes back to the installed `/usr/bin/lucent`.

## Design

The vocabulary is in [GLOSSARY.md](GLOSSARY.md) and the big decisions are in [docs/adr/](docs/adr/). Changes that cost idle memory or wakeups need a very good reason. The [benchmark](docs/benchmark.md) is run by hand before a release; it needs a live Wayland session.

## The README's images

| File | How it is made |
| --- | --- |
| `assets/midnight-bloom.png`, `light.png`, `opaque.png` | The five `notify-send` commands in [Usage](docs/usage.md#try-it), on Hyprland with Lucent's own blur and Breeze icons (Breeze Dark on the dark Presets), captured over a test pattern |
| `assets/osd.png` | `lucent osd volume show` at 65% |
| `assets/logo.svg` | Hand-written SVG in the Midnight Bloom palette |
| `assets/social-preview.png` | The three Preset screenshots side by side, composed with the readme skill's `readme-assets social`; uploaded under Settings → Social preview |

## Pull requests

Use [conventional commits](https://www.conventionalcommits.org/) (`fix(osd): …`, `feat: …`). Add a line to the Unreleased section of [CHANGELOG.md](CHANGELOG.md) for anything a user would notice.

## Releases

Releases go out by themselves. [`security-release.yml`](.github/workflows/security-release.yml) runs after every audit of `main`, daily at least, and releases the first of these that applies:

| What | When | What is in it |
| --- | --- | --- |
| The last release has a known vulnerability, and `main` has the fix | The same day | The last release with only the vulnerable crates updated |
| The last release is tagged, but GitHub or the AUR doesn't have it | In the next run | The same commit again |
| `main` has a version that isn't tagged | At once. The owner merged the release pull request | `main` as it is |
| Something else that ships has changed | Once the last release is a week old | All of `main` |

Ordinary changes wait for a week so that AUR users get one update with all of them instead of one per merge. Changes to CI, docs, tests and dev-dependencies never cause a release. `UNSHIPPED` in [`release_config.sh`](.github/scripts/release_config.sh) lists those paths.

Every release goes through the same steps, one release at a time:

1. The release is one commit with the new version and its [CHANGELOG.md](CHANGELOG.md) section. What you write under Unreleased becomes the section.
2. That exact commit has to pass the tests, and its packages have to install and start on a clean Arch system. If one of these fails, nothing is published and an issue asks for the owner. The next daily run tries again.
3. Then [`release-bin.yml`](.github/workflows/release-bin.yml) tags the commit, publishes the tarballs with a build attestation, and updates the `lucent` and `lucent-bin` AUR packages.
4. [`bring_back.sh`](.github/scripts/bring_back.sh) merges the tag into `main`.

When a run dies between two of these steps, the next one picks up there.

The version follows the commits since the last release: a breaking change (`feat!:` or a `BREAKING CHANGE:` footer) makes it a major one, a `feat:` a minor one, anything else a patch.

### The release pull request

[`release-pr.yml`](.github/workflows/release-pr.yml) keeps a pull request open that shows the next ordinary release. Nobody has to merge it. Merging it releases that version the same day. If a security release or an undo takes that version number first, the pull request is opened again with the next one.

A major version goes out only that way. An issue assigned to the owner links the pull request, and merging it is the whole approval. Until then security fixes still go out, and everything else waits.

### Security fixes

Only RustSec vulnerabilities in crates the packages contain count, and `deny.toml` can ignore one with a reason. The release takes the last one, changes those crates in `Cargo.lock` to what `main` uses, and bumps the patch version. The commit also takes `main`'s workflow files, because GitHub won't let a workflow push older ones. When the fix needs more than `Cargo.lock`, all of `main` is released that day instead. Each crate that can be fixed is, whatever the others need, and the release notes name what stays open.

### When it stops

An issue named "A release needs you" says why and what to do, and closes once the last release is on GitHub and in the AUR. It opens when a release fails, after three automatic releases in a week, when `main`'s dependencies have a vulnerability the last release doesn't, or when someone changed the release pull request by hand.

```sh
gh workflow disable security-release.yml                     # stop every automatic release (enable turns it back on)
gh workflow run security-release.yml -f undo=v2.2.1          # ship that version again as the newest
gh workflow run security-release.yml -f now=true             # release main without waiting for the week to end
gh workflow run security-release.yml -f now=true -f dry_run=true   # build, test and install it, publish nothing
```

When an undo fails before it has published anything, an issue named "An undo needs you" says so. Nothing tries an undo again by itself and nothing closes that issue, so run the command again and close it.

An undo also pauses automatic releases, security fixes included, until the release pull request is merged after it. Revert or pin what was bad on `main` before that.

### By hand

Disable `security-release.yml` first, or it releases the new version as soon as `main` has it. Then bump `Cargo.toml`, run `cargo update -p lucent`, turn the Unreleased section into `## [X.Y.Z] - <date>` with its link at the bottom, and commit `chore(release): prepare for vX.Y.Z`. When CI is green:

```sh
git tag -s vX.Y.Z -m "Lucent X.Y.Z"
git push origin vX.Y.Z
gh release create vX.Y.Z --verify-tag --title "Lucent X.Y.Z" --notes-file NOTES.md
```

Publishing the release, not the tag, starts `release-bin.yml`.
