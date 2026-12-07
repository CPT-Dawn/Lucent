//! The OSD: tagged Notifications with a level, shown as one compact Popup
//! apart from the Stack, and `lucent osd`, which sends them.

use std::time::Duration;

use lucent::config::Config;
use lucent::core::{CloseReason, Core, Effect, Event, Notification, OsdState, Popup, Urgency};
use lucent::draw;
use lucent::osd::{self, Change, Level, Radio, RadioState, Reading, Show, Target};

fn level(tag: &str, value: i64) -> Notification {
    Notification {
        app_name: "Lucent".into(),
        summary: "Volume".into(),
        value: Some(value),
        tag: Some(tag.into()),
        ..Default::default()
    }
}

fn state(tag: &str, summary: &str, state: OsdState) -> Notification {
    Notification {
        app_name: "Lucent".into(),
        summary: summary.into(),
        osd_state: Some(state),
        tag: Some(tag.into()),
        ..Default::default()
    }
}

fn plain(summary: &str) -> Notification {
    Notification {
        summary: summary.into(),
        ..Default::default()
    }
}

fn accepted(effects: &[Effect]) -> u32 {
    match effects.first() {
        Some(Effect::Accepted(id)) => *id,
        other => panic!("expected an id first, got {other:?}"),
    }
}

fn stack(effects: &[Effect]) -> &[Popup] {
    effects
        .iter()
        .find_map(|e| match e {
            Effect::Stack(stack) => Some(stack.as_slice()),
            _ => None,
        })
        .expect("a Stack effect")
}

#[test]
fn a_tagged_level_shows_as_the_osd_after_the_stack() {
    let mut core = Core::new();
    core.handle(Event::Notify(plain("Hello")));

    let effects = core.handle(Event::Notify(level("volume", 40)));
    let id = accepted(&effects);
    let shown = stack(&effects);

    assert_eq!(shown.len(), 2);
    assert!(!shown[0].osd);
    assert_eq!((shown[1].id, shown[1].osd), (id, true));
    assert_eq!(shown[1].progress, Some(40));
    assert!(effects.contains(&Effect::StartTimer {
        id,
        after: Duration::from_millis(1500),
    }));
}

#[test]
fn a_tagged_state_shows_as_the_osd_with_no_level() {
    let mut core = Core::new();
    core.handle(Event::Notify(plain("Hello")));

    let effects = core.handle(Event::Notify(state("caps", "Caps Lock on", OsdState::On)));
    let id = accepted(&effects);
    let shown = stack(&effects);

    assert_eq!(shown.len(), 2);
    assert!(!shown[0].osd);
    assert_eq!((shown[1].id, shown[1].osd), (id, true));
    assert_eq!(shown[1].state, Some(OsdState::On));
    assert_eq!(shown[1].progress, None);
    assert_eq!(shown[1].summary, "Caps Lock on");
    assert!(effects.contains(&Effect::StartTimer {
        id,
        after: Duration::from_millis(1500),
    }));
}

#[test]
fn an_off_state_is_faded_like_a_muted_level() {
    let shown = |n: Notification| stack(&Core::new().handle(Event::Notify(n)))[0].clone();
    let muted = shown(Notification {
        urgency: Urgency::Low,
        ..level("volume", 0)
    });

    let off = shown(state("caps", "Caps Lock off", OsdState::Off));
    let on = shown(state("caps", "Caps Lock on", OsdState::On));

    assert_eq!(off.theme, muted.theme);
    assert_ne!(on.theme, muted.theme);
}

#[test]
fn an_off_state_keeps_the_rules_its_urgency_matches_and_fades() {
    let ruled = "[[rule]]\nurgency = \"normal\"\ntheme = { summary = \"#00FF00\" }\n";
    let shown = |config: &str, n: Notification| {
        let (config, problems) = Config::parse(config);
        assert_eq!(problems, []);
        stack(&Core::with_config(config).handle(Event::Notify(n)))[0].clone()
    };

    let plain_on = shown("", state("caps", "Caps Lock on", OsdState::On));
    let on = shown(ruled, state("caps", "Caps Lock on", OsdState::On));
    let off = shown(ruled, state("caps", "Caps Lock off", OsdState::Off));

    assert_ne!(on.theme, plain_on.theme, "the Rule applies");
    assert_eq!(off.theme, on.theme.for_urgency(Urgency::Low));
}

#[test]
fn the_same_tag_updates_the_osd_in_place() {
    let mut core = Core::new();
    let id = accepted(&core.handle(Event::Notify(level("volume", 40))));

    let effects = core.handle(Event::Notify(level("volume", 45)));

    assert_eq!(accepted(&effects), id);
    assert_eq!(stack(&effects)[0].progress, Some(45));
    assert!(!effects.iter().any(|e| matches!(e, Effect::Closed { .. })));
}

#[test]
fn the_same_tag_switches_a_state_osd_in_place_and_between_forms() {
    let mut core = Core::new();
    let id = accepted(&core.handle(Event::Notify(state("caps", "Caps Lock on", OsdState::On))));

    let off = core.handle(Event::Notify(state("caps", "Caps Lock off", OsdState::Off)));
    assert_eq!(accepted(&off), id);
    assert_eq!(stack(&off)[0].state, Some(OsdState::Off));
    assert_eq!(stack(&off)[0].summary, "Caps Lock off");

    // A level under the same tag takes the same OSD over, bar and all.
    let level = core.handle(Event::Notify(level("caps", 30)));
    assert_eq!(accepted(&level), id);
    assert_eq!(
        (stack(&level)[0].state, stack(&level)[0].progress),
        (None, Some(30))
    );
    for effects in [off, level] {
        assert_eq!(stack(&effects).len(), 1);
        assert!(!effects.iter().any(|e| matches!(e, Effect::Closed { .. })));
    }
}

#[test]
fn a_different_osd_takes_the_place_of_the_one_up() {
    let mut core = Core::new();
    let volume = accepted(&core.handle(Event::Notify(level("volume", 40))));

    let effects = core.handle(Event::Notify(level("brightness", 70)));
    let brightness = accepted(&effects);

    assert_ne!(brightness, volume);
    assert_eq!(stack(&effects).len(), 1);
    assert_eq!(stack(&effects)[0].id, brightness);
    assert!(effects.contains(&Effect::Closed {
        id: volume,
        reason: CloseReason::Expired,
    }));
}

#[test]
fn osds_never_fill_the_stack_or_wait_in_the_queue() {
    let (config, _) = Config::parse("general.max_visible = 1");
    let mut core = Core::with_config(config);
    core.handle(Event::Notify(plain("Hello")));

    let effects = core.handle(Event::Notify(level("volume", 40)));

    assert_eq!(stack(&effects).len(), 2);
    assert_eq!(stack(&effects)[0].more, 0);
}

#[test]
fn a_tag_without_a_level_replaces_an_ordinary_popup_in_place() {
    let mut core = Core::new();
    let tagged = |summary: &str| Notification {
        tag: Some("sync".into()),
        ..plain(summary)
    };
    let id = accepted(&core.handle(Event::Notify(tagged("first"))));

    let effects = core.handle(Event::Notify(tagged("second")));

    assert_eq!(accepted(&effects), id);
    let shown = stack(&effects);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].summary, "second");
    assert!(!shown[0].osd);
}

#[test]
fn with_the_osd_off_a_tagged_level_is_an_ordinary_popup() {
    let (config, _) = Config::parse("osd.enabled = false");
    let mut core = Core::with_config(config);

    let effects = core.handle(Event::Notify(level("volume", 40)));

    assert!(!stack(&effects)[0].osd);
    assert!(effects.contains(&Effect::StartTimer {
        id: accepted(&effects),
        after: Duration::from_secs(5),
    }));
}

#[test]
fn with_the_osd_off_a_tagged_state_is_an_ordinary_popup() {
    let (config, _) = Config::parse("osd.enabled = false");
    let mut core = Core::with_config(config);

    let effects = core.handle(Event::Notify(state("caps", "Caps Lock on", OsdState::On)));

    let popup = &stack(&effects)[0];
    assert_eq!((popup.osd, popup.state), (false, None));
    assert_eq!(popup.summary, "Caps Lock on");
}

#[test]
fn the_osd_expires_and_lets_lucent_go_idle() {
    let mut core = Core::new();
    let id = accepted(&core.handle(Event::Notify(level("volume", 40))));

    let effects = core.handle(Event::TimerFired(id));

    assert_eq!(stack(&effects), []);
    assert!(effects.contains(&Effect::Closed {
        id,
        reason: CloseReason::Expired,
    }));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::StartIdleTimer { .. }))
    );
}

#[test]
fn the_osd_can_be_clicked_away_and_closed() {
    let mut core = Core::new();
    let id = accepted(&core.handle(Event::Notify(level("volume", 40))));
    let effects = core.handle(Event::Close(id));
    assert_eq!(stack(&effects), []);
    assert!(effects.contains(&Effect::Closed {
        id,
        reason: CloseReason::Closed,
    }));
}

#[test]
fn replacing_an_osd_by_id_with_a_plain_popup_moves_it_to_the_stack() {
    let mut core = Core::new();
    let id = accepted(&core.handle(Event::Notify(level("volume", 40))));

    let effects = core.handle(Event::Notify(Notification {
        replaces_id: id,
        ..plain("plain now")
    }));

    assert_eq!(accepted(&effects), id);
    let shown = stack(&effects);
    assert_eq!(shown.len(), 1);
    assert!(!shown[0].osd);
}

#[test]
fn the_osd_is_one_compact_row() {
    let mut core = Core::new();
    let effects = core.handle(Event::Notify(level("volume", 40)));
    let osd = &stack(&effects)[0];
    let popup = Popup {
        osd: false,
        ..osd.clone()
    };

    let compact = draw::measure(osd, None, 300);

    assert!(compact < draw::measure(&popup, None, 300));
    assert!(compact < 60, "{compact} px tall");
}

/// Paints `popup` with `icon` at its own height and counts its pixels
/// that are mostly green, red, blue and magenta.
fn colour_counts(popup: &Popup, icon: Option<&cairo::ImageSurface>) -> [usize; 4] {
    let height = draw::measure(popup, icon, 300);
    let mut target =
        cairo::ImageSurface::create(cairo::Format::ARgb32, 300, height as i32).unwrap();
    let cr = cairo::Context::new(&target).unwrap();
    draw::paint(&cr, popup, icon, 300, height, None).unwrap();
    drop(cr);
    let data = target.data().unwrap();
    let mut counts = [0; 4];
    for pixel in data.as_chunks::<4>().0 {
        let [_, r, g, b] = u32::from_ne_bytes(*pixel).to_be_bytes();
        let (hi, lo) = (|c: u8| c > 150, |c: u8| c < 60);
        for (i, hit) in [
            lo(r) && hi(g) && lo(b),
            hi(r) && lo(g) && lo(b),
            lo(r) && lo(g) && hi(b),
            hi(r) && lo(g) && hi(b),
        ]
        .into_iter()
        .enumerate()
        {
            counts[i] += usize::from(hit);
        }
    }
    counts
}

/// An opaque magenta square icon of `side` pixels.
fn magenta_icon(side: i32) -> cairo::ImageSurface {
    let icon = cairo::ImageSurface::create(cairo::Format::ARgb32, side, side).unwrap();
    let cr = cairo::Context::new(&icon).unwrap();
    cr.set_source_rgb(1.0, 0.0, 1.0);
    cr.paint().unwrap();
    drop(cr);
    icon
}

#[test]
fn the_state_osd_is_one_row_of_icon_and_words_with_no_bar() {
    let (config, problems) = Config::parse(
        "[theme]\nbackground = \"#000000\"\nsummary = \"#00FF00\"\n\
         progress_track = \"#FF0000\"\nprogress_fill = \"#0000FF\"\n",
    );
    assert_eq!(problems, []);
    let mut core = Core::with_config(config);
    let mut osd = |n| stack(&core.handle(Event::Notify(n)))[0].clone();
    let on = osd(state("caps", "Caps Lock on", OsdState::On));
    let off = osd(state("caps", "Caps Lock off", OsdState::Off));
    let volume = osd(level("volume", 40));
    let icon = magenta_icon(24);

    let [words, bar, dot, _] = colour_counts(&on, None);
    assert!(words > 0, "the summary is drawn");
    assert_eq!(bar, 0, "no bar");
    assert!(dot > 0, "with no icon, a dot stands in for one");
    let [_, _, ring, _] = colour_counts(&off, None);
    assert!(
        (1..dot).contains(&ring),
        "off shows a ring: {ring} vs {dot}"
    );
    let [words, bar, dot, icon_pixels] = colour_counts(&on, Some(&icon));
    assert!(words > 0 && icon_pixels > 0, "icon and words");
    assert_eq!((bar, dot), (0, 0), "the icon replaces the dot");
    assert!(colour_counts(&volume, None)[1] > 0, "a level has its bar");
    let compact = draw::measure(&on, Some(&icon), 300);
    assert!(compact < 60, "{compact} px tall");
}

#[test]
fn osd_show_arguments_parse() {
    let args = |a: &[&str]| a.iter().map(|s| String::from(*s)).collect::<Vec<_>>();
    let show = |label: &str, reading, icon: Option<&str>| Show {
        label: label.into(),
        reading,
        icon: icon.map(String::from),
    };
    assert_eq!(
        osd::parse_show(&args(&[
            "--label",
            "Caps Lock",
            "--state",
            "on",
            "--icon",
            "caps-lock"
        ])),
        Ok(show(
            "Caps Lock",
            Reading::State(OsdState::On),
            Some("caps-lock")
        ))
    );
    assert_eq!(
        osd::parse_show(&args(&["--state", "off", "--label", "Num Lock"])),
        Ok(show("Num Lock", Reading::State(OsdState::Off), None))
    );
    assert_eq!(
        osd::parse_show(&args(&["--label", "Volume", "--value", "65"])),
        Ok(show("Volume", Reading::Value(65), None))
    );
    // Lucent keeps at most MAX_TAG bytes of a tag. A label whose tag would
    // not fit whole is refused, so no two labels share a clipped tag.
    let room = lucent::core::MAX_TAG - "lucent-osd-".len();
    let long = |n: usize| osd::parse_show(&args(&["--label", &"x".repeat(n), "--state", "on"]));
    let fits = long(room).unwrap().tag();
    assert_eq!(lucent::core::clip_tag(&fits), fits);
    assert!(long(room + 1).is_err());

    for bad in [
        &[][..],
        &["--state", "on"],
        &["--label", "Caps Lock"],
        &["--label", "Caps Lock", "--state", "on", "--value", "5"],
        &["--label", "Caps Lock", "--state", "maybe"],
        &["--label", "", "--state", "on"],
        &["--label", "Volume", "--value", "101"],
        &["--label", "Volume", "--value", "-1"],
        &["--label", "Volume", "--value", "loud"],
        &["--label", "A", "--label", "B", "--state", "on"],
        &["--label", "Caps Lock", "--state", "on", "--icon"],
        &["--label", "Caps Lock", "--state", "on", "--colour", "red"],
        &["--label", "Caps Lock", "on"],
    ] {
        assert!(osd::parse_show(&args(bad)).is_err(), "{bad:?} parsed");
    }
}

#[test]
fn osd_show_names_its_reading_under_one_tag_per_label() {
    let show = |label: &str, reading| Show {
        label: label.into(),
        reading,
        icon: None,
    };
    let caps_on = show("Caps Lock", Reading::State(OsdState::On));
    let caps_off = show("Caps Lock", Reading::State(OsdState::Off));
    let volume = show("Volume", Reading::Value(65));

    assert_eq!(caps_on.summary(), "Caps Lock on");
    assert_eq!(caps_off.summary(), "Caps Lock off");
    assert_eq!(volume.summary(), "Volume 65%");
    assert_eq!(caps_on.tag(), "lucent-osd-caps-lock");
    assert_eq!(caps_off.tag(), "lucent-osd-caps-lock");
    // The same tag as `lucent osd volume`, so each replaces the other.
    assert_eq!(volume.tag(), "lucent-osd-volume");
}

#[test]
fn osd_arguments_parse() {
    let args = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
    assert_eq!(
        osd::parse(&args("volume up")),
        Ok((Target::Volume, Change::Up(5)))
    );
    assert_eq!(
        osd::parse(&args("volume down 10%")),
        Ok((Target::Volume, Change::Down(10)))
    );
    assert_eq!(
        osd::parse(&args("mic mute")),
        Ok((Target::Mic, Change::Mute))
    );
    assert_eq!(
        osd::parse(&args("brightness up 2")),
        Ok((Target::Brightness, Change::Up(2)))
    );
    assert_eq!(
        osd::parse(&args("brightness show")),
        Ok((Target::Brightness, Change::Show))
    );
    assert_eq!(
        osd::parse(&args("brightness toggle")),
        Ok((Target::Brightness, Change::Toggle))
    );
    assert_eq!(
        osd::parse(&args("keyboard-backlight up")),
        Ok((Target::KeyboardBacklight, Change::Up(5)))
    );
    assert_eq!(
        osd::parse(&args("keyboard-backlight down 25%")),
        Ok((Target::KeyboardBacklight, Change::Down(25)))
    );
    assert_eq!(
        osd::parse(&args("keyboard-backlight show")),
        Ok((Target::KeyboardBacklight, Change::Show))
    );
    for (radio, name) in [
        (Radio::Wifi, "wifi"),
        (Radio::Bluetooth, "bluetooth"),
        (Radio::Airplane, "airplane"),
    ] {
        for (change, word) in [
            (Change::On, "on"),
            (Change::Off, "off"),
            (Change::Toggle, "toggle"),
            (Change::Show, "show"),
        ] {
            assert_eq!(
                osd::parse(&args(&format!("{name} {word}"))),
                Ok((Target::Radio(radio), change))
            );
        }
    }
    for bad in [
        "",
        "volume",
        "brightness mute",
        "keyboard-backlight mute",
        "volume toggle",
        "mic toggle",
        "keyboard-backlight toggle",
        "brightness toggle 5",
        "keyboard-backlight up 5 6",
        "volume up 0",
        "volume up 5 6",
        "bass up",
        "wifi",
        "wifi up",
        "bluetooth down 5",
        "airplane mute",
        "wifi on 5",
        "bluetooth toggle now",
        "volume on",
        "brightness off",
    ] {
        assert!(osd::parse(&args(bad)).is_err(), "{bad:?} parsed");
    }
}

#[test]
fn wpctl_and_brightnessctl_output_is_read() {
    assert_eq!(
        osd::parse_wpctl("Volume: 0.45\n"),
        Some(Level {
            percent: 45,
            muted: false
        })
    );
    assert_eq!(
        osd::parse_wpctl("Volume: 1.00 [MUTED]\n"),
        Some(Level {
            percent: 100,
            muted: true
        })
    );
    assert_eq!(osd::parse_wpctl("nope"), None);
    assert_eq!(
        osd::parse_brightnessctl("intel_backlight,backlight,1234,45%,2700\n"),
        Some(Level {
            percent: 45,
            muted: false
        })
    );
    assert_eq!(osd::parse_brightnessctl("garbage"), None);
}

/// `rfkill -rn -o TYPE,SOFT,HARD` for these devices, one line each.
fn rfkill(devices: &[(&str, &str, &str)]) -> String {
    devices
        .iter()
        .map(|(kind, soft, hard)| format!("{kind} {soft} {hard}\n"))
        .collect()
}

#[test]
fn a_radio_is_on_while_any_of_its_devices_is_unblocked() {
    let state = |radio, devices: &[(&str, &str, &str)]| {
        osd::radio_state(radio, &osd::parse_rfkill(&rfkill(devices)).unwrap())
    };
    let laptop = [
        ("wlan", "blocked", "unblocked"),
        ("bluetooth", "unblocked", "unblocked"),
        ("bluetooth", "blocked", "unblocked"),
        ("wlan", "unblocked", "unblocked"),
    ];
    assert_eq!(state(Radio::Wifi, &laptop), Some(RadioState::On));
    assert_eq!(state(Radio::Bluetooth, &laptop), Some(RadioState::On));
    assert_eq!(state(Radio::Airplane, &laptop), Some(RadioState::Off));

    let blocked = [
        ("wlan", "blocked", "unblocked"),
        ("bluetooth", "blocked", "unblocked"),
        ("wlan", "blocked", "unblocked"),
    ];
    assert_eq!(state(Radio::Wifi, &blocked), Some(RadioState::Off));
    assert_eq!(state(Radio::Bluetooth, &blocked), Some(RadioState::Off));
    assert_eq!(state(Radio::Airplane, &blocked), Some(RadioState::On));
}

#[test]
fn a_radio_held_off_by_its_hardware_switch_says_so() {
    let state = |radio, devices: &[(&str, &str, &str)]| {
        osd::radio_state(radio, &osd::parse_rfkill(&rfkill(devices)).unwrap())
    };
    // Unblocked in software, but the switch keeps it off.
    let switched = [
        ("wlan", "unblocked", "blocked"),
        ("bluetooth", "unblocked", "unblocked"),
    ];
    assert_eq!(state(Radio::Wifi, &switched), Some(RadioState::HardwareOff));
    assert_eq!(state(Radio::Bluetooth, &switched), Some(RadioState::On));
    // Airplane mode is about software blocks; the switch doesn't make it on.
    assert_eq!(state(Radio::Airplane, &switched), Some(RadioState::Off));

    // One device lit is enough to be on, whatever the switch holds.
    let mixed = [
        ("wlan", "blocked", "blocked"),
        ("wlan", "unblocked", "unblocked"),
    ];
    assert_eq!(state(Radio::Wifi, &mixed), Some(RadioState::On));
    // Off in software and by the switch: the switch is what keeps it off.
    let both = [
        ("wlan", "blocked", "blocked"),
        ("wlan", "blocked", "unblocked"),
    ];
    assert_eq!(state(Radio::Wifi, &both), Some(RadioState::HardwareOff));
}

#[test]
fn a_radio_with_no_device_has_no_state() {
    let only_bluetooth =
        osd::parse_rfkill(&rfkill(&[("bluetooth", "unblocked", "unblocked")])).unwrap();
    assert_eq!(osd::radio_state(Radio::Wifi, &only_bluetooth), None);
    let none = osd::parse_rfkill("").unwrap();
    assert_eq!(osd::radio_state(Radio::Wifi, &none), None);
    assert_eq!(osd::radio_state(Radio::Bluetooth, &none), None);
    assert_eq!(osd::radio_state(Radio::Airplane, &none), None);
}

#[test]
fn a_radio_osd_names_its_state_and_its_switch() {
    assert_eq!(osd::radio_summary(Radio::Wifi, RadioState::On), "Wi-Fi on");
    assert_eq!(
        osd::radio_summary(Radio::Wifi, RadioState::Off),
        "Wi-Fi off"
    );
    assert_eq!(
        osd::radio_summary(Radio::Wifi, RadioState::HardwareOff),
        "Wi-Fi off (hardware switch)"
    );
    assert_eq!(
        osd::radio_summary(Radio::Bluetooth, RadioState::On),
        "Bluetooth on"
    );
    assert_eq!(
        osd::radio_summary(Radio::Bluetooth, RadioState::HardwareOff),
        "Bluetooth off (hardware switch)"
    );
    assert_eq!(
        osd::radio_summary(Radio::Airplane, RadioState::On),
        "Airplane mode on"
    );
    assert_eq!(
        osd::radio_summary(Radio::Airplane, RadioState::Off),
        "Airplane mode off"
    );
}

#[test]
fn radio_icons_follow_the_state_with_symbolic_fallbacks() {
    assert_eq!(
        osd::radio_icons(Radio::Wifi, true),
        ["network-wireless", "network-wireless-symbolic"]
    );
    assert_eq!(
        osd::radio_icons(Radio::Wifi, false),
        [
            "network-wireless-disabled",
            "network-wireless-disabled-symbolic"
        ]
    );
    assert_eq!(
        osd::radio_icons(Radio::Bluetooth, true),
        ["bluetooth-active", "bluetooth-active-symbolic"]
    );
    assert_eq!(
        osd::radio_icons(Radio::Bluetooth, false),
        ["bluetooth-disabled", "bluetooth-disabled-symbolic"]
    );
    assert_eq!(
        osd::radio_icons(Radio::Airplane, true),
        ["airplane-mode", "airplane-mode-symbolic"]
    );
    assert_eq!(
        osd::radio_icons(Radio::Airplane, false),
        ["airplane-mode-disabled", "airplane-mode-disabled-symbolic"]
    );
}

#[test]
fn unreadable_rfkill_output_is_refused() {
    for bad in [
        "wlan blocked\n",
        "wlan maybe unblocked\n",
        "TYPE SOFT HARD\n",
    ] {
        assert_eq!(osd::parse_rfkill(bad), None, "{bad:?} parsed");
    }
}

#[test]
fn every_keyboard_backlight_press_moves_at_least_one_raw_level() {
    // A keyboard backlight with raw levels 0, 1, 2 and 3.
    let levels = |step| osd::keyboard_backlight_step(3, step);

    // 5% of 3 rounds to nothing, so a press takes one raw level instead.
    assert_eq!(levels(5), 1);
    // A big step still moves by its share: 50% of 3 is 1.5 levels, so 2.
    assert_eq!(levels(50), 2);
    assert_eq!(levels(100), 3);
    // A fine-grained backlight moves by the percentage as usual.
    assert_eq!(osd::keyboard_backlight_step(255, 5), 13);
}

/// Runs `lucent osd <args>` against a fake `brightnessctl` running `body`
/// after logging its arguments; returns the calls it got and Lucent's stderr.
fn osd_with_fake_kbd_brightnessctl(args: &[&str], body: &str) -> (String, String) {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("calls");
    let fake = dir.path().join("brightnessctl");
    std::fs::write(
        &fake,
        format!("#!/bin/sh\necho \"$*\" >> '{}'\n{body}\n", log.display()),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_lucent"))
        .arg("osd")
        .args(args)
        .env("PATH", dir.path())
        .env("XDG_CONFIG_HOME", dir.path().join("config"))
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/nonexistent/lucent-test",
        )
        .output()
        .unwrap();
    (
        std::fs::read_to_string(&log).unwrap_or_default(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn keyboard_backlight_up_raises_the_keyboard_by_one_raw_level() {
    let (calls, _) = osd_with_fake_kbd_brightnessctl(
        &["keyboard-backlight", "up"],
        "echo 'tpacpi::kbd_backlight,leds,1,33%,3'",
    );

    // Relative, so a press that overlaps another one still counts: an
    // absolute `set 2` worked out from a stale read would lose a step.
    assert!(
        calls
            .lines()
            .any(|l| l.contains("--device=*::kbd_backlight") && l.ends_with("set 1+")),
        "{calls}"
    );
    assert!(!calls.contains("--class=backlight"), "{calls}");
}

#[test]
fn keyboard_backlight_down_turns_it_off_with_no_config() {
    let (calls, _) = osd_with_fake_kbd_brightnessctl(
        &["keyboard-backlight", "down"],
        "echo 'tpacpi::kbd_backlight,leds,1,33%,3'",
    );

    // brightnessctl stops a relative change at raw 0, which is off.
    assert!(calls.lines().any(|l| l.ends_with("set 1-")), "{calls}");
    assert!(!calls.contains("--min-value"), "{calls}");
}

#[test]
fn a_missing_keyboard_backlight_is_reported_plainly() {
    let (_, stderr) = osd_with_fake_kbd_brightnessctl(
        &["keyboard-backlight", "up"],
        "echo \"Device '*::kbd_backlight' not found.\" >&2; exit 1",
    );

    assert!(stderr.contains("no keyboard backlight found"), "{stderr}");
}

#[test]
fn the_keyboard_backlight_osd_names_its_level_and_off() {
    let at = |percent, muted| Level { percent, muted };
    let kbd = Target::KeyboardBacklight;

    assert_eq!(osd::summary(kbd, at(50, false)), "Keyboard backlight 50%");
    assert_eq!(osd::summary(kbd, at(0, true)), "Keyboard backlight off");
    assert_eq!(
        osd::icons(kbd, at(50, false))[..2],
        ["keyboard-brightness", "keyboard-brightness-symbolic"]
    );
    // Themes without a keyboard icon fall back to the brightness ones.
    assert!(osd::icons(kbd, at(50, false)).contains(&"display-brightness"));
}

/// What `lucent osd <args>` did against a fake `rfkill`.
struct RfkillRun {
    /// The arguments of each call it got, one line each.
    calls: String,
    /// Lucent's stderr, with debug output on, which names the OSD it sent.
    stderr: String,
}

impl RfkillRun {
    /// The calls that changed a block, such as `block wlan`.
    fn changes(&self) -> Vec<&str> {
        self.calls
            .lines()
            .filter(|c| c.starts_with("block") || c.starts_with("unblock"))
            .collect()
    }

    fn showed(&self, summary: &str) -> bool {
        self.stderr.contains(&format!("{summary:?}"))
    }
}

/// Runs `lucent osd <args>` against a fake `rfkill` with `devices`
/// (type, soft, hard). Its `block` and `unblock` change their soft blocks
/// unless `stubborn`, so what Lucent reads back is what it did.
fn osd_with_fake_rfkill(
    args: &[&str],
    devices: &[(&str, &str, &str)],
    stubborn: bool,
) -> RfkillRun {
    let fake = FakeRfkill::new(devices, stubborn, false);
    let out = fake.osd(args).output().unwrap();
    RfkillRun {
        calls: fake.calls(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

/// A fake `rfkill` that keeps its devices' state in a file, so a `block`
/// sticks (unless `stubborn`), and logs each call. With `slow`, every
/// reading takes a moment, long enough for an overlapping toggle to read too.
struct FakeRfkill {
    dir: tempfile::TempDir,
    slow: bool,
}

impl FakeRfkill {
    fn new(devices: &[(&str, &str, &str)], stubborn: bool, slow: bool) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("calls");
        let state = dir.path().join("state");
        std::fs::write(&state, rfkill(devices)).unwrap();
        // Shell builtins only, but for `sleep` when slow.
        let change = if stubborn {
            String::new()
        } else {
            format!(
                r#"block|unblock)
    if [ "$1" = block ]; then soft=blocked; else soft=unblocked; fi
    while read -r kind s h; do
      if [ "$2" = all ] || [ "$2" = "$kind" ]; then s=$soft; fi
      echo "$kind $s $h"
    done < '{state}' > '{state}.new'
    while read -r line; do echo "$line"; done < '{state}.new' > '{state}'
    ;;
  "#,
                state = state.display()
            )
        };
        let pause = if slow { "sleep 0.5; " } else { "" };
        std::fs::write(
            dir.path().join("rfkill"),
            format!(
                "#!/bin/sh
echo \"$*\" >> '{log}'
case \"$1\" in
  {change}block|unblock) ;;
  *) {pause}while read -r line; do echo \"$line\"; done < '{state}' ;;
esac
",
                log = log.display(),
                state = state.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(
            dir.path().join("rfkill"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        Self { dir, slow }
    }

    /// `lucent osd <args>`, ready to run against this fake, with debug
    /// output on (it names the OSD sent) and `$XDG_RUNTIME_DIR` its own.
    fn osd(&self, args: &[&str]) -> std::process::Command {
        let path = if self.slow {
            format!("{}:/usr/bin:/bin", self.dir.path().display())
        } else {
            self.dir.path().display().to_string()
        };
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_lucent"));
        command
            .arg("osd")
            .args(args)
            .env("PATH", path)
            .env("LUCENT_LOG", "debug")
            .env("XDG_CONFIG_HOME", self.dir.path().join("config"))
            .env("XDG_RUNTIME_DIR", self.dir.path().join("runtime"))
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                "unix:path=/nonexistent/lucent-test",
            );
        command
    }

    /// The arguments of each call `rfkill` got, one line each.
    fn calls(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("calls")).unwrap_or_default()
    }

    /// The devices' state now, as `rfkill -rn -o TYPE,SOFT,HARD` reads it.
    fn state(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("state")).unwrap()
    }
}

const WIFI_ON: (&str, &str, &str) = ("wlan", "unblocked", "unblocked");
const WIFI_OFF: (&str, &str, &str) = ("wlan", "blocked", "unblocked");
const WIFI_SWITCHED_OFF: (&str, &str, &str) = ("wlan", "unblocked", "blocked");
const BT_ON: (&str, &str, &str) = ("bluetooth", "unblocked", "unblocked");
const BT_OFF: (&str, &str, &str) = ("bluetooth", "blocked", "unblocked");

#[test]
fn wifi_toggle_blocks_every_wifi_device_while_any_is_on() {
    let run = osd_with_fake_rfkill(&["wifi", "toggle"], &[WIFI_OFF, WIFI_ON, BT_ON], false);
    assert_eq!(run.changes(), ["block wlan"]);
    assert!(run.showed("Wi-Fi off"), "{}", run.stderr);
}

#[test]
fn wifi_toggle_unblocks_every_wifi_device_when_all_are_off() {
    let run = osd_with_fake_rfkill(&["wifi", "toggle"], &[WIFI_OFF, WIFI_OFF, BT_ON], false);
    assert_eq!(run.changes(), ["unblock wlan"]);
    assert!(run.showed("Wi-Fi on"), "{}", run.stderr);
}

#[test]
fn bluetooth_on_and_off_switch_only_bluetooth() {
    let on = osd_with_fake_rfkill(&["bluetooth", "on"], &[WIFI_ON, BT_OFF], false);
    assert_eq!(on.changes(), ["unblock bluetooth"]);
    assert!(on.showed("Bluetooth on"), "{}", on.stderr);

    let off = osd_with_fake_rfkill(&["bluetooth", "off"], &[WIFI_ON, BT_ON], false);
    assert_eq!(off.changes(), ["block bluetooth"]);
    assert!(off.showed("Bluetooth off"), "{}", off.stderr);
}

#[test]
fn airplane_mode_blocks_and_unblocks_every_radio() {
    let on = osd_with_fake_rfkill(&["airplane", "toggle"], &[WIFI_ON, BT_OFF], false);
    assert_eq!(on.changes(), ["block all"]);
    assert!(on.showed("Airplane mode on"), "{}", on.stderr);

    let off = osd_with_fake_rfkill(&["airplane", "toggle"], &[WIFI_OFF, BT_OFF], false);
    assert_eq!(off.changes(), ["unblock all"]);
    assert!(off.showed("Airplane mode off"), "{}", off.stderr);

    let on = osd_with_fake_rfkill(&["airplane", "on"], &[WIFI_OFF, BT_ON], false);
    assert_eq!(on.changes(), ["block all"]);
    let off = osd_with_fake_rfkill(&["airplane", "off"], &[WIFI_OFF, BT_ON], false);
    assert_eq!(off.changes(), ["unblock all"]);
}

#[test]
fn overlapping_radio_toggles_take_turns() {
    let fake = FakeRfkill::new(&[WIFI_ON, BT_ON], false, true);

    let first = fake.osd(&["wifi", "toggle"]).spawn().unwrap();
    let second = fake.osd(&["wifi", "toggle"]).spawn().unwrap();
    for child in [first, second] {
        child.wait_with_output().unwrap();
    }

    // Off, then back on: never off twice.
    let calls = fake.calls();
    assert_eq!(calls.matches("unblock wlan").count(), 1, "{calls}");
    assert_eq!(fake.state(), rfkill(&[WIFI_ON, BT_ON]), "{calls}");
}

#[test]
fn radio_show_changes_nothing() {
    for radio in ["wifi", "bluetooth", "airplane"] {
        let run = osd_with_fake_rfkill(&[radio, "show"], &[WIFI_ON, BT_OFF], false);
        assert_eq!(run.changes(), Vec::<&str>::new(), "{radio}");
    }
    let run = osd_with_fake_rfkill(&["bluetooth", "show"], &[WIFI_ON, BT_OFF], false);
    assert!(run.showed("Bluetooth off"), "{}", run.stderr);
}

#[test]
fn a_radio_shows_the_state_read_back_not_the_one_asked_for() {
    let run = osd_with_fake_rfkill(&["wifi", "on"], &[WIFI_OFF], true);
    assert_eq!(run.changes(), ["unblock wlan"]);
    assert!(run.showed("Wi-Fi off"), "{}", run.stderr);
    assert!(!run.showed("Wi-Fi on"), "{}", run.stderr);
}

#[test]
fn a_hardware_switch_is_shown_and_turning_on_against_it_fails() {
    for change in ["on", "toggle"] {
        let run = osd_with_fake_rfkill(&["wifi", change], &[WIFI_SWITCHED_OFF, BT_ON], false);
        assert!(run.showed("Wi-Fi off (hardware switch)"), "{}", run.stderr);
        assert!(
            run.stderr
                .contains("error: Wi-Fi is held off by a hardware switch"),
            "{change}: {}",
            run.stderr
        );
    }
    // A toggle that leaves the radio held off by its switch fails too, even
    // from on: one device lit, another switched off.
    let run = osd_with_fake_rfkill(&["wifi", "toggle"], &[WIFI_ON, WIFI_SWITCHED_OFF], false);
    assert_eq!(run.changes(), ["block wlan"]);
    assert!(run.showed("Wi-Fi off (hardware switch)"), "{}", run.stderr);
    assert!(
        run.stderr
            .contains("error: Wi-Fi is held off by a hardware switch"),
        "{}",
        run.stderr
    );
    // Off or shown, it is what was asked for: no error of its own.
    for change in ["off", "show"] {
        let run = osd_with_fake_rfkill(&["wifi", change], &[WIFI_SWITCHED_OFF, BT_ON], false);
        assert!(run.showed("Wi-Fi off (hardware switch)"), "{}", run.stderr);
        assert!(!run.stderr.contains("held off"), "{change}: {}", run.stderr);
    }
}

#[test]
fn a_radio_with_no_device_fails_plainly_with_no_osd() {
    let run = osd_with_fake_rfkill(&["bluetooth", "toggle"], &[WIFI_ON], false);
    assert_eq!(run.changes(), Vec::<&str>::new());
    assert!(
        run.stderr.contains("error: no Bluetooth device found"),
        "{}",
        run.stderr
    );
    assert!(
        !run.showed("Bluetooth on") && !run.showed("Bluetooth off"),
        "{}",
        run.stderr
    );

    let run = osd_with_fake_rfkill(&["airplane", "on"], &[], false);
    assert_eq!(run.changes(), Vec::<&str>::new());
    assert!(
        run.stderr.contains("error: no radio found"),
        "{}",
        run.stderr
    );
}

#[test]
fn a_missing_rfkill_names_its_package() {
    let dir = tempfile::tempdir().unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_lucent"))
        .args(["osd", "wifi", "show"])
        .env("PATH", dir.path())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(
        stderr.contains("rfkill is not installed; install util-linux"),
        "{stderr}"
    );
}

#[test]
fn osd_help_lists_every_target() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_lucent"))
        .args(["osd", "--help"])
        .output()
        .unwrap();
    let help = String::from_utf8_lossy(&out.stdout);

    assert!(out.status.success(), "{out:?}");
    assert!(
        help.contains("lucent osd keyboard-backlight <up|down>"),
        "{help}"
    );
    assert!(help.contains("lucent osd brightness <up|down>"), "{help}");
    assert!(help.contains("lucent osd brightness toggle"), "{help}");
    assert!(
        help.contains("lucent osd <wifi|bluetooth|airplane> <on|off|toggle|show>"),
        "{help}"
    );
    assert!(
        help.contains("lucent osd show --label LABEL (--state on|off | --value N) [--icon NAME]"),
        "{help}"
    );
}

#[test]
fn volume_icons_follow_the_level() {
    let at = |percent, muted| osd::icons(Target::Volume, Level { percent, muted })[0];
    assert_eq!(at(50, true), "audio-volume-muted");
    assert_eq!(at(0, false), "audio-volume-muted");
    assert_eq!(at(20, false), "audio-volume-low");
    assert_eq!(at(50, false), "audio-volume-medium");
    assert_eq!(at(90, false), "audio-volume-high");
}

/// Runs `lucent osd <args>` against a fake `wpctl` whose `get-volume` prints
/// `volume`, `wpctl_stderr` going to stderr; returns the calls it got and
/// Lucent's stderr. The bus is unreachable, so nothing is shown.
fn osd_with_fake_wpctl(args: &[&str], volume: &str, wpctl_stderr: &str) -> (String, String) {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("calls");
    let fake = dir.path().join("wpctl");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\n[ \"$1\" = get-volume ] && printf '%s' '{volume}'\nprintf '%s' '{wpctl_stderr}' >&2\nexit 0\n",
            log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_lucent"))
        .arg("osd")
        .args(args)
        .env("PATH", dir.path())
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/nonexistent/lucent-test",
        )
        .output()
        .unwrap();
    (
        std::fs::read_to_string(&log).unwrap_or_default(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn volume_up_never_lowers_a_volume_already_above_100_percent() {
    let (calls, _) = osd_with_fake_wpctl(&["volume", "up"], "Volume: 1.50\n", "");

    // `-l 1.0` would have clamped 150% down to 100%.
    assert!(
        !calls.contains("-l 1.0 "),
        "volume up at 150% was limited to 100%: {calls}"
    );
}

#[test]
fn volume_up_still_stops_at_100_percent() {
    let (calls, _) = osd_with_fake_wpctl(&["volume", "up"], "Volume: 0.98\n", "");

    assert!(
        calls.contains("set-volume -l 1.0 @DEFAULT_AUDIO_SINK@ 5%+"),
        "{calls}"
    );
}

#[test]
fn a_missing_audio_device_is_reported_with_wpctl_s_reason() {
    let (_, stderr) = osd_with_fake_wpctl(&["mic", "show"], "", "Node 99 not found");

    assert!(stderr.contains("wpctl: Node 99 not found"), "{stderr}");
}

/// Runs `lucent osd <args>` against a fake `brightnessctl` at raw `raw` of
/// 19200, with `config` as the user's config; returns the calls it got.
fn osd_with_fake_brightnessctl(args: &[&str], raw: u32, config: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("calls");
    let fake = dir.path().join("brightnessctl");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\necho 'intel_backlight,backlight,{raw},0%,19200'\n",
            log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let home = dir.path().join("config");
    std::fs::create_dir_all(home.join("lucent")).unwrap();
    std::fs::write(home.join("lucent").join("config.toml"), config).unwrap();
    std::process::Command::new(env!("CARGO_BIN_EXE_lucent"))
        .arg("osd")
        .args(args)
        .env("PATH", dir.path())
        .env("XDG_CONFIG_HOME", &home)
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/nonexistent/lucent-test",
        )
        .output()
        .unwrap();
    std::fs::read_to_string(&log).unwrap_or_default()
}

const OFF: &str = "osd.allow_zero_brightness = true";

/// A fake backlight `device` behind a fake `brightnessctl`: it keeps its
/// raw level (of 19200) in a file, so a `set` sticks, and logs each call.
/// Toggles run with `$XDG_RUNTIME_DIR` at `runtime()`.
struct FakeBacklight {
    dir: tempfile::TempDir,
}

impl FakeBacklight {
    /// With `slow`, every reading takes a moment, long enough for an
    /// overlapping toggle to read too.
    fn new(device: &str, raw: u32, slow: bool) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        std::fs::write(path.join("raw"), raw.to_string()).unwrap();
        let pause = if slow { "sleep 0.5" } else { ":" };
        std::fs::write(
            path.join("brightnessctl"),
            format!(
                "#!/bin/sh\n\
                 cd '{}'\n\
                 echo \"$*\" >> calls\n\
                 for a; do last=$a; done\n\
                 case \"$*\" in *' set '*) echo \"$last\" > raw ;; *) {pause} ;; esac\n\
                 read now < raw\n\
                 echo \"{device},backlight,$now,0%,19200\"\n",
                path.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(
            path.join("brightnessctl"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        std::fs::create_dir_all(path.join("runtime").join("lucent")).unwrap();
        Self { dir }
    }

    fn runtime(&self) -> std::path::PathBuf {
        self.dir.path().join("runtime")
    }

    /// `lucent osd brightness toggle`, ready to run against this backlight.
    fn toggle(&self) -> std::process::Command {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_lucent"));
        command
            .args(["osd", "brightness", "toggle"])
            // The fake first; `sleep` from the system.
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.dir.path().display()),
            )
            .env("XDG_CONFIG_HOME", self.dir.path().join("config"))
            .env("XDG_RUNTIME_DIR", self.runtime())
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                "unix:path=/nonexistent/lucent-test",
            );
        command
    }

    /// The arguments of each call `brightnessctl` got, one line each.
    fn calls(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("calls")).unwrap_or_default()
    }

    /// The raw level the backlight is at now.
    fn raw(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("raw"))
            .unwrap()
            .trim()
            .to_owned()
    }

    /// The saved levels in `$XDG_RUNTIME_DIR/lucent/`, by file name.
    fn saved(&self) -> std::collections::BTreeMap<String, String> {
        std::fs::read_dir(self.runtime().join("lucent"))
            .unwrap()
            .filter_map(|entry| {
                let path = entry.unwrap().path();
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                let text = std::fs::read_to_string(&path).ok()?;
                name.starts_with("brightness-")
                    .then(|| (name, text.trim().to_owned()))
            })
            .collect()
    }
}

/// Runs `lucent osd brightness toggle` against a fake backlight `device`
/// at raw `raw` of 19200, with `saved` the files a toggle left in
/// `$XDG_RUNTIME_DIR/lucent/` before; returns the calls it got and those
/// files after.
fn toggle_with_fake_brightnessctl(
    device: &str,
    raw: u32,
    saved: &[(&str, &str)],
) -> (String, std::collections::BTreeMap<String, String>) {
    let backlight = FakeBacklight::new(device, raw, false);
    for (name, text) in saved {
        std::fs::write(backlight.runtime().join("lucent").join(name), text).unwrap();
    }
    backlight.toggle().output().unwrap();
    (backlight.calls(), backlight.saved())
}

#[test]
fn brightness_toggle_turns_a_lit_display_off_and_saves_its_level() {
    let (calls, saved) = toggle_with_fake_brightnessctl("intel_backlight", 9000, &[]);

    assert!(calls.lines().any(|l| l.ends_with("set 0")), "{calls}");
    assert_eq!(
        saved.get("brightness-intel_backlight").map(String::as_str),
        Some("9000")
    );
}

#[test]
fn saving_one_backlight_s_level_leaves_every_other_device_s_alone() {
    for (device, other) in [
        ("panel", "panel.tmp"),
        ("dell.bl", "dell"),
        ("dell.bl", "dell.tmp"),
    ] {
        let other = format!("brightness-{other}");
        let (_, saved) = toggle_with_fake_brightnessctl(device, 9000, &[(other.as_str(), "4000")]);

        assert_eq!(
            saved
                .get(&format!("brightness-{device}"))
                .map(String::as_str),
            Some("9000"),
            "{saved:?}"
        );
        assert_eq!(
            saved.get(&other).map(String::as_str),
            Some("4000"),
            "{saved:?}"
        );
    }
}

#[test]
fn brightness_toggle_turns_an_off_display_back_on_at_its_saved_level() {
    let (calls, _) = toggle_with_fake_brightnessctl(
        "intel_backlight",
        0,
        &[("brightness-intel_backlight", "9000")],
    );

    assert!(calls.lines().any(|l| l.ends_with("set 9000")), "{calls}");
}

#[test]
fn brightness_toggle_turns_an_off_display_on_at_the_dimmest_level_with_nothing_saved() {
    let (calls, _) = toggle_with_fake_brightnessctl("intel_backlight", 0, &[]);

    assert!(calls.lines().any(|l| l.ends_with("set 1")), "{calls}");
}

#[test]
fn brightness_toggle_ignores_a_saved_level_above_the_backlight_s_max() {
    let (calls, _) = toggle_with_fake_brightnessctl(
        "intel_backlight",
        0,
        &[("brightness-intel_backlight", "19201")],
    );

    assert!(calls.lines().any(|l| l.ends_with("set 1")), "{calls}");
    assert!(!calls.contains("set 19201"), "{calls}");
}

#[test]
fn brightness_toggle_leaves_the_display_on_when_its_level_cannot_be_saved() {
    let backlight = FakeBacklight::new("intel_backlight", 9000, false);
    // A directory where the saved level goes: the save fails.
    std::fs::create_dir(
        backlight
            .runtime()
            .join("lucent")
            .join("brightness-intel_backlight"),
    )
    .unwrap();

    let out = backlight.toggle().output().unwrap();

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(
        !backlight.calls().contains(" set "),
        "{}",
        backlight.calls()
    );
    assert_eq!(backlight.raw(), "9000");
    assert!(
        stderr.contains("could not save the display's level"),
        "{stderr}"
    );
}

#[test]
fn brightness_toggle_leaves_the_display_on_with_no_runtime_dir() {
    let backlight = FakeBacklight::new("intel_backlight", 9000, false);

    let out = backlight
        .toggle()
        .env_remove("XDG_RUNTIME_DIR")
        .output()
        .unwrap();

    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(
        !backlight.calls().contains(" set "),
        "{}",
        backlight.calls()
    );
    assert!(stderr.contains("XDG_RUNTIME_DIR"), "{stderr}");
}

#[test]
fn brightness_toggle_with_no_runtime_dir_still_wakes_an_off_display() {
    let backlight = FakeBacklight::new("intel_backlight", 0, false);

    backlight
        .toggle()
        .env_remove("XDG_RUNTIME_DIR")
        .output()
        .unwrap();

    assert_eq!(backlight.raw(), "1", "{}", backlight.calls());
}

#[test]
fn overlapping_brightness_toggles_take_turns() {
    let backlight = FakeBacklight::new("intel_backlight", 9000, true);

    let first = backlight.toggle().spawn().unwrap();
    let second = backlight.toggle().spawn().unwrap();
    for child in [first, second] {
        child.wait_with_output().unwrap();
    }

    // Off, then back on at the level it had: never off twice.
    let calls = backlight.calls();
    assert_eq!(calls.matches(" set 0").count(), 1, "{calls}");
    assert_eq!(backlight.raw(), "9000", "{calls}");
}

#[test]
fn brightness_down_stops_at_the_dimmest_lit_level_by_default() {
    let calls = osd_with_fake_brightnessctl(&["brightness", "down"], 1, "");

    assert!(calls.contains("--min-value=1 set 5%-"), "{calls}");
    assert!(!calls.contains("set 0"), "{calls}");
}

#[test]
fn brightness_down_from_the_dimmest_level_turns_the_backlight_off_when_allowed() {
    let calls = osd_with_fake_brightnessctl(&["brightness", "down"], 1, OFF);

    assert!(calls.lines().any(|l| l.ends_with("set 0")), "{calls}");
}

#[test]
fn brightness_down_above_the_dimmest_level_still_stops_there_when_allowed() {
    let calls = osd_with_fake_brightnessctl(&["brightness", "down"], 900, OFF);

    assert!(calls.contains("--min-value=1 set 5%-"), "{calls}");
    assert!(!calls.lines().any(|l| l.ends_with("set 0")), "{calls}");
}

#[test]
fn brightness_up_from_off_comes_back_at_the_dimmest_lit_level_when_allowed() {
    let calls = osd_with_fake_brightnessctl(&["brightness", "up"], 0, OFF);

    assert!(calls.lines().any(|l| l.ends_with("set 1")), "{calls}");
    assert!(!calls.contains("5%+"), "{calls}");
}

#[test]
fn brightness_up_from_off_comes_back_at_the_dimmest_lit_level_by_default() {
    // A toggle reaches off whatever the config says, and `up` wakes it the
    // same way either way.
    let calls = osd_with_fake_brightnessctl(&["brightness", "up"], 0, "");

    assert!(calls.lines().any(|l| l.ends_with("set 1")), "{calls}");
    assert!(!calls.contains("5%+"), "{calls}");
}

#[test]
fn a_backlight_at_zero_reads_as_off() {
    assert_eq!(
        osd::parse_brightnessctl("intel_backlight,backlight,0,0%,19200\n"),
        Some(Level {
            percent: 0,
            muted: true
        })
    );
    assert_eq!(
        osd::parse_brightnessctl("intel_backlight,backlight,1,0%,19200\n"),
        Some(Level {
            percent: 0,
            muted: false
        })
    );
}

#[test]
fn turning_a_popup_into_the_osd_lets_the_queue_move_up() {
    let (config, _) = Config::parse("general.max_visible = 1");
    let mut core = Core::with_config(config);
    core.handle(Event::Notify(Notification {
        tag: Some("volume".into()),
        ..plain("tagged")
    }));
    core.handle(Event::Notify(plain("waiting")));

    let effects = core.handle(Event::Notify(level("volume", 50)));

    let shown = stack(&effects);
    assert!(
        shown.iter().any(|p| p.summary == "waiting" && !p.osd),
        "the queued Popup stayed hidden: {shown:?}"
    );
}

#[test]
fn a_tag_names_the_newest_notification_that_took_it() {
    // A sender-chosen replaces_id can hand a live Tag to a second id; the
    // next tagged Notification must replace that newest one, every time.
    for _ in 0..32 {
        let mut core = Core::new();
        core.handle(Event::Notify(Notification {
            tag: Some("t".into()),
            ..plain("first")
        }));
        let newest = accepted(&core.handle(Event::Notify(Notification {
            replaces_id: 99,
            tag: Some("t".into()),
            ..plain("second")
        })));

        let effects = core.handle(Event::Notify(Notification {
            tag: Some("t".into()),
            ..plain("third")
        }));

        assert_eq!(accepted(&effects), newest);
    }
}
