# Changelog

What changed in each release of Lucent. Each version links to its GitHub release, which has the full notes.

## Unreleased

## [2.2.2] - 2027-01-01

A maintenance release with updated dependencies. Nothing to change in your config.

### Changed

- Updated dependencies: indirect ones only.

## [2.2.1] - 2026-12-29

A maintenance release with updated dependencies. Nothing to change in your config.

### Changed

- SVG icons are drawn with resvg 0.51, up from 0.49. (#63)
- Release tarballs carry a build provenance attestation, which `gh attestation verify` checks.

## [2.2.0] - 2026-12-07

More laptop keys for the OSD: keyboard backlight, Wi-Fi, Bluetooth, airplane mode, a display-off toggle, and an on/off OSD your own scripts can drive (Caps Lock, Num Lock and the like). Nothing to change in your config.

### Added

- `[osd] allow_zero_brightness` lets `lucent osd brightness down` turn the display backlight off, one step past the dimmest lit level. (#49)
- `lucent osd keyboard-backlight up|down|show` shows the keyboard backlight as the OSD; each press moves at least one of its levels, and `down` reaches off. (#54)
- `lucent osd show --label L (--state on|off | --value N) [--icon NAME]` shows what a script or compositor binding hands over, such as Caps Lock, with ready-made Caps and Num Lock bindings in [docs/osd.md](docs/osd.md). `--state` brings a new state OSD: icon and "Caps Lock on", no bar, faded when off; `notify-send` users ask for it with the `x-lucent-osd-state` hint. (#52)
- `lucent osd brightness toggle` turns the display off and back on at the level it had, with or without `allow_zero_brightness`. It leaves the display on and fails when it can't save that level, and overlapping presses take turns through a lock in `$XDG_RUNTIME_DIR`, as radio toggles do. (#55)
- `lucent osd wifi|bluetooth|airplane on|off|toggle|show` switches the radios through `rfkill` and shows the state OSD ("Wi-Fi on", "Airplane mode off"), saying so when a hardware switch holds a radio off; [docs/osd.md](docs/osd.md) has `XF86WLAN`, `XF86Bluetooth` and `XF86RFKill` bindings. (#53)

### Changed

- `lucent osd brightness up` from a backlight at raw 0 always comes back at the dimmest lit level, as it did with `allow_zero_brightness`, now that `toggle` can turn the display off without it. (#55)
- The README is a short landing page now; the reference lives in [docs/](docs/README.md).

## [2.1.1] - 2026-11-09

A bug-fix release from a full audit of the daemon. Nothing to change in your config.

### Fixed

- An SVG icon can no longer freeze or exhaust the daemon: files an SVG references are ignored. (#39)
- `&#X41;` no longer breaks a Popup's body. (#40)
- `file://localhost/...` image URIs work, and a `?query` or `#fragment` is no longer read as part of the filename. (#41)
- `lucent osd volume up` no longer lowers a volume boosted past 100%. (#42)
- `lucent osd` says why when an audio device is missing. (#43)
- The Queue moves up when a Popup becomes the OSD. (#44)
- Tag replacement is deterministic. (#45)
- A broken stderr no longer aborts Lucent, and `lucent --default-config | head` exits cleanly. (#46)
- `busctl introspect`, `Peer.Ping` and untyped `gdbus call` work against Lucent. (#47)

## [2.1.0] - 2026-11-04

### Added

- The OSD: volume, microphone and brightness as one compact bar apart from your notifications, configured in `[osd]`, with the layer namespace `lucent-osd`.
- `lucent osd volume|mic|brightness up|down|mute|show`, through `wpctl` and `brightnessctl`.
- Synchronous Tags: `x-canonical-private-synchronous` and `x-dunst-stack-tag` replace the live Notification with the same Tag.

### Upgrading

- Widen a Hyprland or niri layer rule matching `^lucent$` to `^lucent(-osd)?$`.

## [2.0.1] - 2026-10-30

Lucent 2, a ground-up rewrite. The `v2.0.0` tag points at an earlier build that was never released.

### Added

- Idle exit: Lucent exits a few seconds after the last Popup closes, and D-Bus starts it for the next Notification.
- One thread, Pango and Cairo straight onto Wayland, no toolkit and no async runtime.
- The Midnight Bloom, `light` and `opaque` Presets, Theme overrides and Rules.
- Blur requested through `ext-background-effect-v1`, and text drawn at fractional scales.
- Icons (SVG included), images, markup, progress bars, Action buttons, a Stack with a Queue, and in-place replacement.
- Clicking a Popup brings its app to the front (`xdg-activation`).

### Changed

- v1 configs must be rewritten: v1 keys are logged as unknown and ignored.
- The D-Bus service file is now `dev.cptdawn.Lucent.service`; delete a hand-installed `org.freedesktop.Notifications.service`.

## [1.1.0] - 2026-04-01

### Added

- Blur support.

## [1.0.2] - 2026-03-22

### Added

- Automated AUR releases.

## [1.0.1] - 2026-03-02

## [1.0.0] - 2026-03-02

First release.

[2.2.2]: https://github.com/CPT-Dawn/Lucent/releases/tag/v2.2.2
[2.2.1]: https://github.com/CPT-Dawn/Lucent/releases/tag/v2.2.1
[2.2.0]: https://github.com/CPT-Dawn/Lucent/releases/tag/v2.2.0
[2.1.1]: https://github.com/CPT-Dawn/Lucent/releases/tag/v2.1.1
[2.1.0]: https://github.com/CPT-Dawn/Lucent/releases/tag/v2.1.0
[2.0.1]: https://github.com/CPT-Dawn/Lucent/releases/tag/v2.0.1
[1.1.0]: https://github.com/CPT-Dawn/Lucent/releases/tag/v1.1.0
[1.0.2]: https://github.com/CPT-Dawn/Lucent/releases/tag/v1.0.2
[1.0.1]: https://github.com/CPT-Dawn/Lucent/releases/tag/v1.0.1
[1.0.0]: https://github.com/CPT-Dawn/Lucent/releases/tag/v1.0.0
