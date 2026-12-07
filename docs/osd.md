# OSD

Lucent's volume, microphone, brightness, keyboard backlight and radio OSD: one compact bar at the bottom of the screen, apart from your notifications. It does the job of SwayOSD, wob or avizo with no second daemon to run. Like any Popup, the OSD starts Lucent and is gone a moment later.

![The volume OSD: a speaker icon, a mint level bar and the number 65](../assets/osd.png)

## The command

Bind your media keys to `lucent osd`, which changes the level and shows it:

```sh
lucent osd volume up [STEP]      # also: down, mute, show
lucent osd mic mute              # also: up, down, show
lucent osd brightness up [STEP]  # also: down, show
lucent osd keyboard-backlight up [STEP]  # also: down, show
lucent osd wifi toggle           # also: on, off, show
lucent osd bluetooth toggle      # also: on, off, show
lucent osd airplane toggle       # also: on, off, show
```

`STEP` is a percentage, 5 by default. Volume goes through `wpctl` (WirePlumber), brightness through `brightnessctl`. Volume stops at 100% and brightness at its dimmest lit level, so the screen never goes dark unless you ask it to (see [Turning the display off](#turning-the-display-off)). A muted level is shown faded.

The keyboard backlight goes through `brightnessctl` too, on the `*::kbd_backlight` device. Many keyboards have only a few levels, so every press moves at least one of them, and `down` goes all the way to off (the OSD shows 0, faded) with nothing to configure. With no keyboard backlight, the command says "no keyboard backlight found".

### Wi-Fi, Bluetooth and airplane mode

The radios go through `rfkill` (util-linux), which needs no root on a systemd system: logind lets the user at the seat switch them. They show as the state OSD, icon and words with no bar: "Wi-Fi on", "Bluetooth off", "Airplane mode on", faded when off.

- `wifi` and `bluetooth` are on while any of their devices is. `toggle` blocks every device of that kind when one is on, and unblocks them all when none is.
- `airplane` is on when every radio is blocked in software (soft-blocked); a hardware switch alone doesn't count. `toggle` blocks them all (`rfkill block all`) when it is off, and unblocks them all when it is on.
- The OSD shows the state read back after the change, not the one asked for.
- A radio a hardware switch holds off shows "Wi-Fi off (hardware switch)"; `on` or `toggle` that leaves it so fails too, so a script can tell.
- With no device of that kind, the command says "no Wi-Fi device found" (for airplane mode, "no radio found") and shows nothing.

## Hyprland

Hyprland 0.55 and later (`hyprland.lua`):

```lua
local hw = { locked = true, repeating = true }
local function osd(args) return hl.dsp.exec_cmd("lucent osd " .. args) end

hl.bind("XF86AudioRaiseVolume",  osd("volume up"), hw)
hl.bind("XF86AudioLowerVolume",  osd("volume down"), hw)
hl.bind("XF86AudioMute",         osd("volume mute"), { locked = true })
hl.bind("XF86AudioMicMute",      osd("mic mute"), { locked = true })
hl.bind("XF86MonBrightnessUp",   osd("brightness up"), hw)
hl.bind("XF86MonBrightnessDown", osd("brightness down"), hw)
hl.bind("XF86KbdBrightnessUp",   osd("keyboard-backlight up"), hw)
hl.bind("XF86KbdBrightnessDown", osd("keyboard-backlight down"), hw)
hl.bind("XF86WLAN",              osd("wifi toggle"), { locked = true })
hl.bind("XF86Bluetooth",         osd("bluetooth toggle"), { locked = true })
hl.bind("XF86RFKill",            osd("airplane toggle"), { locked = true })
```

Hyprland 0.54 and earlier (`hyprland.conf`):

```ini
bindel = , XF86AudioRaiseVolume,  exec, lucent osd volume up
bindel = , XF86AudioLowerVolume,  exec, lucent osd volume down
bindl  = , XF86AudioMute,         exec, lucent osd volume mute
bindl  = , XF86AudioMicMute,      exec, lucent osd mic mute
bindel = , XF86MonBrightnessUp,   exec, lucent osd brightness up
bindel = , XF86MonBrightnessDown, exec, lucent osd brightness down
bindel = , XF86KbdBrightnessUp,   exec, lucent osd keyboard-backlight up
bindel = , XF86KbdBrightnessDown, exec, lucent osd keyboard-backlight down
bindl  = , XF86WLAN,              exec, lucent osd wifi toggle
bindl  = , XF86Bluetooth,         exec, lucent osd bluetooth toggle
bindl  = , XF86RFKill,            exec, lucent osd airplane toggle
```

## Sway

```
bindsym --locked XF86AudioRaiseVolume  exec lucent osd volume up
bindsym --locked XF86AudioLowerVolume  exec lucent osd volume down
bindsym --locked XF86AudioMute         exec lucent osd volume mute
bindsym --locked XF86AudioMicMute      exec lucent osd mic mute
bindsym --locked XF86MonBrightnessUp   exec lucent osd brightness up
bindsym --locked XF86MonBrightnessDown exec lucent osd brightness down
bindsym --locked XF86KbdBrightnessUp   exec lucent osd keyboard-backlight up
bindsym --locked XF86KbdBrightnessDown exec lucent osd keyboard-backlight down
bindsym --locked XF86WLAN              exec lucent osd wifi toggle
bindsym --locked XF86Bluetooth         exec lucent osd bluetooth toggle
bindsym --locked XF86RFKill            exec lucent osd airplane toggle
```

## niri

```kdl
binds {
    XF86AudioRaiseVolume  allow-when-locked=true { spawn "lucent" "osd" "volume" "up"; }
    XF86AudioLowerVolume  allow-when-locked=true { spawn "lucent" "osd" "volume" "down"; }
    XF86AudioMute         allow-when-locked=true { spawn "lucent" "osd" "volume" "mute"; }
    XF86AudioMicMute      allow-when-locked=true { spawn "lucent" "osd" "mic" "mute"; }
    XF86MonBrightnessUp   allow-when-locked=true { spawn "lucent" "osd" "brightness" "up"; }
    XF86MonBrightnessDown allow-when-locked=true { spawn "lucent" "osd" "brightness" "down"; }
    XF86KbdBrightnessUp   allow-when-locked=true { spawn "lucent" "osd" "keyboard-backlight" "up"; }
    XF86KbdBrightnessDown allow-when-locked=true { spawn "lucent" "osd" "keyboard-backlight" "down"; }
    XF86WLAN              allow-when-locked=true { spawn "lucent" "osd" "wifi" "toggle"; }
    XF86Bluetooth         allow-when-locked=true { spawn "lucent" "osd" "bluetooth" "toggle"; }
    XF86RFKill            allow-when-locked=true { spawn "lucent" "osd" "airplane" "toggle"; }
}
```

Some laptops switch the radios in firmware when `XF86WLAN` or `XF86RFKill` is pressed, before the compositor sees the key. There, `lucent osd wifi show` (or `airplane show`) in place of `toggle` shows the new state without switching it back.

## Coming from SwayOSD

Replace `swayosd-client --output-volume raise` and friends with the lines above, then remove `swayosd-server` from your autostart.

## Your own scripts

`lucent osd show` shows what a script or a compositor binding hands over, and changes nothing:

```sh
lucent osd show --label "Caps Lock" --state on --icon input-keyboard-symbolic
lucent osd show --label "Volume" --value 65 --icon audio-volume-medium
```

- `--state on|off` shows the state OSD: the icon and "Caps Lock on", with no bar. `off` is faded, like a muted level.
- `--value N` (0 to 100) shows the level OSD, bar and number.
- `--label` is required, and exactly one of `--state` and `--value`. `--icon` takes an icon name or path. A state with no icon, or one your icon theme lacks, shows a dot in its place: filled when on, a ring when off. A level with none shows no icon.

Each label is its own OSD, under the Tag `lucent-osd-<label>` with the label lowercased and spaces made dashes (so "Caps Lock" and "caps-lock" are one OSD). The next `show` with that Tag replaces it in place, and `--label Volume` replaces `lucent osd volume` too. A label whose Tag would pass 256 bytes is refused.

Any Notification with a synchronous Tag and a `value` hint is shown as the OSD, so a script written for dunst or mako needs no change:

```sh
notify-send -h string:x-canonical-private-synchronous:volume \
  -h int:value:65 -i audio-volume-medium "Volume 65%"
```

For the state OSD, add Lucent's `x-lucent-osd-state` hint, `on` or `off`, in place of `value`. The summary is shown as written, and `off` is faded:

```sh
notify-send -h string:x-canonical-private-synchronous:caps-lock \
  -h string:x-lucent-osd-state:on -i input-keyboard-symbolic "Caps Lock on"
```

A synchronous Tag with neither hint is an ordinary Popup that replaces the one with the same Tag.

### Caps Lock and Num Lock

On Wayland the compositor owns the lock keys, so Lucent can't change them; it can show them. The keyboard LEDs say where they are. Save this as `~/.local/bin/lucent-lock` and make it executable:

```sh
#!/bin/sh
# usage: lucent-lock capslock "Caps Lock"  |  lucent-lock numlock "Num Lock"
state=
for led in /sys/class/leds/input*::"$1"/brightness; do
  read -r lit 2>/dev/null < "$led" || continue
  if [ "$lit" -gt 0 ] 2>/dev/null; then state=on; else state=${state:-off}; fi
done
# No LED to read: say so rather than guess.
[ -n "$state" ] || { echo "lucent-lock: no $1 LED found" >&2; exit 1; }
exec lucent osd show --label "$2" --state "$state" --icon input-keyboard-symbolic
```

Then run it when the key is released, without taking the key from the compositor.

Hyprland (`hyprland.conf`):

```ini
bindrn = , Caps_Lock, exec, lucent-lock capslock "Caps Lock"
bindrn = , Num_Lock,  exec, lucent-lock numlock "Num Lock"
```

Sway:

```
bindsym --release Caps_Lock exec lucent-lock capslock "Caps Lock"
bindsym --release Num_Lock  exec lucent-lock numlock "Num Lock"
```

## Configure it

The OSD takes the Theme and any matching Rule like other Popups do. A new OSD replaces the one already up. Place it, time it or turn it off in `[osd]`:

```toml
[osd]
anchor = "top-center"
timeout = 1000
width = 260
# enabled = false   # show these as ordinary Popups instead
```

The defaults are `bottom-center`, 1500 ms and a width of 300.

## Turning the display off

On a laptop with no display-off key, let the brightness keys do it:

```toml
[osd]
allow_zero_brightness = true
```

`brightness down` then stops at the dimmest lit level as usual, and one more press turns the backlight off (raw 0) while the laptop keeps running; the OSD shows 0, faded. `brightness up` from there brings the screen back at its dimmest lit level. Whether raw 0 really darkens the panel depends on the driver; most laptop backlights do.

Or give the display its own key, with or without `allow_zero_brightness`. Hyprland 0.55 and later (`hyprland.lua`):

```lua
hl.bind("XF86Display", hl.dsp.exec_cmd("lucent osd brightness toggle"), { locked = true })
```

Hyprland 0.54 and earlier (`hyprland.conf`):

```ini
bindl = , XF86Display, exec, lucent osd brightness toggle
```

`brightness toggle` turns a lit display off and saves its level; pressed again, it brings the display back at that level (the dimmest lit level if nothing was saved). The level is kept per backlight in `$XDG_RUNTIME_DIR/lucent/`, so it is gone after a reboot. If it can't be saved there (no `XDG_RUNTIME_DIR`, say), the display stays on and the command fails, saying why. Presses that overlap take turns through a lock kept there too, so two quick ones turn the display off and back on; radio toggles (`wifi toggle` and the rest) take turns the same way. With no `XDG_RUNTIME_DIR` there is no lock, and two quick radio toggles can both switch the same way. `brightness up` from off still comes back at the dimmest lit level.

[Back to the README](../README.md)
