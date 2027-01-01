# shellcheck shell=bash disable=SC2034
# What is particular to Lucent in an automatic or prepared release.
# Sourced by release_lib.sh.

APP=Lucent
SHIPPED_CRATE=Cargo.toml
BUILD_WORKFLOW=release-bin.yml
# The AUR packages a release updates. lucent-git follows main by itself.
AUR_PACKAGES=(lucent lucent-bin)
VERSIONED_DOCS=()
# Changes to these never reach a package.
UNSHIPPED=(.github .githooks docs assets bench tests '*.md' deny.toml)
KEEP_UNRELEASED=yes

release_subject() { echo "chore(release): prepare for v$1"; }

# The changelog section of an automatic release. FIXES holds one advisory per
# line: id, title, crate, old version, new version. Empty when undoing.
automatic_section() { # VERSION FIXES
  echo "## [$1] - $(date -u +%F)"
  echo
  if [ ! -s "$2" ]; then
    echo "${BAD:?} is withdrawn: this is ${GOOD:?} again."
    return
  fi
  echo "An automatic security release. Nothing to change in your config."
  echo
  echo "### Security"
  echo
  awk -F'\t' '{ printf "- %s moves to %s (%s: %s).\n", $3, $5, $1, $2 }' "$2"
}

# The section of an ordinary release: what Unreleased says, else the updates.
prepared_section() { # VERSION UNRELEASED UPDATES
  echo "## [$1] - $(date -u +%F)"
  echo
  if [ -s "$2" ]; then
    cat "$2"
  elif [ -s "$3" ]; then
    echo "A maintenance release with updated dependencies. Nothing to change in your config."
    echo
    echo "### Changed"
    echo
    echo "- Updated dependencies: $(cat "$3")."
  else
    echo "A maintenance release: changes to the code only. Nothing to change in your config."
  fi
}

link_changelog() { # FILE NEW PREVIOUS
  sed -i "s|^\[$3\]: .*|[$2]: https://github.com/CPT-Dawn/Lucent/releases/tag/v$2\n&|" "$1"
}

# What makes a release a major one besides a breaking commit: returns 0 for yes
# and 1 for no, and anything else stops the release. BASE is the last release,
# HEAD is main. Lucent has no such rule.
also_major() { false; } # BASE
