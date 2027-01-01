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

A maintainer signs a `vX.Y.Z` tag and publishes a GitHub Release for it. [`release-bin.yml`](.github/workflows/release-bin.yml) then builds the tarballs, installs and starts both packages on a clean Arch system, and publishes the `lucent` and `lucent-bin` AUR packages.

[`release-pr.yml`](.github/workflows/release-pr.yml) keeps a pull request open with the next version and its [CHANGELOG.md](CHANGELOG.md) section. To release, merge it and run the commands it gives. What you write under Unreleased becomes the section.

### Automatic security releases

[`security-release.yml`](.github/workflows/security-release.yml) releases a security fix without waiting for a maintainer. It runs after every audit of `main`, daily at least:

1. It audits the last release, as shipped. Only RustSec vulnerabilities in crates the packages contain count, and `deny.toml` can ignore one with a reason.
2. If `main` already has the fixed versions, it takes the last release, changes those crates in `Cargo.lock` to what `main` uses, and bumps the patch version. Nothing else that is unreleased on `main` goes into the packages. The commit does take `main`'s workflow files: GitHub won't let a workflow push older ones.
3. That exact commit has to pass the tests, and its packages have to install and start on a clean Arch system.
4. Then it tags the commit, publishes it like any other release, merges the tag back into `main`, and opens an issue that says what shipped.

It stands back and opens an issue when the fix needs more than `Cargo.lock`, when `main` holds a version that isn't tagged yet, or after three automatic releases in a week.

```sh
gh workflow disable security-release.yml                     # stop it (enable turns it back on)
gh workflow run security-release.yml -f undo=v2.2.1          # ship that version again as the newest
```

An undo also pauses automatic releases until the next signed one. Pin or ignore the bad update on `main` before that.
