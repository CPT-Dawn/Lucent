//! Seam 1: the Notification core. Events in, effects out; no Wayland or D-Bus.

use std::time::Duration;

use lucent::config::Config;
use lucent::core::{Button, CloseReason, Core, Effect, Event, Notification, Popup};
use lucent::image::Image;
use lucent::theme::Theme;

/// A core whose Stack holds at most `max_visible` Popups, set as a user would.
fn showing_at_most(max_visible: usize) -> Core {
    let (config, problems) = Config::parse(&format!("general.max_visible = {max_visible}"));
    assert_eq!(problems, []);
    Core::with_config(config)
}

fn hello() -> Notification {
    Notification {
        app_name: "notify-send".into(),
        summary: "Hello".into(),
        body: "World".into(),
        ..Default::default()
    }
}

#[test]
fn notify_shows_a_popup_that_expires_after_the_default_timeout() {
    let mut core = Core::new();

    let effects = core.handle(Event::Notify(hello()));
    let id = match effects.first() {
        Some(Effect::Accepted(id)) => *id,
        other => panic!("Notify must be answered with an id first, got {other:?}"),
    };
    assert_eq!(
        effects[1..],
        [
            Effect::Stack(vec![Popup {
                id,
                app_name: "notify-send".into(),
                summary: "Hello".into(),
                body: "World".into(),
                image: None,
                actions: vec![],
                more: 0,
                body_lines: 4,
                timeout: Some(Duration::from_secs(5)),
                progress: None,
                theme: Theme::default(),
                osd: false,
                state: None,
            }]),
            Effect::StartTimer {
                id,
                after: Duration::from_secs(5),
            },
        ]
    );

    assert_eq!(
        core.handle(Event::TimerFired(id)),
        [
            Effect::Stack(vec![]),
            Effect::Closed {
                id,
                reason: CloseReason::Expired,
            },
            Effect::StartIdleTimer {
                after: Duration::from_secs(5),
            },
        ]
    );
}

#[test]
fn the_configured_timeout_decides_when_a_popup_expires() {
    let (config, _) = Config::parse("general.timeout = 1500");
    let mut core = Core::with_config(config);

    let effects = core.handle(Event::Notify(hello()));

    assert!(
        effects.iter().any(|e| matches!(
            e,
            Effect::StartTimer { after, .. } if *after == Duration::from_millis(1500)
        )),
        "{effects:?}"
    );
}

fn titled(summary: &str) -> Notification {
    Notification {
        summary: summary.into(),
        ..hello()
    }
}

/// Feeds a Notify and returns the id it was accepted under.
fn notify(core: &mut Core, n: Notification) -> u32 {
    match core.handle(Event::Notify(n)).first() {
        Some(Effect::Accepted(id)) => *id,
        other => panic!("Notify must be answered with an id first, got {other:?}"),
    }
}

/// The last Stack in `effects`, as each Popup's summary and "+N more" count.
fn last_stack(effects: &[Effect]) -> Vec<(String, usize)> {
    effects
        .iter()
        .rev()
        .find_map(|e| match e {
            Effect::Stack(popups) => {
                Some(popups.iter().map(|p| (p.summary.clone(), p.more)).collect())
            }
            _ => None,
        })
        .expect("effects should include a Stack")
}

fn stack(entries: &[(&str, usize)]) -> Vec<(String, usize)> {
    entries.iter().map(|(s, n)| (s.to_string(), *n)).collect()
}

#[test]
fn the_newest_popup_sits_closest_to_the_anchor() {
    let mut core = Core::new();
    notify(&mut core, titled("first"));
    let effects = core.handle(Event::Notify(titled("second")));

    assert_eq!(last_stack(&effects), stack(&[("second", 0), ("first", 0)]));
}

fn starts_a_timer(effects: &[Effect]) -> bool {
    effects
        .iter()
        .any(|e| matches!(e, Effect::StartTimer { .. }))
}

#[test]
fn notifications_beyond_the_cap_wait_in_the_queue_behind_a_more_hint() {
    let mut core = showing_at_most(2);
    notify(&mut core, titled("a"));
    notify(&mut core, titled("b"));
    notify(&mut core, titled("c"));
    let effects = core.handle(Event::Notify(titled("d")));

    assert_eq!(last_stack(&effects), stack(&[("b", 0), ("a", 2)]));
    assert!(
        !starts_a_timer(&effects),
        "a queued Notification's timeout starts only once it is shown: {effects:?}"
    );
}

#[test]
fn the_queue_drains_oldest_first_as_popups_expire() {
    let mut core = showing_at_most(2);
    let a = notify(&mut core, titled("a"));
    let b = notify(&mut core, titled("b"));
    let c = notify(&mut core, titled("c"));
    notify(&mut core, titled("d"));

    let effects = core.handle(Event::TimerFired(a));
    assert_eq!(last_stack(&effects), stack(&[("c", 0), ("b", 1)]));
    assert!(effects.contains(&Effect::StartTimer {
        id: c,
        after: Duration::from_secs(5),
    }));

    let effects = core.handle(Event::TimerFired(b));
    assert_eq!(last_stack(&effects), stack(&[("d", 0), ("c", 0)]));
}

fn replacing(id: u32, summary: &str) -> Notification {
    Notification {
        replaces_id: id,
        ..titled(summary)
    }
}

#[test]
fn a_replacement_updates_its_popup_in_place_and_restarts_its_timeout() {
    let mut core = Core::new();
    let volume = notify(&mut core, titled("volume 40%"));
    notify(&mut core, titled("other"));

    let effects = core.handle(Event::Notify(replacing(volume, "volume 45%")));

    assert_eq!(effects.first(), Some(&Effect::Accepted(volume)));
    assert_eq!(
        last_stack(&effects),
        stack(&[("other", 0), ("volume 45%", 0)])
    );
    assert!(effects.contains(&Effect::StartTimer {
        id: volume,
        after: Duration::from_secs(5),
    }));
}

#[test]
fn a_replaces_id_that_matches_nothing_is_shown_under_that_id() {
    let mut core = Core::new();
    let gone = notify(&mut core, titled("gone"));
    core.handle(Event::TimerFired(gone));
    let live = notify(&mut core, titled("live"));

    let back = notify(&mut core, replacing(gone, "back"));
    let stranger = notify(&mut core, replacing(4242, "stranger"));
    let effects = core.handle(Event::Notify(replacing(4242, "stranger again")));

    assert_eq!(
        (back, stranger),
        (gone, 4242),
        "the spec returns replaces_id"
    );
    assert_eq!(effects.first(), Some(&Effect::Accepted(4242)));
    assert_eq!(
        last_stack(&effects),
        stack(&[("stranger again", 0), ("back", 0), ("live", 0)])
    );
    assert_ne!(live, gone);
}

#[test]
fn fresh_ids_skip_one_a_sender_chose() {
    let mut core = Core::new();
    let chosen = notify(&mut core, replacing(2, "chosen"));
    let first = notify(&mut core, titled("first"));
    let second = notify(&mut core, titled("second"));

    assert_eq!((chosen, first, second), (2, 1, 3));
}

#[test]
fn a_replacement_for_a_queued_notification_updates_it_where_it_waits() {
    let mut core = showing_at_most(1);
    let shown = notify(&mut core, titled("shown"));
    let waiting = notify(&mut core, titled("download 10%"));

    let effects = core.handle(Event::Notify(replacing(waiting, "download 90%")));
    assert_eq!(effects.first(), Some(&Effect::Accepted(waiting)));
    assert!(!starts_a_timer(&effects));

    let effects = core.handle(Event::TimerFired(shown));
    assert_eq!(last_stack(&effects), stack(&[("download 90%", 0)]));
}

fn closed(id: u32, reason: CloseReason) -> Effect {
    Effect::Closed { id, reason }
}

#[test]
fn closing_a_popup_cancels_its_timeout_and_makes_room_for_the_queue() {
    let mut core = showing_at_most(1);
    let shown = notify(&mut core, titled("shown"));
    let waiting = notify(&mut core, titled("waiting"));

    let effects = core.handle(Event::Close(shown));

    assert_eq!(last_stack(&effects), stack(&[("waiting", 0)]));
    assert!(effects.contains(&Effect::CancelTimer(shown)));
    assert!(effects.contains(&Effect::StartTimer {
        id: waiting,
        after: Duration::from_secs(5),
    }));
    let closes: Vec<_> = effects
        .iter()
        .filter(|e| matches!(e, Effect::Closed { .. }))
        .collect();
    assert_eq!(closes, [&closed(shown, CloseReason::Closed)]);
}

#[test]
fn closing_a_queued_notification_shrinks_the_more_hint() {
    let mut core = showing_at_most(1);
    notify(&mut core, titled("shown"));
    let waiting = notify(&mut core, titled("waiting"));
    notify(&mut core, titled("also waiting"));

    let effects = core.handle(Event::Close(waiting));

    assert_eq!(last_stack(&effects), stack(&[("shown", 1)]));
    assert!(effects.contains(&closed(waiting, CloseReason::Closed)));
}

#[test]
fn closing_an_unknown_or_already_closed_id_does_nothing() {
    let mut core = Core::new();
    let id = notify(&mut core, titled("once"));
    core.handle(Event::Close(id));

    assert_eq!(core.handle(Event::Close(id)), []);
    assert_eq!(core.handle(Event::Close(4242)), []);
    assert_eq!(core.handle(Event::TimerFired(id)), []);
}

#[test]
fn the_configured_max_visible_caps_the_stack() {
    let (config, _) = Config::parse("general.max_visible = 1");
    let mut core = Core::with_config(config);
    notify(&mut core, titled("a"));
    let effects = core.handle(Event::Notify(titled("b")));

    assert_eq!(last_stack(&effects), stack(&[("a", 1)]));
}

fn with_icon(n: Notification, icon: &str) -> Notification {
    Notification {
        image: Some(Image::Icon(icon.into())),
        ..n
    }
}

/// The image of each Popup in the last Stack in `effects`.
fn last_images(effects: &[Effect]) -> Vec<Option<Image>> {
    effects
        .iter()
        .rev()
        .find_map(|e| match e {
            Effect::Stack(popups) => Some(popups.iter().map(|p| p.image.clone()).collect()),
            _ => None,
        })
        .expect("effects should include a Stack")
}

#[test]
fn a_popup_shows_its_notifications_image_and_a_replacement_swaps_it() {
    let mut core = Core::new();
    let effects = core.handle(Event::Notify(with_icon(hello(), "mail-unread")));
    let id = match effects.first() {
        Some(Effect::Accepted(id)) => *id,
        other => panic!("expected an id, got {other:?}"),
    };
    assert_eq!(
        last_images(&effects),
        [Some(Image::Icon("mail-unread".into()))]
    );

    let effects = core.handle(Event::Notify(with_icon(replacing(id, "read"), "mail-read")));
    assert_eq!(
        last_images(&effects),
        [Some(Image::Icon("mail-read".into()))]
    );

    let effects = core.handle(Event::Notify(replacing(id, "no icon")));
    assert_eq!(last_images(&effects), [None]);
}

fn idle_core(text: &str) -> Core {
    let (config, problems) = Config::parse(text);
    assert_eq!(problems, []);
    Core::with_config(config)
}

#[test]
fn once_the_last_popup_closes_the_grace_period_starts_and_then_lucent_exits() {
    let mut core = idle_core("general.idle_grace = 1200");
    let id = notify(&mut core, hello());

    let effects = core.handle(Event::TimerFired(id));
    assert_eq!(
        effects.last(),
        Some(&Effect::StartIdleTimer {
            after: Duration::from_millis(1200)
        }),
        "{effects:?}"
    );

    assert_eq!(core.handle(Event::IdleTimerFired), [Effect::Exit]);
}

#[test]
fn a_notification_during_the_grace_period_cancels_the_exit() {
    let mut core = idle_core("");
    let id = notify(&mut core, hello());
    core.handle(Event::TimerFired(id));

    let effects = core.handle(Event::Notify(titled("again")));
    assert!(effects.contains(&Effect::CancelIdleTimer), "{effects:?}");

    // Even a timer that fires late must not take the new Popup down.
    assert_eq!(core.handle(Event::IdleTimerFired), []);
}

#[test]
fn ids_carry_on_from_the_last_id_an_earlier_run_handed_out() {
    let mut core = Core::new().resuming_after(41);

    assert_eq!(notify(&mut core, hello()), 42);
    assert_eq!(core.last_id(), 42);
}

fn starts_idle(effects: &[Effect]) -> bool {
    effects
        .iter()
        .any(|e| matches!(e, Effect::StartIdleTimer { .. }))
}

#[test]
fn dismissing_everything_at_once_starts_the_grace_period() {
    let mut core = idle_core("general.max_visible = 1\ngeneral.right_click = \"dismiss-all\"");
    let a = notify(&mut core, titled("a"));
    notify(&mut core, titled("b"));

    let effects = core.handle(Event::Click {
        id: a,
        button: Button::Right,
    });

    assert!(starts_idle(&effects), "{effects:?}");
}

#[test]
fn no_grace_period_while_the_queue_still_holds_notifications() {
    let mut core = idle_core("general.max_visible = 1");
    let a = notify(&mut core, titled("a"));
    let b = notify(&mut core, titled("b"));

    assert!(!starts_idle(&core.handle(Event::TimerFired(a))));
    assert!(starts_idle(&core.handle(Event::Close(b))));
}

#[test]
fn a_fresh_start_with_nothing_to_show_runs_the_grace_period() {
    let mut core = idle_core("general.idle_grace = 300");

    assert_eq!(
        core.handle(Event::Started),
        [Effect::StartIdleTimer {
            after: Duration::from_millis(300)
        }]
    );
    assert_eq!(core.handle(Event::IdleTimerFired), [Effect::Exit]);
}

#[test]
fn with_idle_exit_off_no_exit_is_ever_decided() {
    let mut core = idle_core("general.idle_exit = false");

    let mut effects = core.handle(Event::Started);
    let id = notify(&mut core, hello());
    effects.extend(core.handle(Event::TimerFired(id)));
    let id = notify(&mut core, hello());
    effects.extend(core.handle(Event::Close(id)));
    effects.extend(core.handle(Event::IdleTimerFired));

    assert!(
        !effects.iter().any(|e| matches!(
            e,
            Effect::StartIdleTimer { .. } | Effect::CancelIdleTimer | Effect::Exit
        )),
        "{effects:?}"
    );
}
