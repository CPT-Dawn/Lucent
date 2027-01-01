#!/usr/bin/env bash
# Keeps a release of the ordinary updates ready for the maintainer to sign.
# Run on a checkout of main. Commits the release on the branch release-next and
# writes the pull request's title and body to OUT. Pushes and publishes nothing.
# Does nothing when origin's release-next already starts from this commit.
#
# Prints key=value lines for GITHUB_OUTPUT:
#   ready    true when it prepared a release, current when the one prepared
#            before still holds, false when there is nothing to release
#   version  the version it prepared
set -euo pipefail
# shellcheck source=release_lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/release_lib.sh"

OUT=${OUT:-$(mktemp -d)}

nothing() { echo "$1" >&2; echo "ready=false"; exit 0; }

# Takes what the changelog's Unreleased section says out of it, and prints it.
take_unreleased() { # FILE
  local file=$1
  awk '/^## \[?Unreleased\]?$/ { on = 1; next } /^## |^\[[^]]*\]: / { on = 0 } on' "$file" | trimmed
  awk -v keep="$KEEP_UNRELEASED" '
    /^## \[?Unreleased\]?$/ { on = 1; if (keep == "yes") print $0 "\n"; next }
    /^## |^\[[^]]*\]: / { on = 0 }
    !on' "$file" > "$file.new"
  mv "$file.new" "$file"
}

base=$(latest_tag)
[ -n "$base" ] || nothing "nothing has been released yet"
git merge-base --is-ancestor "$base" HEAD || nothing "$base isn't part of main yet"
[ "v$(version_in .)" = "$base" ] || nothing "main is already at $(version_in .)"

if [ "$(git rev-parse --quiet --verify 'refs/remotes/origin/release-next^' || true)" = "$(git rev-parse HEAD)" ]; then
  { echo "release-next is up to date" >&2; echo "ready=current"; exit 0; }
fi

paths=(.)
for path in "${UNSHIPPED[@]}"; do paths+=(":(exclude,glob)$path" ":(exclude,glob)$path/**"); done
[ -n "$(git diff --name-only "$base" HEAD -- "${paths[@]}")" ] || nothing "nothing that ships has changed since $base"

# A breaking change makes it a major release, a feature a minor one.
subjects=$(git log --format=%s "$base..HEAD")
if grep -qE '^[a-z]+(\([^)]*\))?!: |^BREAKING CHANGE: ' <<< "$(git log --format='%s%n%b' "$base..HEAD")"; then
  new=$(awk -F. '{ print $1 + 1 ".0.0" }' <<< "${base#v}")
elif grep -qE '^feat(\([^)]*\))?: ' <<< "$subjects"; then
  new=$(awk -F. '{ print $1 "." $2 + 1 ".0" }' <<< "${base#v}")
else
  new=$(next_patch "$base")
fi

# The updated crates this project names itself, as "a 1.2.3, b 4.5.6".
direct=$(cargo metadata --no-deps --format-version 1 |
  jq -r '.packages[].dependencies[] | select(.kind != "dev" and .path == null) | .name' | sort -u)
updates=$(LC_ALL=C comm -13 <(git show "$base:Cargo.lock" | locked) <(locked < Cargo.lock) |
  while IFS=@ read -r name version; do
    if grep -qxF "$name" <<< "$direct"; then echo "$name $version"; fi
  done | listed)
echo "${updates:-indirect ones only}" > "$OUT/updates"

git switch --quiet --force-create release-next
take_unreleased CHANGELOG.md > "$OUT/unreleased.md"
prepared_section "$new" "$OUT/unreleased.md" "$OUT/updates" > "$OUT/section.md"
add_changelog . "$OUT/section.md" "$new" "${base#v}"
set_version . "$new"
git -c user.name='github-actions[bot]' -c user.email='41898282+github-actions[bot]@users.noreply.github.com' \
  -c commit.gpgsign=false commit --quiet --all --message "$(release_subject "$new")"

release_subject "$new" > "$OUT/title"
{
  echo "Everything that ships and has changed since $base, ready to release when you like. This stays up to date by itself until you merge it. Merging publishes nothing: your signed tag does."
  echo
  changelog_section CHANGELOG.md "$new" | trimmed | sed 's/^## /### /'
  echo
  echo "**To release**, merge this, then run on your machine:"
  echo
  echo '```sh'
  sign_steps "$new"
  echo '```'
  echo
  echo "Until $new is tagged, security fixes wait for it instead of releasing by themselves."
} > "$OUT/body.md"
printf 'ready=true\nversion=%s\n' "$new"
