//! The Notification core: a pure state machine with no Wayland or D-Bus inside.
//!
//! Adapters translate the outside world into [`Event`]s, feed them to
//! [`Core::handle`], and carry out the returned [`Effect`]s in order. This is
//! Lucent's main test seam.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use crate::config::{ClickAction, Config};
use crate::image::Image;
use crate::markup;
use crate::theme::Theme;

/// A Notification as an application asked for it, already stripped of any
/// transport types.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Notification {
    pub app_name: String,
    pub summary: String,
    pub body: String,
    /// The id of a Notification this one should update in place. One that
    /// is no longer live is shown afresh under this same id, as the spec
    /// asks, so a script reusing a fixed id keeps replacing its Popup; 0
    /// asks for a fresh id.
    pub replaces_id: u32,
    pub actions: Vec<Action>,
    /// Decides the Urgency style of the Popup's Theme, and whether it expires.
    pub urgency: Urgency,
    /// How long the sender asked for the Popup to stay up.
    pub timeout: Timeout,
    /// The `value` hint, as sent: progress in percent, unchecked.
    pub value: Option<i64>,
    /// The image chosen from `app_icon` and the image hints.
    pub image: Option<Image>,
    /// A synchronous tag (`x-canonical-private-synchronous` or
    /// `x-dunst-stack-tag`): a Notification with the same tag as a live one
    /// replaces it in place, as if it had named its id in `replaces_id`.
    pub tag: Option<String>,
    /// The `x-lucent-osd-state` hint: with a tag, asks for the state OSD,
    /// which shows on or off in place of a level.
    pub osd_state: Option<OsdState>,
}

/// What a state OSD shows: a switch such as Caps Lock, on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdState {
    On,
    Off,
}

/// A labelled choice the sender offers; the key is reported back when it is
/// invoked. The key `default` marks the Default action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub key: String,
    pub label: String,
}

/// The key that marks an Action as the Default action.
pub const DEFAULT_ACTION: &str = "default";

/// A pointer button pressed on a Popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

impl Button {
    /// Every button Lucent binds: its name and its Linux evdev code
    /// (`BTN_LEFT` and friends in `linux/input-event-codes.h`), which is what
    /// Wayland pointers send.
    const ALL: [(Self, &str, u32); 3] = [
        (Self::Left, "left", 0x110),
        (Self::Right, "right", 0x111),
        (Self::Middle, "middle", 0x112),
    ];

    /// The button with this evdev code, if Lucent binds it.
    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.iter().find(|b| b.2 == code).map(|b| b.0)
    }

    /// The button called `name`: `left`, `middle` or `right`.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|b| b.1 == name).map(|b| b.0)
    }
}

/// The sender-declared importance of a Notification.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    /// Never expires, whatever the sender requests.
    Critical,
}

impl Urgency {
    /// From the spec's `urgency` hint byte; unknown values count as normal.
    pub fn from_byte(byte: u8) -> Self {
        match byte {
            0 => Self::Low,
            2 => Self::Critical,
            _ => Self::Normal,
        }
    }
}

/// A sender's requested expiry, as the spec's `expire_timeout`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Timeout {
    /// Lucent's configured timeout (`-1`, or any negative value).
    #[default]
    Default,
    /// Stay until closed (`0`).
    Never,
    After(Duration),
}

impl Timeout {
    /// From `expire_timeout` in milliseconds.
    pub fn from_millis(millis: i32) -> Self {
        match u64::try_from(millis) {
            Ok(0) => Self::Never,
            Ok(ms) => Self::After(Duration::from_millis(ms)),
            Err(_) => Self::Default,
        }
    }
}

/// What the renderer should show for one Notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Popup {
    pub id: u32,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub image: Option<Image>,
    /// The Actions to show, in the sender's order. The Default
    /// action is never among them: clicking the Popup itself runs that.
    pub actions: Vec<Action>,
    /// Notifications waiting in the Queue, shown as a "+N more" hint. Only the
    /// last Popup of the Stack carries a non-zero count.
    pub more: usize,
    /// The most lines of body to show before cutting it with an ellipsis.
    pub body_lines: u32,
    /// How long the Popup stays up once shown; `None` until closed.
    pub timeout: Option<Duration>,
    /// Progress to show as a bar, in percent (0–100); `None` shows none.
    pub progress: Option<u8>,
    /// The Theme to draw this Popup with, resolved for its Urgency.
    pub theme: Theme,
    /// Whether this is the OSD: drawn as a compact level bar and placed by
    /// `[osd]`, apart from the Stack.
    pub osd: bool,
    /// For the OSD, the state it shows in place of a level: its icon and
    /// summary, with no bar.
    pub state: Option<OsdState>,
}

/// Why a Notification closed, as numbered by the freedesktop spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum CloseReason {
    Expired = 1,
    /// Dismissed by the user.
    Dismissed = 2,
    /// Closed by a `CloseNotification` call.
    Closed = 3,
}

/// Something that happened outside the core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Notify(Notification),
    /// The timer started by [`Effect::StartTimer`] for this id has elapsed.
    TimerFired(u32),
    /// An application asked for this Notification to close.
    Close(u32),
    /// Lucent has just started serving, with nothing to show yet.
    Started,
    /// The timer started by [`Effect::StartIdleTimer`] has elapsed.
    IdleTimerFired,
    /// The user pressed `button` on this Notification's Popup.
    Click {
        id: u32,
        button: Button,
    },
    /// The user invoked the Action `key` on this Popup.
    InvokeAction {
        id: u32,
        key: String,
    },
    /// The pointer moved onto this Notification's Popup.
    HoverStart(u32),
    /// The pointer left this Notification's Popup.
    HoverEnd(u32),
}

/// Something the adapters must do, in the order given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// The Notify was accepted under this id; reply to the sender with it.
    Accepted(u32),
    /// The Stack changed; this is the complete set of Popups to show, in
    /// order, followed by the OSD if one is up.
    Stack(Vec<Popup>),
    /// Fire [`Event::TimerFired`] for `id` once `after` has elapsed.
    StartTimer { id: u32, after: Duration },
    /// Drop the timer for `id`, if one is running.
    CancelTimer(u32),
    /// Emit `NotificationClosed` for `id`.
    Closed { id: u32, reason: CloseReason },
    /// The Stack and Queue are empty: fire [`Event::IdleTimerFired`] once
    /// `after` has elapsed (Idle exit, ADR-0002).
    StartIdleTimer { after: Duration },
    /// Drop the idle timer: there is something to show again.
    CancelIdleTimer,
    /// Release the bus name and end the process.
    Exit,
    /// Emit `ActionInvoked` for `id` with the Action's `key`.
    ActionInvoked { id: u32, key: String },
}

/// The most bytes of app name, summary and body kept: far more than a
/// Popup shows, while bounding the work of laying out what a sender sends.
pub const MAX_APP_NAME: usize = 256;
pub const MAX_SUMMARY: usize = 1024;
pub const MAX_BODY: usize = 8 * 1024;

/// The most bytes of a synchronous tag kept.
pub const MAX_TAG: usize = 256;

/// A synchronous tag, cut to [`MAX_TAG`] bytes.
pub fn clip_tag(tag: &str) -> String {
    clip(tag, MAX_TAG)
}

/// `text` cut to at most `max` bytes, on a character boundary.
fn clip(text: &str, max: usize) -> String {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// The `value` hint as a percentage, clamped to 0–100.
fn percent(value: Option<i64>) -> Option<u8> {
    value.map(|v| v.clamp(0, 100) as u8)
}

/// The Actions a Popup shows: all but the Default action.
fn shown_actions(actions: &[Action]) -> Vec<Action> {
    actions
        .iter()
        .filter(|a| a.key != DEFAULT_ACTION)
        .cloned()
        .collect()
}

/// Where a visible Popup's timeout stands.
#[derive(Debug, Clone, Copy)]
enum Countdown {
    /// A timer started at `started` fires after `after`.
    Running { started: Instant, after: Duration },
    /// Hovered: no timer runs, and `remaining` is left once the pointer goes.
    Paused { remaining: Duration },
}

/// The time source for hover pauses; tests swap in one they move by hand.
struct Clock(Box<dyn Fn() -> Instant>);

impl std::fmt::Debug for Clock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Clock")
    }
}

#[derive(Debug)]
pub struct Core {
    config: Config,
    last_id: u32,
    /// How many Popups the Stack holds before Notifications wait in the
    /// Queue: `[general] max_visible`, but at least one.
    max_visible: usize,
    /// Visible Popups, nearest the anchor first. `more` is filled in only
    /// when the Stack is handed out.
    stack: Vec<Popup>,
    /// Notifications waiting for room, oldest first.
    queue: VecDeque<Popup>,
    /// The OSD, if one is up. It never waits in the Queue.
    osd: Option<Popup>,
    /// The tag of every live Notification that sent one.
    tags: HashMap<u32, String>,
    /// Whether the idle grace period is running.
    idle_armed: bool,
    /// The Actions of every live Notification that offers any.
    actions: HashMap<u32, Vec<Action>>,
    /// The timeout of every Popup in the Stack.
    timeouts: HashMap<u32, Countdown>,
    /// The Popup under the pointer, whose timeout must not run, even one
    /// it gains while hovered.
    hovered: Option<u32>,
    clock: Clock,
}

impl Default for Core {
    fn default() -> Self {
        Self::with_config(Config::default())
    }
}

impl Core {
    /// A core running on the built-in defaults.
    pub fn new() -> Self {
        Self::default()
    }

    /// A core running on the user's resolved config.
    pub fn with_config(config: Config) -> Self {
        Self {
            max_visible: config.general.max_visible.max(1),
            config,
            last_id: 0,
            stack: Vec::new(),
            queue: VecDeque::new(),
            osd: None,
            tags: HashMap::new(),
            idle_armed: false,
            actions: HashMap::new(),
            timeouts: HashMap::new(),
            hovered: None,
            clock: Clock(Box::new(Instant::now)),
        }
    }

    /// Reads the time from `clock` instead of the system clock.
    pub fn with_clock(mut self, clock: impl Fn() -> Instant + 'static) -> Self {
        self.clock = Clock(Box::new(clock));
        self
    }

    /// Continues numbering after `last_id`, the last id an earlier run handed
    /// out, so ids keep increasing across Idle exits.
    pub fn resuming_after(mut self, last_id: u32) -> Self {
        self.last_id = last_id;
        self
    }

    /// Whether the Stack, the Queue and the OSD are all empty.
    fn is_idle(&self) -> bool {
        self.stack.is_empty() && self.queue.is_empty() && self.osd.is_none()
    }

    /// Whether `id` is on screen: in the Stack, or the OSD.
    fn is_shown(&self, id: u32) -> bool {
        self.stack.iter().chain(&self.osd).any(|p| p.id == id)
    }

    /// Whether `n` shows as the OSD: it has a tag and a level or a state
    /// to show.
    fn is_osd(&self, n: &Notification) -> bool {
        self.config.osd.enabled && n.tag.is_some() && (n.value.is_some() || n.osd_state.is_some())
    }

    /// The most recent id handed out, for the adapters to persist.
    pub fn last_id(&self) -> u32 {
        self.last_id
    }

    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Notify(n) => {
                let mut effects = self.notify(n);
                if std::mem::take(&mut self.idle_armed) {
                    effects.push(Effect::CancelIdleTimer);
                }
                effects
            }
            Event::TimerFired(id) => self.expire(id),
            Event::Close(id) => self.close(id),
            Event::Started => self.arm_idle().into_iter().collect(),
            Event::IdleTimerFired => self.idle_elapsed(),
            Event::Click { id, button } => self.click(id, button),
            Event::InvokeAction { id, key } => self.invoke_action(id, key),
            Event::HoverStart(id) => self.hover_start(id),
            Event::HoverEnd(id) => self.hover_end(id),
        }
    }

    /// Starts the grace period if idle exit is on and nothing is live.
    fn arm_idle(&mut self) -> Option<Effect> {
        if !self.config.general.idle_exit || !self.is_idle() {
            return None;
        }
        self.idle_armed = true;
        Some(Effect::StartIdleTimer {
            after: self.config.general.idle_grace,
        })
    }

    /// Exits only if the grace period is still running: a Notification may
    /// have cancelled it after the timer had already fired.
    fn idle_elapsed(&mut self) -> Vec<Effect> {
        if std::mem::take(&mut self.idle_armed) {
            vec![Effect::Exit]
        } else {
            vec![]
        }
    }

    fn notify(&mut self, mut n: Notification) -> Vec<Effect> {
        let osd = self.is_osd(&n);
        // A tag names the live Notification to replace, unless the sender
        // named one itself.
        if n.replaces_id == 0
            && let Some(tag) = &n.tag
            && let Some((&id, _)) = self.tags.iter().find(|(_, t)| *t == tag)
        {
            n.replaces_id = id;
        }
        // Replacing a Notification shown the other way (a Popup with an
        // OSD, or the reverse) takes it out quietly: it lives on, under the
        // same id, in its new form.
        let id = n.replaces_id;
        let mut promoted = Vec::new();
        if id != 0 && self.osd.as_ref().is_some_and(|p| p.id == id) != osd && self.is_live(id) {
            self.take_out(id);
            // A Popup turned OSD frees its place in the Stack.
            promoted = self.promote();
        }
        if osd {
            let mut effects = self.notify_osd(n);
            effects.extend(promoted);
            return effects;
        }
        if let Some(effects) = self.replace(&n) {
            return effects;
        }
        let id = match n.replaces_id {
            0 => self.fresh_id(),
            id => id,
        };
        let popup = self.popup(id, &n, false);
        let timeout = popup.timeout;
        self.set_actions(id, n.actions);
        self.set_tag(id, n.tag);
        if self.stack.len() >= self.max_visible {
            self.queue.push_back(popup);
            return vec![Effect::Accepted(id), self.stack_effect()];
        }
        self.stack.insert(0, popup);
        let mut effects = vec![Effect::Accepted(id), self.stack_effect()];
        effects.extend(self.start_timer(id, timeout));
        effects
    }

    /// Shows `n` as the OSD. It updates the OSD in place if it replaces it;
    /// otherwise it takes the place of any OSD already up, which closes as
    /// expired, so a brightness change cuts a volume OSD short.
    fn notify_osd(&mut self, n: Notification) -> Vec<Effect> {
        let current = self.osd.as_ref().map(|p| p.id);
        let id = match n.replaces_id {
            0 => self.fresh_id(),
            id => id,
        };
        let mut effects = vec![Effect::Accepted(id)];
        let mut closed = None;
        if let Some(old) = current.filter(|&old| old != id) {
            self.take_out(old);
            effects.push(Effect::CancelTimer(old));
            closed = Some(Effect::Closed {
                id: old,
                reason: CloseReason::Expired,
            });
        }
        let popup = self.popup(id, &n, true);
        let timeout = popup.timeout;
        self.osd = Some(popup);
        self.set_actions(id, n.actions);
        self.set_tag(id, n.tag);
        effects.push(self.stack_effect());
        // A replacement that never expires must also stop the old timer.
        effects.push(
            self.start_timer(id, timeout)
                .unwrap_or(Effect::CancelTimer(id)),
        );
        effects.extend(closed);
        effects
    }

    /// The Popup for `n` under `id`, laid out as the OSD if `osd`.
    fn popup(&self, id: u32, n: &Notification, osd: bool) -> Popup {
        Popup {
            id,
            app_name: clip(&n.app_name, MAX_APP_NAME),
            summary: clip(&n.summary, MAX_SUMMARY),
            body: markup::clean(&clip(&n.body, MAX_BODY)),
            image: n.image.clone(),
            actions: if osd {
                Vec::new()
            } else {
                shown_actions(&n.actions)
            },
            more: 0,
            body_lines: self.config.general.body_lines,
            timeout: self.expiry(n, osd),
            // A state OSD shows its state, never a bar, whatever else it sent.
            progress: if osd && n.osd_state.is_some() {
                None
            } else {
                percent(n.value)
            },
            theme: if osd && n.osd_state == Some(OsdState::Off) {
                self.faded_theme(n)
            } else {
                self.theme(n)
            },
            osd,
            state: n.osd_state.filter(|_| osd),
        }
    }

    fn set_tag(&mut self, id: u32, tag: Option<String>) {
        match tag {
            // A Tag names one live Notification: the newest to take it.
            Some(tag) => {
                self.tags.retain(|&other, t| other == id || *t != tag);
                self.tags.insert(id, tag)
            }
            None => self.tags.remove(&id),
        };
    }

    /// Drops every trace of a live Notification without reporting it: the
    /// caller decides what, if anything, the sender hears.
    fn take_out(&mut self, id: u32) {
        self.stack.retain(|p| p.id != id);
        self.queue.retain(|p| p.id != id);
        if self.osd.as_ref().is_some_and(|p| p.id == id) {
            self.osd = None;
        }
        self.actions.remove(&id);
        self.tags.remove(&id);
        self.timeouts.remove(&id);
        if self.hovered == Some(id) {
            self.hovered = None;
        }
    }

    /// The next id after the last one handed out, skipping any still live:
    /// one a sender chose through `replaces_id`, or one left from before
    /// the numbering wrapped.
    fn fresh_id(&mut self) -> u32 {
        loop {
            self.last_id = self.last_id.wrapping_add(1).max(1);
            if !self.is_live(self.last_id) {
                return self.last_id;
            }
        }
    }

    fn is_live(&self, id: u32) -> bool {
        self.stack
            .iter()
            .chain(&self.queue)
            .chain(&self.osd)
            .any(|p| p.id == id)
    }

    /// How long a Notification stays up once shown: never for critical ones,
    /// otherwise a matching Rule's timeout, else what the sender asked unless
    /// the config says to ignore it. A configured timeout of zero means
    /// never, as `expire_timeout = 0` does in the spec. The OSD's own
    /// default is `[osd] timeout`.
    fn expiry(&self, n: &Notification, osd: bool) -> Option<Duration> {
        let general = &self.config.general;
        let default = if osd {
            self.config.osd.timeout
        } else {
            general.timeout
        };
        let rule = self.config.rule_timeout(n);
        let configured = match (n.urgency, n.timeout) {
            (Urgency::Critical, _) => return None,
            _ if rule.is_some() => rule,
            (_, Timeout::Never) if general.honor_app_timeouts => return None,
            (_, Timeout::After(after)) if general.honor_app_timeouts => return Some(after),
            _ => Some(default),
        };
        configured.filter(|t| !t.is_zero())
    }

    /// Updates the live Notification `n` replaces without moving it, or
    /// returns `None` if it replaces nothing that is still live.
    fn replace(&mut self, n: &Notification) -> Option<Vec<Effect>> {
        let id = n.replaces_id;
        let timeout = self.expiry(n, false);
        let theme = self.theme(n);
        let update = |p: &mut Popup| {
            p.app_name = clip(&n.app_name, MAX_APP_NAME);
            p.summary = clip(&n.summary, MAX_SUMMARY);
            p.body = markup::clean(&clip(&n.body, MAX_BODY));
            p.image.clone_from(&n.image);
            p.actions = shown_actions(&n.actions);
            p.timeout = timeout;
            p.progress = percent(n.value);
            p.theme.clone_from(&theme);
        };
        if let Some(popup) = self.stack.iter_mut().find(|p| p.id == id) {
            update(popup);
            self.set_actions(id, n.actions.clone());
            self.set_tag(id, n.tag.clone());
            // A replacement that never expires must also stop the old timer.
            let timer = self
                .start_timer(id, timeout)
                .unwrap_or(Effect::CancelTimer(id));
            return Some(vec![Effect::Accepted(id), self.stack_effect(), timer]);
        }
        let queued = self.queue.iter_mut().find(|p| p.id == id)?;
        update(queued);
        self.set_actions(id, n.actions.clone());
        self.set_tag(id, n.tag.clone());
        Some(vec![Effect::Accepted(id)])
    }

    fn expire(&mut self, id: u32) -> Vec<Effect> {
        // A paused timeout has no timer; one that fired anyway is stale.
        if !matches!(self.timeouts.get(&id), Some(Countdown::Running { .. })) {
            return vec![];
        }
        self.remove(id, CloseReason::Expired, vec![])
    }

    fn close(&mut self, id: u32) -> Vec<Effect> {
        if self.is_shown(id) {
            self.remove(id, CloseReason::Closed, vec![Effect::CancelTimer(id)])
        } else if self.queue.iter().any(|p| p.id == id) {
            self.remove(id, CloseReason::Closed, vec![])
        } else {
            vec![]
        }
    }

    fn click(&mut self, id: u32, button: Button) -> Vec<Effect> {
        if !self.is_shown(id) {
            return vec![];
        }
        let action = self.config.general.binding(button);
        let mut effects = vec![Effect::CancelTimer(id)];
        match action {
            ClickAction::InvokeDefaultAction => {
                let has_default = self
                    .actions
                    .get(&id)
                    .is_some_and(|a| a.iter().any(|a| a.key == DEFAULT_ACTION));
                if has_default {
                    effects.push(Effect::ActionInvoked {
                        id,
                        key: DEFAULT_ACTION.into(),
                    });
                }
            }
            ClickAction::Dismiss => {}
            ClickAction::DismissAll => return self.dismiss_all(),
            ClickAction::None => return vec![],
        }
        self.remove(id, CloseReason::Dismissed, effects)
    }

    /// Runs one of a shown Popup's Actions, then dismisses it. A key the
    /// Notification does not offer does nothing.
    fn invoke_action(&mut self, id: u32, key: String) -> Vec<Effect> {
        let offered = self.is_shown(id)
            && self
                .actions
                .get(&id)
                .is_some_and(|a| a.iter().any(|a| a.key == key));
        if !offered {
            return vec![];
        }
        let effects = vec![Effect::CancelTimer(id), Effect::ActionInvoked { id, key }];
        self.remove(id, CloseReason::Dismissed, effects)
    }

    /// Starts `id`'s timeout, or, while it is hovered, only resets what will
    /// be left once the pointer goes. A Popup that never expires (`None`) has
    /// no timeout at all.
    fn start_timer(&mut self, id: u32, timeout: Option<Duration>) -> Option<Effect> {
        let Some(after) = timeout else {
            self.timeouts.remove(&id);
            return None;
        };
        if self.hovered == Some(id) {
            self.timeouts
                .insert(id, Countdown::Paused { remaining: after });
            return None;
        }
        let started = (self.clock.0)();
        self.timeouts
            .insert(id, Countdown::Running { started, after });
        Some(Effect::StartTimer { id, after })
    }

    fn hover_start(&mut self, id: u32) -> Vec<Effect> {
        if !self.is_shown(id) {
            return vec![];
        }
        self.hovered = Some(id);
        let Some(&Countdown::Running { started, after }) = self.timeouts.get(&id) else {
            return vec![];
        };
        let shown = (self.clock.0)().saturating_duration_since(started);
        let remaining = after.saturating_sub(shown);
        self.timeouts.insert(id, Countdown::Paused { remaining });
        vec![Effect::CancelTimer(id)]
    }

    fn hover_end(&mut self, id: u32) -> Vec<Effect> {
        if self.hovered == Some(id) {
            self.hovered = None;
        }
        let Some(&Countdown::Paused { remaining }) = self.timeouts.get(&id) else {
            return vec![];
        };
        self.timeouts.remove(&id);
        self.start_timer(id, Some(remaining)).into_iter().collect()
    }

    /// Empties the Stack, the Queue and the OSD in one change, reporting
    /// each closed.
    fn dismiss_all(&mut self) -> Vec<Effect> {
        let mut stack = std::mem::take(&mut self.stack);
        stack.extend(self.osd.take());
        let queue = std::mem::take(&mut self.queue);
        self.actions.clear();
        self.tags.clear();
        self.timeouts.clear();
        self.hovered = None;
        let mut effects: Vec<Effect> = stack.iter().map(|p| Effect::CancelTimer(p.id)).collect();
        effects.push(self.stack_effect());
        effects.extend(stack.iter().chain(&queue).map(|p| Effect::Closed {
            id: p.id,
            reason: CloseReason::Dismissed,
        }));
        effects.extend(self.arm_idle());
        effects
    }

    fn set_actions(&mut self, id: u32, actions: Vec<Action>) {
        if actions.is_empty() {
            self.actions.remove(&id);
        } else {
            self.actions.insert(id, actions);
        }
    }

    /// Takes a live Notification out of the Stack or Queue, refills the Stack
    /// from the Queue, and reports it closed for `reason`.
    fn remove(&mut self, id: u32, reason: CloseReason, mut effects: Vec<Effect>) -> Vec<Effect> {
        self.take_out(id);
        let started = self.promote();
        effects.push(self.stack_effect());
        effects.extend(started);
        effects.push(Effect::Closed { id, reason });
        effects.extend(self.arm_idle());
        effects
    }

    /// Moves queued Notifications into the Stack while there is room, as the
    /// newest Popups, and starts their timers.
    fn promote(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        while self.stack.len() < self.max_visible {
            let Some(popup) = self.queue.pop_front() else {
                break;
            };
            effects.extend(self.start_timer(popup.id, popup.timeout));
            self.stack.insert(0, popup);
        }
        effects
    }

    /// The Theme for `n`, Rules and Urgency style included.
    fn theme(&self, n: &Notification) -> Theme {
        self.config.theme_for(n)
    }

    /// The Theme for `n`, Rules matched as sent, then faded as low Urgency
    /// fades: an off state OSD fades as a muted level does, whatever its
    /// sender asked.
    fn faded_theme(&self, n: &Notification) -> Theme {
        let theme = self.theme(n);
        if n.urgency == Urgency::Low {
            theme
        } else {
            theme.for_urgency(Urgency::Low)
        }
    }

    /// The Stack as the renderer should show it, "+N more" on the last slot,
    /// then the OSD.
    fn stack_effect(&self) -> Effect {
        let mut stack = self.stack.clone();
        if let Some(last) = stack.last_mut() {
            last.more = self.queue.len();
        }
        stack.extend(self.osd.clone());
        Effect::Stack(stack)
    }
}
