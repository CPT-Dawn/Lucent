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
