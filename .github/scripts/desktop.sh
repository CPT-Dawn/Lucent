# shellcheck shell=bash
# Starts a headless Sway with one 1280x720 monitor and a private D-Bus, points
# this shell at them, and cleans up on exit. Sourced by start_installed.sh.
# Needs sway, dbus and grim. In a container, sway must have lost its
# cap_sys_nice (setcap -r) or it can't start.

dir=$(mktemp -d)
desktop_stop() {
  local status=$?
  [ "$status" = 0 ] || tail -n 40 "$dir"/*.log >&2 || true
  jobs -p | xargs -r kill 2> /dev/null || true
  wait 2> /dev/null || true
  rm -rf "$dir"
}
trap desktop_stop EXIT

export HOME="$dir" XDG_RUNTIME_DIR="$dir/run" XDG_CONFIG_HOME="$dir/config"
export XDG_DATA_HOME="$dir/data" XDG_STATE_HOME="$dir/state" XDG_CACHE_HOME="$dir/cache"
mkdir -m 700 "$XDG_RUNTIME_DIR"
unset WAYLAND_DISPLAY SWAYSOCK DISPLAY

printf 'default_border none\noutput HEADLESS-1 mode 1280x720\n' > "$dir/sway.conf"
WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
  sway --config "$dir/sway.conf" > "$dir/sway.log" 2>&1 &

# eventually COMMAND...: waits up to 10 seconds for it to succeed.
eventually() {
  for _ in $(seq 100); do
    if "$@" > /dev/null 2>&1; then return; fi
    sleep 0.1
  done
  echo "gave up waiting for: $*" >&2
  return 1
}

sway_up() {
  WAYLAND_DISPLAY=$(basename "$(find "$XDG_RUNTIME_DIR" -name 'wayland-*' ! -name '*.lock')")
  export WAYLAND_DISPLAY
  grim "$dir/up.png"
}
eventually sway_up

# After Sway, so that what the bus starts finds the display.
DBUS_SESSION_BUS_ADDRESS="unix:path=$dir/bus"
export DBUS_SESSION_BUS_ADDRESS
dbus-daemon --session --nofork --address="$DBUS_SESSION_BUS_ADDRESS" > "$dir/bus.log" 2>&1 &
eventually test -S "$dir/bus"
