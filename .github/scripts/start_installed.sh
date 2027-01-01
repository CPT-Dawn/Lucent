#!/usr/bin/env bash
# Checks that the installed Lucent works on a headless Sway: D-Bus starts it
# from the packaged service file, and a notification with an SVG icon draws a
# Popup.
#
#   start_installed.sh
set -euo pipefail

grep -q '^\[' <<< "$(lucent --default-config)"
# shellcheck source=desktop.sh
source "$(dirname "${BASH_SOURCE[0]}")/desktop.sh"

echo '<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48"><circle cx="24" cy="24" r="20" fill="#f7768e"/></svg>' > "$dir/icon.svg"
grim "$dir/before.png"

# No lucent runs yet: this call is what starts it.
answer=$(gdbus call --session --dest org.freedesktop.Notifications \
  --object-path /org/freedesktop/Notifications --method org.freedesktop.Notifications.Notify \
  check 0 "$dir/icon.svg" "Installed" "A <b>Popup</b> from the package" '[]' '{}' 30000)
echo "$answer"
[[ "$answer" == "(uint32 "* ]]

drawn() { grim "$dir/after.png" && ! cmp -s "$dir/before.png" "$dir/after.png"; }
eventually drawn
pgrep -x lucent > /dev/null
echo "lucent starts on demand and draws"
pkill -x lucent
