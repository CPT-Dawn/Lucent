//! `lucent osd`: changes a level (volume, microphone, brightness, keyboard
//! backlight) and shows
//! it as the OSD, in place of a separate OSD daemon such as SwayOSD.
//!
//! The levels are changed through the tools that own them, `wpctl`
//! (WirePlumber) and `brightnessctl`, and shown by sending an ordinary
//! tagged Notification with a `value` hint, which Lucent shows as the OSD
//! (ADR-0004). D-Bus starts Lucent for it if it is not running. Any other
//! daemon that honours the tag shows it as a replacing Notification.
//!
//! The radios (Wi-Fi, Bluetooth, airplane mode) are switched through
//! `rfkill` and shown as the state OSD.
//!
//! `lucent osd show` changes nothing: it shows a state (with Lucent's
//! `x-lucent-osd-state` hint) or a level a script hands over.

use std::process::Command;
use std::time::Duration;

use dbus::arg::{PropMap, RefArg, Variant};
use dbus::blocking::Connection;

use crate::config::Config;
use crate::core::{MAX_TAG, OsdState};
use crate::icon::Icons;

pub const USAGE: &str = "\
usage: lucent osd <volume|mic> <up|down> [STEP]
       lucent osd <volume|mic> <mute|show>
       lucent osd brightness <up|down> [STEP]
       lucent osd brightness show
       lucent osd brightness toggle
       lucent osd keyboard-backlight <up|down> [STEP]
       lucent osd keyboard-backlight show
       lucent osd <wifi|bluetooth|airplane> <on|off|toggle|show>
       lucent osd show --label LABEL (--state on|off | --value N) [--icon NAME]

STEP is a percentage, 5 by default; the keyboard backlight moves at least
one of its levels a press. Volume needs wpctl (WirePlumber), brightness
and the keyboard backlight need brightnessctl, and the radios rfkill
(util-linux). Airplane mode is on when every radio is soft-blocked.

`show` changes nothing: it shows LABEL on or off, or at N percent, as a
compositor binding or script hands it over (\"Caps Lock on\").";

/// The level an OSD command acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// The default audio output.
    Volume,
    /// The default audio input.
    Mic,
    /// The display backlight.
    Brightness,
    /// The keyboard backlight, which may have only a few raw levels.
    KeyboardBacklight,
    /// A radio, switched on or off through rfkill rather than levelled.
    Radio(Radio),
}

/// A radio `lucent osd` switches through `rfkill`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Radio {
    /// Every `wlan` device.
    Wifi,
    /// Every `bluetooth` device.
    Bluetooth,
    /// Every radio at once: on when all of them are soft-blocked.
    Airplane,
}

/// What to do to the level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Up(u32),
    Down(u32),
    /// Toggle mute; audio only.
    Mute,
    /// Leave it, just show it.
    Show,
    /// Turn the display off, or back on at its saved level; or switch a
    /// radio the other way.
    Toggle,
    /// Switch a radio on; radios only.
    On,
    /// Switch a radio off; radios only.
    Off,
}

/// A level, read back after the change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    /// In percent; volume can go above 100 when boosted elsewhere.
    pub percent: u32,
    pub muted: bool,
}

/// What `lucent osd show` shows: a state or a level a script hands over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Show {
    /// The name shown, such as "Caps Lock"; it also names the OSD's tag.
    pub label: String,
    pub reading: Reading,
    /// An icon name or path; `None` picks one for the reading.
    pub icon: Option<String>,
}

impl Show {
    /// The OSD's summary line: "Caps Lock on", "Volume 65%".
    pub fn summary(&self) -> String {
        let label = &self.label;
        match self.reading {
            Reading::State(OsdState::On) => format!("{label} on"),
            Reading::State(OsdState::Off) => format!("{label} off"),
            Reading::Value(value) => format!("{label} {value}%"),
        }
    }

    /// The synchronous tag, one per label: `lucent-osd-caps-lock`.
    pub fn tag(&self) -> String {
        format!("lucent-osd-{}", self.label.to_lowercase().replace(' ', "-"))
    }
}

/// What a shown OSD reads: on or off, or a level in percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    State(OsdState),
    Value(u32),
}

/// Parses the arguments after `osd show`: `--label`, exactly one of
/// `--state` and `--value`, and maybe `--icon`, in any order.
pub fn parse_show(args: &[String]) -> Result<Show, String> {
    let (mut label, mut reading, mut icon) = (None, None, None);
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("`{flag}` needs a value"));
        let (slot, parsed) = match flag.as_str() {
            "--label" => {
                let text = value()?;
                if text.trim().is_empty() {
                    return Err("the label is empty".into());
                }
                (&mut label, text.clone())
            }
            "--icon" => (&mut icon, value()?.clone()),
            "--state" | "--value" => {
                let text = value()?;
                let read = match flag.as_str() {
                    "--state" => match text.as_str() {
                        "on" => Reading::State(OsdState::On),
                        "off" => Reading::State(OsdState::Off),
                        _ => return Err(format!("state `{text}` is not on or off")),
                    },
                    _ => Reading::Value(
                        text.trim_end_matches('%')
                            .parse::<u32>()
                            .ok()
                            .filter(|v| *v <= 100)
                            .ok_or_else(|| {
                                format!("value `{text}` is not a percentage from 0 to 100")
                            })?,
                    ),
                };
                if reading.replace(read).is_some() {
                    return Err("give one of --state and --value, once".into());
                }
                continue;
            }
            other => return Err(format!("unexpected `{other}`")),
        };
        if slot.replace(parsed).is_some() {
            return Err(format!("`{flag}` is given twice"));
        }
    }
    let show = Show {
        label: label.ok_or("--label is required")?,
        reading: reading.ok_or("--state or --value is required")?,
        icon,
    };
    // Lucent clips a longer tag, and two labels could then share one.
    if show.tag().len() > MAX_TAG {
        return Err(format!(
            "the label is too long: its tag, lucent-osd-<label>, must fit in {MAX_TAG} bytes"
        ));
    }
    Ok(show)
}

const NO_KEYBOARD_BACKLIGHT: &str = "no keyboard backlight found";

/// The default step, in percent.
const STEP: u32 = 5;

/// Parses the arguments after `osd`.
pub fn parse(args: &[String]) -> Result<(Target, Change), String> {
    let target = match args.first().map(String::as_str) {
        Some("volume") => Target::Volume,
        Some("mic" | "microphone") => Target::Mic,
        Some("brightness") => Target::Brightness,
        Some("keyboard-backlight") => Target::KeyboardBacklight,
        Some("wifi") => Target::Radio(Radio::Wifi),
        Some("bluetooth") => Target::Radio(Radio::Bluetooth),
        Some("airplane") => Target::Radio(Radio::Airplane),
        Some(other) => return Err(format!("unknown OSD `{other}`")),
        None => return Err("which OSD?".into()),
    };
    let step = || match args.get(2) {
        None => Ok(STEP),
        Some(s) => s
            .trim_end_matches('%')
            .parse::<u32>()
            .ok()
            .filter(|s| (1..=100).contains(s))
            .ok_or_else(|| format!("step `{s}` is not a percentage from 1 to 100")),
    };
    let radio = matches!(target, Target::Radio(_));
    let change = match args.get(1).map(String::as_str) {
        Some("on") if radio => Change::On,
        Some("off") if radio => Change::Off,
        Some("toggle") if radio => Change::Toggle,
        Some("show") => Change::Show,
        Some(other) if radio => return Err(format!("unknown change `{other}`")),
        None if radio => return Err("on, off, toggle or show?".into()),
        Some("up" | "raise") => Change::Up(step()?),
        Some("down" | "lower") => Change::Down(step()?),
        Some("mute") if matches!(target, Target::Volume | Target::Mic) => Change::Mute,
        Some("toggle") if target == Target::Brightness => Change::Toggle,
        Some(other) => return Err(format!("unknown change `{other}`")),
        None => return Err("up, down, mute or show?".into()),
    };
    let extra = match change {
        Change::Up(_) | Change::Down(_) => 3,
        Change::Mute | Change::Show | Change::Toggle | Change::On | Change::Off => 2,
    };
    if args.len() > extra {
        return Err(format!("unexpected `{}`", args[extra]));
    }
    Ok((target, change))
}

/// Runs `lucent osd ...`: changes the level, then shows it; or, for
/// `lucent osd show`, shows what the script hands over.
pub fn run(args: &[String]) -> Result<(), String> {
    if matches!(args.first().map(String::as_str), Some("--help" | "-h")) {
        // A reader that stops early (`| head`) is not a failure.
        let _ = std::io::Write::write_all(&mut std::io::stdout(), format!("{USAGE}\n").as_bytes());
        return Ok(());
    }
    let usage = |e| format!("{e}\n{USAGE}");
    if args.first().map(String::as_str) == Some("show") {
        return show_reading(&parse_show(&args[1..]).map_err(usage)?);
    }
    let (target, change) = parse(args).map_err(usage)?;
    let config = crate::config::path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map_or_else(Config::default, |text| Config::parse(&text).0);
    if let Target::Radio(radio) = target {
        return switch_radio(radio, change, &config);
    }
    let level = apply(target, change, &config)?;
    show(target, level, &config)
}

/// Changes the level through the tool that owns it and reads it back.
fn apply(target: Target, change: Change, config: &Config) -> Result<Level, String> {
    match target {
        Target::Volume | Target::Mic => {
            let node = if target == Target::Volume {
                "@DEFAULT_AUDIO_SINK@"
            } else {
                "@DEFAULT_AUDIO_SOURCE@"
            };
            match change {
                // Raising never goes past 100%, as volume keys usually don't,
                // but never pulls down a level boosted past it elsewhere:
                // `-l` caps the result, not the step.
                Change::Up(step) => {
                    let now = volume(node)?.percent;
                    let limit = if now > 100 {
                        format!("{:.2}", f64::from(now) / 100.0)
                    } else {
                        "1.0".to_owned()
                    };
                    wpctl(&["set-volume", "-l", &limit, node, &format!("{step}%+")])?;
                }
                Change::Down(step) => wpctl(&["set-volume", node, &format!("{step}%-")])?,
                Change::Mute => wpctl(&["set-mute", node, "toggle"])?,
                Change::Show | Change::Toggle | Change::On | Change::Off => {}
            };
            volume(node)
        }
        Target::Brightness => {
            let brightnessctl = || {
                let mut command = Command::new("brightnessctl");
                command.args(["-m", "--class=backlight"]);
                command
            };
            if change == Change::Toggle {
                return toggle_brightness(brightnessctl);
            }
            // Off is one step past the dimmest lit level, never reached
            // from higher up in one go, so it takes a deliberate press.
            // And from off (allowed here, or a toggle), `up` always comes back
            // at the dimmest lit level, never a full step up.
            let raw = if matches!(change, Change::Up(_))
                || (config.osd.allow_zero_brightness && matches!(change, Change::Down(_)))
            {
                let (out, err) = output(&mut brightnessctl(), "brightnessctl")?;
                Some(raw_brightness(&out).ok_or_else(|| unreadable("brightnessctl", &out, &err))?)
            } else {
                None
            };
            let mut command = brightnessctl();
            match (change, raw) {
                (Change::Down(_), Some(0 | 1)) => command.args(["set", "0"]),
                (Change::Up(_), Some(0)) => command.args(["set", "1"]),
                // Otherwise never all the way to off, which would blank the screen.
                (Change::Down(step), _) => {
                    command.args(["--min-value=1", "set", &format!("{step}%-")])
                }
                (Change::Up(step), _) => command.args(["set", &format!("{step}%+")]),
                (Change::Show | Change::Mute | Change::Toggle | Change::On | Change::Off, _) => {
                    &mut command
                }
            };
            let (out, err) = output(&mut command, "brightnessctl")?;
            parse_brightnessctl(&out).ok_or_else(|| unreadable("brightnessctl", &out, &err))
        }
        Target::KeyboardBacklight => {
            let brightnessctl = |args: &[&str]| {
                let mut command = Command::new("brightnessctl");
                command.args(["--device=*::kbd_backlight", "-m"]).args(args);
                let (out, err) = output(&mut command, "brightnessctl").map_err(|e| {
                    if e.starts_with("brightnessctl failed") && e.contains("not found") {
                        NO_KEYBOARD_BACKLIGHT.to_owned()
                    } else {
                        e
                    }
                })?;
                if out.trim().is_empty() && !err.trim().is_empty() {
                    return Err(NO_KEYBOARD_BACKLIGHT.to_owned());
                }
                Ok((out, err))
            };
            let (out, err) = brightnessctl(&[])?;
            let level = parse_brightnessctl(&out);
            if !matches!(change, Change::Up(_) | Change::Down(_)) {
                return level.ok_or_else(|| unreadable("brightnessctl", &out, &err));
            }
            let max = raw_max(&out).ok_or_else(|| unreadable("brightnessctl", &out, &err))?;
            // Relative, so presses that overlap each still move a level;
            // brightnessctl stops it at 0 (off, normal for a keyboard) and max.
            let set = match change {
                Change::Up(step) => format!("{}+", keyboard_backlight_step(max, step)),
                Change::Down(step) => format!("{}-", keyboard_backlight_step(max, step)),
                _ => unreachable!("returned above"),
            };
            let (out, err) = brightnessctl(&["set", &set])?;
            parse_brightnessctl(&out).ok_or_else(|| unreadable("brightnessctl", &out, &err))
        }
        Target::Radio(_) => Err("a radio is switched, not levelled".into()),
    }
}

/// Turns a lit display off, saving its raw level, or one at raw 0 back on
/// at the saved level (the dimmest lit level when none fits). Whatever
/// `allow_zero_brightness` says: a toggle is an explicit request. A level
/// that can't be saved leaves the display on and fails the command, since
/// the next toggle could not bring it back.
fn toggle_brightness(brightnessctl: impl Fn() -> Command) -> Result<Level, String> {
    let store = runtime_store();
    // Held until the toggle is done: overlapping toggles read, decide and
    // set in turn, so two quick presses never both see a lit display and
    // both turn it off. With no store there is nothing to save, so a lit
    // display stays on below and the only change left (waking at the
    // dimmest lit level) is the same whichever press goes first.
    let _lock = store
        .as_deref()
        .map(|store| lock_toggles(store, "brightness"))
        .transpose()?;
    let (out, err) = output(&mut brightnessctl(), "brightnessctl")?;
    let bad = || unreadable("brightnessctl", &out, &err);
    let device = out
        .lines()
        .next()
        .and_then(|l| l.split(',').next())
        .ok_or_else(bad)?;
    let raw = raw_brightness(&out).ok_or_else(bad)?;
    let max = raw_max(&out).ok_or_else(bad)?;
    let saved = store
        .as_deref()
        .and_then(|store| saved_brightness_path(store, device));
    let set = if raw > 0 {
        let cannot = |why: &dyn std::fmt::Display| {
            format!("could not save the display's level, so it stays on: {why}")
        };
        let path = saved.as_deref().ok_or_else(|| match &store {
            None => cannot(&"XDG_RUNTIME_DIR is not set"),
            Some(_) => cannot(&format!("{device:?} is not a file name")),
        })?;
        crate::ids::save_number(path, raw)
            .map_err(|e| cannot(&format!("{}: {e}", path.display())))?;
        0
    } else {
        saved
            .as_deref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| text.trim().parse::<u32>().ok())
            .filter(|level| (1..=max).contains(level))
            .unwrap_or(1)
    };
    let mut command = brightnessctl();
    command
        .arg(format!("--device={device}"))
        .args(["set", &set.to_string()]);
    let (out, err) = output(&mut command, "brightnessctl")?;
    parse_brightnessctl(&out).ok_or_else(|| unreadable("brightnessctl", &out, &err))
}

/// Where toggles keep their locks and the displays' lit levels:
/// `$XDG_RUNTIME_DIR/lucent/`, so per user and gone after a reboot. `None`
/// without that directory.
fn runtime_store() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty())?;
    Some(std::path::PathBuf::from(dir).join("lucent"))
}

/// Where a toggle saves `device`'s lit level in `store`. `None` for a
/// device name that is not a plain file name.
fn saved_brightness_path(store: &std::path::Path, device: &str) -> Option<std::path::PathBuf> {
    if device.is_empty() || device.contains(['/', '\0']) {
        return None;
    }
    Some(store.join(format!("brightness-{device}")))
}

/// Takes the lock every toggle of `what` holds, `<what>.lock` in `store`
/// (no device's `brightness-<device>`), waiting for one that holds it; it
/// goes when the file is dropped.
fn lock_toggles(store: &std::path::Path, what: &str) -> Result<std::fs::File, String> {
    let path = store.join(format!("{what}.lock"));
    std::fs::create_dir_all(store)
        .and_then(|()| {
            std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)
        })
        .and_then(|file| file.lock().map(|()| file))
        .map_err(|e| format!("could not lock {}: {e}", path.display()))
}

/// The volume of `node`, read back from `wpctl get-volume`.
fn volume(node: &str) -> Result<Level, String> {
    let (out, err) = output(Command::new("wpctl").args(["get-volume", node]), "wpctl")?;
    parse_wpctl(&out).ok_or_else(|| unreadable("wpctl", &out, &err))
}

/// Why `name`'s output could not be read. A missing device leaves stdout
/// empty but still exits 0, with the reason on stderr.
fn unreadable(name: &str, out: &str, err: &str) -> String {
    match (out.trim(), err.trim()) {
        ("", "") => format!("{name} printed nothing"),
        ("", err) => format!("{name}: {err}"),
        (out, _) => format!("could not read {name}'s `{out}`"),
    }
}

fn wpctl(args: &[&str]) -> Result<(), String> {
    output(Command::new("wpctl").args(args), "wpctl").map(drop)
}

/// Runs `command`, returning its stdout and stderr, or why it failed.
fn output(command: &mut Command, name: &str) -> Result<(String, String), String> {
    let out = command.output().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!(
            "{name} is not installed; install {}",
            match name {
                "wpctl" => "wireplumber",
                "rfkill" => "util-linux",
                _ => "brightnessctl",
            }
        ),
        _ => format!("could not run {name}: {e}"),
    })?;
    if !out.status.success() {
        return Err(format!(
            "{name} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok((
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

/// Reads `wpctl get-volume`, as `Volume: 0.45` or `Volume: 0.45 [MUTED]`.
pub fn parse_wpctl(out: &str) -> Option<Level> {
    let rest = out.trim().strip_prefix("Volume:")?.trim();
    let mut words = rest.split_whitespace();
    let volume: f64 = words.next()?.parse().ok()?;
    let muted = words.any(|w| w == "[MUTED]");
    Some(Level {
        percent: (volume * 100.0).round().max(0.0) as u32,
        muted,
    })
}

/// Reads `brightnessctl -m`, as `device,class,current,percent%,max`; with
/// several devices, the first line. A backlight at raw 0 is off, shown as
/// muted.
pub fn parse_brightnessctl(out: &str) -> Option<Level> {
    let percent = out.lines().next()?.split(',').nth(3)?;
    Some(Level {
        percent: percent.strip_suffix('%')?.parse().ok()?,
        muted: raw_brightness(out)? == 0,
    })
}

/// How many raw levels one press of `step` percent moves a keyboard
/// backlight with `max` levels. Keyboards often have only 2-4, so a step
/// that rounds to nothing still moves one.
pub fn keyboard_backlight_step(max: u32, step: u32) -> u32 {
    let share = (u64::from(step) * u64::from(max) + 50) / 100;
    u32::try_from(share).unwrap_or(u32::MAX).max(1)
}

/// The raw `max` value from `brightnessctl -m`.
fn raw_max(out: &str) -> Option<u32> {
    out.lines().next()?.split(',').nth(4)?.trim().parse().ok()
}

/// The raw `current` value from `brightnessctl -m`.
fn raw_brightness(out: &str) -> Option<u32> {
    out.lines().next()?.split(',').nth(2)?.parse().ok()
}

/// The icon names for `level` of `target`, best first. Icon themes name
/// these differently, so the first one the user's theme has is sent.
pub fn icons(target: Target, level: Level) -> &'static [&'static str] {
    match target {
        Target::Volume if level.muted || level.percent == 0 => {
            &["audio-volume-muted", "audio-volume-muted-symbolic"]
        }
        Target::Volume if level.percent < 34 => &["audio-volume-low", "audio-volume-low-symbolic"],
        Target::Volume if level.percent < 67 => {
            &["audio-volume-medium", "audio-volume-medium-symbolic"]
        }
        Target::Volume => &["audio-volume-high", "audio-volume-high-symbolic"],
        Target::Mic if level.muted => &[
            "microphone-sensitivity-muted",
            "microphone-sensitivity-muted-symbolic",
            "microphone-disabled-symbolic",
        ],
        Target::Mic => &[
            "microphone-sensitivity-high",
            "microphone-sensitivity-high-symbolic",
            "audio-input-microphone",
            "audio-input-microphone-symbolic",
        ],
        Target::KeyboardBacklight => &[
            "keyboard-brightness",
            "keyboard-brightness-symbolic",
            "display-brightness",
            "display-brightness-symbolic",
            "brightness-high",
            "video-display-brightness",
            "brightness-high-symbolic",
        ],
        Target::Brightness => &[
            "display-brightness",
            "display-brightness-symbolic",
            "brightness-high",
            "video-display-brightness",
            "brightness-high-symbolic",
        ],
        Target::Radio(radio) => radio_icons(radio, !level.muted),
    }
}

/// One rfkill device: its type (`wlan`, `bluetooth`, ...) and whether
/// software and a hardware switch block it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RfkillDevice {
    pub kind: String,
    pub soft_blocked: bool,
    pub hard_blocked: bool,
}

/// Whether a radio is on, read from rfkill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioState {
    On,
    Off,
    /// Off, and a hardware switch holds it off: software can't turn it on.
    HardwareOff,
}

/// Reads `rfkill -rn -o TYPE,SOFT,HARD`, one `wlan blocked unblocked`
/// line per device; `None` for a line in any other shape.
pub fn parse_rfkill(out: &str) -> Option<Vec<RfkillDevice>> {
    let blocked = |word: &str| match word {
        "blocked" => Some(true),
        "unblocked" => Some(false),
        _ => None,
    };
    out.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut words = line.split_whitespace();
            let device = RfkillDevice {
                kind: words.next()?.to_owned(),
                soft_blocked: blocked(words.next()?)?,
                hard_blocked: blocked(words.next()?)?,
            };
            words.next().is_none().then_some(device)
        })
        .collect()
}

/// Switches `radio` through rfkill as `change` asks, then shows the state
/// read back. Fails with no OSD when the radio has no device, and after
/// showing it when `on` or `toggle` leaves it held off by a hardware switch.
fn switch_radio(radio: Radio, change: Change, config: &Config) -> Result<(), String> {
    let (name, tag) = name_and_tag(Target::Radio(radio));
    let read = || {
        let (out, err) = output(
            Command::new("rfkill").args(["-rn", "-o", "TYPE,SOFT,HARD"]),
            "rfkill",
        )?;
        let devices = parse_rfkill(&out).ok_or_else(|| unreadable("rfkill", &out, &err))?;
        radio_state(radio, &devices).ok_or_else(|| match radio {
            Radio::Airplane => "no radio found".to_owned(),
            _ => format!("no {name} device found"),
        })
    };
    // Overlapping toggles read and switch in turn, as the display's do
    // (`toggle_brightness`), so two quick presses never both switch the
    // same way; with no runtime directory there is no lock to take, as
    // docs/osd.md says. One lock for every radio: airplane mode switches
    // them all.
    let _lock = match (change, runtime_store()) {
        (Change::Toggle, Some(store)) => Some(lock_toggles(&store, "radio")?),
        _ => None,
    };
    let before = read()?;
    let wanted = match change {
        Change::On => Some(true),
        Change::Off => Some(false),
        Change::Toggle => Some(before != RadioState::On),
        _ => None,
    };
    if let Some(on) = wanted {
        // Airplane mode is on when every radio is soft-blocked.
        let block = on == (radio == Radio::Airplane);
        let verb = if block { "block" } else { "unblock" };
        output(
            Command::new("rfkill").args([verb, rfkill_type(radio)]),
            "rfkill",
        )?;
    }
    let state = read()?;
    let on = state == RadioState::On;
    let shown = send(
        tag,
        (
            crate::dbus::OSD_STATE_HINT,
            Box::new(if on { "on" } else { "off" }.to_owned()),
        ),
        icon(radio_icons(radio, on), config),
        &radio_summary(radio, state),
        !on,
    );
    // `on` and `toggle` fail whenever they leave the switch holding it off,
    // whichever way the toggle went: a script can tell it didn't come on.
    if matches!(change, Change::On | Change::Toggle) && state == RadioState::HardwareOff {
        let held = format!("{name} is held off by a hardware switch");
        return Err(match shown {
            Ok(()) => held,
            Err(e) => format!("{held}; {e}"),
        });
    }
    shown
}

/// The rfkill type `radio` switches, as `rfkill block` takes it.
fn rfkill_type(radio: Radio) -> &'static str {
    match radio {
        Radio::Wifi => "wlan",
        Radio::Bluetooth => "bluetooth",
        Radio::Airplane => "all",
    }
}

/// Whether `radio` is on among `devices`; `None` when it has no device.
/// Wi-Fi or Bluetooth is on while any of its devices is unblocked, and
/// held off by its switch when none is and a switch blocks one. Airplane
/// mode is on when every radio is soft-blocked.
pub fn radio_state(radio: Radio, devices: &[RfkillDevice]) -> Option<RadioState> {
    let kind = rfkill_type(radio);
    let mine: Vec<_> = devices
        .iter()
        .filter(|d| radio == Radio::Airplane || d.kind == kind)
        .collect();
    if mine.is_empty() {
        return None;
    }
    Some(if radio == Radio::Airplane {
        if mine.iter().all(|d| d.soft_blocked) {
            RadioState::On
        } else {
            RadioState::Off
        }
    } else if mine.iter().any(|d| !d.soft_blocked && !d.hard_blocked) {
        RadioState::On
    } else if mine.iter().any(|d| d.hard_blocked) {
        RadioState::HardwareOff
    } else {
        RadioState::Off
    })
}

/// The icon names for `radio` switched on or off, best first.
pub fn radio_icons(radio: Radio, on: bool) -> &'static [&'static str] {
    match (radio, on) {
        (Radio::Wifi, true) => &["network-wireless", "network-wireless-symbolic"],
        (Radio::Wifi, false) => &[
            "network-wireless-disabled",
            "network-wireless-disabled-symbolic",
        ],
        (Radio::Bluetooth, true) => &["bluetooth-active", "bluetooth-active-symbolic"],
        (Radio::Bluetooth, false) => &["bluetooth-disabled", "bluetooth-disabled-symbolic"],
        (Radio::Airplane, true) => &["airplane-mode", "airplane-mode-symbolic"],
        (Radio::Airplane, false) => &["airplane-mode-disabled", "airplane-mode-disabled-symbolic"],
    }
}

/// The OSD's summary line for `radio` in `state`: "Wi-Fi on",
/// "Wi-Fi off (hardware switch)".
pub fn radio_summary(radio: Radio, state: RadioState) -> String {
    let (name, _) = name_and_tag(Target::Radio(radio));
    match state {
        RadioState::On => format!("{name} on"),
        RadioState::Off => format!("{name} off"),
        RadioState::HardwareOff => format!("{name} off (hardware switch)"),
    }
}

/// The first of `names` the configured icon theme has, else the first.
fn icon(names: &[&'static str], config: &Config) -> &'static str {
    let theme = config.theme();
    let icons = Icons::new(theme.icon_size, &theme.icon_theme);
    names
        .iter()
        .find(|name| icons.has(name))
        .unwrap_or(&names[0])
}

/// The OSD's name and synchronous tag for `target`.
fn name_and_tag(target: Target) -> (&'static str, &'static str) {
    match target {
        Target::Volume => ("Volume", "lucent-osd-volume"),
        Target::Mic => ("Microphone", "lucent-osd-mic"),
        Target::Brightness => ("Brightness", "lucent-osd-brightness"),
        Target::KeyboardBacklight => ("Keyboard backlight", "lucent-osd-keyboard-backlight"),
        // As `lucent osd show --label` would name them, so each replaces the other.
        Target::Radio(Radio::Wifi) => ("Wi-Fi", "lucent-osd-wi-fi"),
        Target::Radio(Radio::Bluetooth) => ("Bluetooth", "lucent-osd-bluetooth"),
        Target::Radio(Radio::Airplane) => ("Airplane mode", "lucent-osd-airplane-mode"),
    }
}

/// The OSD's summary line for `level` of `target`.
pub fn summary(target: Target, level: Level) -> String {
    let (name, _) = name_and_tag(target);
    match target {
        Target::Brightness if level.muted => "Display off".to_owned(),
        Target::KeyboardBacklight if level.muted => format!("{name} off"),
        _ if level.muted => format!("{name} muted"),
        _ => format!("{name} {}%", level.percent),
    }
}

/// Sends the OSD Notification for `level`.
fn show(target: Target, level: Level, config: &Config) -> Result<(), String> {
    let (_, tag) = name_and_tag(target);
    let value = i32::try_from(level.percent).unwrap_or(i32::MAX);
    send(
        tag,
        ("value", Box::new(value)),
        icon(icons(target, level), config),
        &summary(target, level),
        // Muted levels fade, as low-urgency Popups do.
        level.muted,
    )
}

/// Sends the OSD Notification for `lucent osd show`.
fn show_reading(show: &Show) -> Result<(), String> {
    let reading: (&str, Box<dyn RefArg>) = match show.reading {
        Reading::State(state) => (
            crate::dbus::OSD_STATE_HINT,
            Box::new(
                match state {
                    OsdState::On => "on",
                    OsdState::Off => "off",
                }
                .to_owned(),
            ),
        ),
        Reading::Value(value) => ("value", Box::new(i32::try_from(value).unwrap_or(i32::MAX))),
    };
    // With none, Lucent marks a state with a dot; a level has its bar.
    let icon = show.icon.as_deref().unwrap_or("");
    let off = show.reading == Reading::State(OsdState::Off);
    send(&show.tag(), reading, icon, &show.summary(), off)
}

/// Sends an OSD Notification under `tag` with its `reading` hint, faded
/// as a low-urgency Popup if `faded`.
fn send(
    tag: &str,
    (key, reading): (&str, Box<dyn RefArg>),
    icon: &str,
    summary: &str,
    faded: bool,
) -> Result<(), String> {
    let mut hints = PropMap::new();
    hints.insert(
        "x-canonical-private-synchronous".into(),
        Variant(Box::new(tag.to_owned())),
    );
    hints.insert(key.into(), Variant(reading));
    let urgency: u8 = if faded { 0 } else { 1 };
    hints.insert("urgency".into(), Variant(Box::new(urgency)));
    crate::debug!("showing {summary:?} as the OSD {tag}");

    let conn = Connection::new_session().map_err(|e| format!("no session bus: {e}"))?;
    let proxy = conn.with_proxy(
        crate::dbus::NAME,
        "/org/freedesktop/Notifications",
        // Long enough for D-Bus to start Lucent first.
        Duration::from_secs(10),
    );
    let (_id,): (u32,) = proxy
        .method_call(
            crate::dbus::NAME,
            "Notify",
            (
                "Lucent",
                0u32,
                icon,
                summary,
                "",
                Vec::<String>::new(),
                hints,
                -1i32,
            ),
        )
        .map_err(|e| format!("could not show the OSD: {e}"))?;
    Ok(())
}
