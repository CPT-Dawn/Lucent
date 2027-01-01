# shellcheck shell=bash
# What security_release.sh and release_pr.sh share. Sourced, never run.
# What differs between repositories is in release_config.sh.

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=release_config.sh
source "$here/release_config.sh"

# A runner has no git identity, and a merge needs one as much as a commit does.
export GIT_AUTHOR_NAME='github-actions[bot]' GIT_COMMITTER_NAME='github-actions[bot]'
export GIT_AUTHOR_EMAIL='41898282+github-actions[bot]@users.noreply.github.com'
export GIT_COMMITTER_EMAIL=$GIT_AUTHOR_EMAIL

die() { echo "::error::$*" >&2; exit 1; }

# The newest vX.Y.Z tag. Pre-releases don't count.
latest_tag() {
  git tag --list 'v*' --sort=-v:refname | grep -Ex 'v[0-9]+\.[0-9]+\.[0-9]+' | head -n1 || true
}

# The day (in seconds) the release TAG was made.
made() { git for-each-ref --format='%(creatordate:unix)' "refs/tags/$1"; }

# An ordinary release goes out a week after the last one. Counted in days: the
# daily run comes a little before the hour at which it released a week ago.
due() { echo $((($(made "$1") / 86400 + 7) * 86400)); } # BASE

next_patch() { awk -F. '{ print $1 "." $2 "." $3 + 1 }' <<< "${1#v}"; }

# The version in DIR's Cargo.toml.
version_in() { sed -n '/^version = /{s/.*"\(.*\)".*/\1/p;q}' "$1/Cargo.toml"; }

older() { [ "$1" != "$2" ] && [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | head -n1)" = "$1" ]; }

# A lockfile on stdin as sorted name@version lines.
locked() { awk -F'"' '/^name = / { name = $2 } /^version = / && name { print name "@" $2; name = "" }' | LC_ALL=C sort; }

# Lines on stdin as "a, b, c", each once.
listed() { LC_ALL=C sort -u | paste -sd, | sed 's/,/, /g'; }

# The part of a version Cargo may not change on its own: 1 in 1.4.2, 0.9 in 0.9.3.
compat() { awk -F. '{ if ($1 > 0) print $1; else if ($2 > 0) print "0." $2; else print "0.0." $3 }' <<< "${1%%[-+]*}"; }

# What DIR's packages are built from, as "crate vX.Y.Z" lines. Dev-dependencies
# and other platforms don't count.
shipped_crates() {
  local target
  for target in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu; do
    cargo tree --quiet --locked --manifest-path "$1/$SHIPPED_CRATE" --edges normal,build \
      --target "$target" --prefix none | awk 'NF { print $1, $2 }' || exit 1
  done | LC_ALL=C sort -u
}

# Whether HEAD would ship something that the release BASE doesn't.
ships_something_new() { # BASE
  local base=$1 path paths=(.) changed old now before
  for path in "${UNSHIPPED[@]}"; do paths+=(":(exclude,glob)$path" ":(exclude,glob)$path/**"); done
  changed=$(git diff --name-only "$base" HEAD -- "${paths[@]}")
  [ -n "$changed" ] || return 1
  if grep -qvE '(^|/)Cargo\.lock$' <<< "$changed"; then return 0; fi
  # Only a lockfile moved, and it lists more than what ships.
  old=$(mktemp -d)/$APP
  git worktree add --quiet --detach "$old" "$base" || die "can't check out $base"
  before=$(shipped_crates "$old") || die "can't list what $base ships"
  now=$(shipped_crates .) || die "can't list what main ships"
  git worktree remove --force "$old"
  [ "$before" != "$now" ]
}

# The version HEAD should be released as: a breaking change makes it a major
# release, a feature a minor one. Squashed commits are bullets in the message.
next_version() { # BASE
  local messages
  messages=$(git log --format='%s%n%b' "$1..HEAD")
  if grep -qE '^([*-] )?[a-zA-Z]+(\([^)]*\))?!: |^BREAKING[ -]CHANGE: ' <<< "$messages" || also_major "$1"; then
    awk -F. '{ print $1 + 1 ".0.0" }' <<< "${1#v}"
  elif grep -qE '^feat(\([^)]*\))?: ' <<< "$(git log --format=%s "$1..HEAD")"; then
    awk -F. '{ print $1 "." $2 + 1 ".0" }' <<< "${1#v}"
  else
    next_patch "$1"
  fi
}

# Whether NEW needs the owner's yes, coming from BASE.
is_major() { [ "${1%%.*}" != "$(cut -d. -f1 <<< "${2#v}")" ]; } # NEW BASE

# Commits release NEW of everything in DIR, a checkout of main.
prepare_release() { # DIR NEW BASE
  local dir=$1 new=$2 base=$3 direct updates
  # The updated crates this project names itself, as "a 1.2.3, b 4.5.6".
  direct=$(cargo metadata --no-deps --format-version 1 --manifest-path "$dir/Cargo.toml" |
    jq -r '.packages[].dependencies[] | select(.kind != "dev" and .path == null) | .name' | sort -u)
  updates=$(LC_ALL=C comm -13 <(git show "$base:Cargo.lock" | locked) <(locked < "$dir/Cargo.lock") |
    while IFS=@ read -r name version; do
      if grep -qxF "$name" <<< "$direct"; then echo "$name $version"; fi
    done | listed)
  echo "${updates:-indirect ones only}" > "$OUT/updates"
  take_unreleased "$dir/CHANGELOG.md" > "$OUT/unreleased.md"
  (cd "$dir" && prepared_section "$new" "$OUT/unreleased.md" "$OUT/updates") > "$OUT/section.md"
  add_changelog "$dir" "$OUT/section.md" "$new" "${base#v}"
  set_version "$dir" "$new"
  git -C "$dir" -c commit.gpgsign=false commit --quiet --all --message "$(release_subject "$new")"
}

# set_version DIR NEW: Cargo.toml, Cargo.lock and the docs that name the version.
set_version() {
  local dir=$1 new=$2 old file
  old=$(version_in "$dir")
  sed -i "0,/^version = \"${old//./\\.}\"\$/s//version = \"$new\"/" "$dir/Cargo.toml"
  cargo update --quiet --workspace --manifest-path "$dir/Cargo.toml"
  for file in "${VERSIONED_DOCS[@]}"; do
    [[ -f "$dir/$file" ]] || continue # an older release may not have it
    sed -i -E "s/(^|[^0-9.])${old//./\\.}\b/\1$new/g" "$dir/$file"
  done
}

# The changelog section for VERSION, heading included.
changelog_section() { # FILE VERSION
  awk -v head="## [$2]" 'index($0, "## [") == 1 { on = index($0, head) == 1 } /^\[[^]]*\]: / { on = 0 } on' "$1"
}

# Drops blank lines from the start and the end of stdin.
trimmed() { sed '/./,$!d' | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}'; }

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

# Takes the lines of a released SECTION_FILE out of FILE's Unreleased section,
# and each heading that has nothing left under it.
drop_released() { # FILE SECTION_FILE
  awk -v section="$2" -v keep="$KEEP_UNRELEASED" '
    BEGIN { while ((getline line < section) > 0) released[line] = 1 }
    /^## \[?Unreleased\]?$/ { on = 1; gap = 0; part = ""; top = $0; if (keep == "yes") { print top; top = "" } next }
    on && /^## |^\[[^]]*\]: / { if (top == "") print ""; on = 0 }
    !on { print; next }
    /^#/ { part = $0; next }
    !NF { gap = 1; next }
    $0 in released { next }
    {
      if (top != "") { print top; top = ""; gap = 1 }
      if (part != "") { print "\n" part "\n"; part = "" } else if (gap) print ""
      gap = 0
      print
    }' "$1" > "$1.new"
  mv "$1.new" "$1"
}

# add_changelog DIR SECTION_FILE NEW PREVIOUS: puts the section above the
# previous release's, and adds the link this changelog keeps per version.
add_changelog() {
  local log=$1/CHANGELOG.md section=$2 new=$3 previous=$4
  grep -qF "## [$previous]" "$log" || die "$log has no section for $previous"
  trimmed < "$section" > "$section.trimmed"
  awk -v section="$section.trimmed" -v before="## [$previous]" '
    index($0, before) == 1 && !done {
      while ((getline line < section) > 0) print line
      print ""
      done = 1
    }
    { print }' "$log" > "$log.new"
  mv "$log.new" "$log"
  link_changelog "$log" "$new" "$previous"
}
