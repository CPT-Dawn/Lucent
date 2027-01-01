#!/usr/bin/env bash
# Keeps a pull request ready with what the next ordinary release will be.
# Run on a checkout of main. Commits the release on the branch release-next and
# writes the pull request's title and body to OUT. Pushes and publishes nothing.
# Does nothing when origin's release-next already starts from this commit.
#
# Prints key=value lines for GITHUB_OUTPUT:
#   ready    true when it prepared a release, current when the one prepared
#            before still holds, false when there is nothing to release
#   version  the version it prepared
#   major    true when that version waits for the owner
set -euo pipefail
# shellcheck source=release_lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/release_lib.sh"

OUT=${OUT:-$(mktemp -d)}

nothing() { echo "$1" >&2; echo "ready=false"; exit 0; }

base=$(latest_tag)
[ -n "$base" ] || nothing "nothing has been released yet"
git merge-base --is-ancestor "$base" HEAD || nothing "$base isn't part of main yet"
[ "v$(version_in .)" = "$base" ] || nothing "main is already at $(version_in .)"

ships_something_new "$base" || nothing "nothing that ships has changed since $base"
new=$(next_version "$base")
major=false
if is_major "$new" "$base"; then major=true; fi
printf 'version=%s\nmajor=%s\n' "$new" "$major"

if [ "$(git rev-parse --quiet --verify 'refs/remotes/origin/release-next^' || true)" = "$(git rev-parse HEAD)" ]; then
  { echo "release-next is up to date" >&2; echo "ready=current"; exit 0; }
fi
git switch --quiet --force-create release-next
prepare_release . "$new" "$base"

release_subject "$new" > "$OUT/title"
{
  if [ "$major" = true ]; then
    echo "**$new is a major version, so it waits for you.** Merging this is your yes: it then releases itself, once it has passed the tests and installed on a clean Arch system."
  else
    echo "Everything that ships and has changed since $base. It releases itself in the first daily run after $(date -u -d "@$(due "$base")" +%F), when $base is a week old, and nothing is needed from you. To release it today, merge this."
  fi
  echo
  changelog_section CHANGELOG.md "$new" | trimmed | sed 's/^## /### /'
  echo
  echo "This pull request stays up to date by itself. Security fixes don't wait for it."
} > "$OUT/body.md"
echo "ready=true"
