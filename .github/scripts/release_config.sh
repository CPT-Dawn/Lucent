# shellcheck shell=bash disable=SC2034
# What is particular to Lucent in an automatic or prepared release.
# Sourced by release_lib.sh.

APP=Lucent
SHIPPED_CRATE=Cargo.toml
BUILD_WORKFLOW=release-bin.yml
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

# The section of a prepared release: what Unreleased says, else the updates.
prepared_section() { # VERSION UNRELEASED UPDATES
  echo "## [$1] - $(date -u +%F)"
  echo
  if [ -s "$2" ]; then
    cat "$2"
  else
    echo "A maintenance release with updated dependencies. Nothing to change in your config."
    echo
    echo "### Changed"
    echo
    echo "- Updated dependencies: $(cat "$3")."
  fi
}

link_changelog() { # FILE NEW PREVIOUS
  sed -i "s|^\[$3\]: .*|[$2]: https://github.com/CPT-Dawn/Lucent/releases/tag/v$2\n&|" "$1"
}

# Publishing the GitHub release, not the tag, starts the builds here.
sign_steps() { # VERSION
  echo "git fetch origin"
  echo "git tag -s v$1 -m \"Lucent $1\" origin/main"
  echo "git push origin v$1"
  echo "git show v$1:CHANGELOG.md | sed -n '/^## \[$1\]/,/^## \[/{//!p}' |"
  echo "  gh release create v$1 --verify-tag --title \"Lucent $1\" --notes-file -"
}
