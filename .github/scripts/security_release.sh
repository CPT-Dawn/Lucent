#!/usr/bin/env bash
# Plans an automatic security release (docs: CONTRIBUTING.md, Releases). Publishes nothing.
#
#   security_release.sh plan             is the last release vulnerable, and is
#                                        the fix on main? Then commit the release
#   security_release.sh undo v1.2.3      commit 1.2.3 again as a newer version
#   security_release.sh merge-back v1.2.4   on main: record a release made here
#
# A security release is the last release plus the versions main already uses of
# the crates RustSec flags. Nothing else that is unreleased on main is in it.
#
# plan and undo work in a worktree and write to OUT: notes.md and tag.txt. They
# print key=value lines for GITHUB_OUTPUT:
#   action   release, hold (a person is needed: see reason) or none
#   version, tag, base, sha   the release, when there is one
set -euo pipefail
# shellcheck source=release_lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/release_lib.sh"

OUT=${OUT:-$(mktemp -d)}
REPO=${GITHUB_REPOSITORY:-CPT-Dawn/$APP}
RUN_URL=${RUN_URL:-https://github.com/$REPO/actions}
MAX_PER_WEEK=3

say() { echo "$*" >&2; }
finish() { # ACTION REASON
  say "$1: $2"
  printf 'action=%s\nreason=%s\n' "$1" "$2"
  exit 0
}

# Vulnerabilities in what DIR's packages ship, one per line, tab separated:
# crate, version, advisory, title. Dev-dependencies and other platforms don't
# count, nor do advisories that are only notices (unmaintained, yanked, unsound).
# main's deny.toml decides what is ignored.
vulnerabilities() {
  local dir=$1 log status=0
  log=$(mktemp)
  cargo deny --config deny.toml --manifest-path "$dir/$SHIPPED_CRATE" --exclude-dev \
    -t x86_64-unknown-linux-gnu -t aarch64-unknown-linux-gnu \
    --format json check advisories 2> "$log" > /dev/null || status=$?
  # Without its summary line, the audit didn't run to the end.
  if ! jq -eRn '[inputs | fromjson? | select(.type == "summary")] | length > 0' "$log" > /dev/null; then
    cat "$log" >&2
    die "the audit of $dir failed (exit $status)"
  fi
  jq -rR 'fromjson? | select(.type == "diagnostic" and .fields.code == "vulnerability")
    | [.fields.graphs[0].Krate.name, .fields.graphs[0].Krate.version, .fields.advisory.id,
       (.fields.advisory.title | gsub("[`@<>|*_\\[\\]\\\\[:cntrl:]]"; ""))] | @tsv' "$log" | LC_ALL=C sort -u
}

# The version main has of NAME that Cargo could move OLD to.
version_on_main() { # NAME OLD
  local have
  while read -r have; do
    if [ "$(compat "$have")" = "$(compat "$2")" ]; then echo "$have"; return; fi
  done < <(locked < Cargo.lock | sed -n "s/^$1@//p" | sort -rV)
}

commit_in() { # DIR MESSAGE
  git -C "$1" -c commit.gpgsign=false commit --quiet --all --message "$2"
}

# A release keeps its own code but takes main's workflow files: GITHUB_TOKEN may
# only push ones that a branch has, and an older release's are on none. No
# package contains them.
workflows_from_main() { # TREE
  local main
  main=$(git rev-parse HEAD)
  git -C "$1" rm -r --quiet --ignore-unmatch .github/workflows
  git -C "$1" checkout --quiet "$main" -- .github/workflows
}

# Bumps the version in TREE, writes its changelog section and commits both.
release_commit() { # TREE NEW PREVIOUS
  local tree=$1 new=$2 previous=$3
  set_version "$tree" "$new"
  (cd "$tree" && automatic_section "$new" "$OUT/fixes.tsv") > "$OUT/section.md"
  [ -s "$OUT/section.md" ] || die "the changelog section is empty"
  add_changelog "$tree" "$OUT/section.md" "$new" "$previous"
  cargo metadata --locked --format-version 1 --manifest-path "$tree/Cargo.toml" > /dev/null
  commit_in "$tree" "$(release_subject "$new")"
  {
    echo "$APP $new"
    echo
    echo "Released automatically by GitHub Actions. Not signed by the maintainer."
    echo
    cat "$OUT/trailers"
    echo "Run: $RUN_URL"
  } > "$OUT/tag.txt"
  cat >> "$OUT/notes.md" <<NOTES

It was built, tested and installed on a clean Arch system by [this run]($RUN_URL). The maintainer's own releases have a signed tag; this one doesn't. To check that a download came from this repository's release workflow:

\`\`\`sh
gh attestation verify FILE --repo $REPO --signer-workflow $REPO/.github/workflows/$BUILD_WORKFLOW --source-ref refs/heads/main
\`\`\`
NOTES
  printf 'version=%s\ntag=v%s\nsha=%s\n' "$new" "$new" "$(git -C "$tree" rev-parse HEAD)"
}

plan() {
  local base found tree crate old id title new stray recent
  base=$(latest_tag)
  [ -n "$base" ] || finish none "nothing has been released yet"
  tree=$(mktemp -d)/$APP
  git worktree add --quiet --detach "$tree" "$base"
  echo "base=$base"

  found=$(vulnerabilities "$tree")
  [ -n "$found" ] || finish none "$base has no known vulnerability"
  say "$base ships:"; say "$found"

  # Guards, before any work.
  if grep -q '^Undoes: ' <<< "$(git for-each-ref --format='%(contents)' "refs/tags/$base")"; then
    finish hold "$base undid a release, so automatic releases are paused until you release the next version yourself."
  fi
  if [ "v$(version_in .)" != "$base" ]; then
    finish hold "main is already at $(version_in .), which isn't tagged. Sign that release; it takes the fix with it if main has it."
  fi
  recent=$(git for-each-ref --format='%(creatordate:unix) %(contents)' 'refs/tags/v*' |
    awk -v since="$(($(date +%s) - 7 * 86400))" '/^[0-9]+ / { day = $1 } /^Released automatically/ && day > since { n++ } END { print n + 0 }')
  if [ "$recent" -ge "$MAX_PER_WEEK" ]; then
    finish hold "there were already $recent automatic releases in the last 7 days."
  fi

  # Move each flagged crate to the version main has.
  : > "$OUT/fixes.tsv"
  while IFS=$'\t' read -r crate old id title; do
    new=$(version_on_main "$crate" "$old")
    if [ -z "$new" ]; then
      finish hold "$id in $crate $old needs more than a new lockfile version, so the release is yours to make."
    fi
    if ! older "$old" "$new"; then
      finish none "$id in $crate $old has no fix on main yet"
    fi
    printf '%s\t%s\t%s\t%s\t%s\n' "$id" "$title" "$crate" "$old" "$new" >> "$OUT/fixes.tsv"
  done <<< "$found"
  while IFS=$'\t' read -r crate old new; do
    # An earlier crate may have brought this one along.
    grep -qxF "$crate@$old" <<< "$(locked < "$tree/Cargo.lock")" || continue
    cargo update --quiet --manifest-path "$tree/Cargo.toml" -p "$crate@$old" --precise "$new" ||
      finish hold "$crate can't move from $old to $new in $base without other changes, so the release is yours to make."
  done < <(cut -f3-5 "$OUT/fixes.tsv" | sort -u)

  # Companions come along (zbus brings zbus_macros). Each must be a version
  # main has too, so nothing ships that main never tested.
  while read -r stray; do
    new=$(version_on_main "${stray%@*}" "${stray#*@}")
    [ -n "$new" ] && cargo update --quiet --manifest-path "$tree/Cargo.toml" -p "$stray" --precise "$new" || true
  done < <(strays "$tree" "$base")
  stray=$(strays "$tree" "$base" | paste -sd' ')
  [ -z "$stray" ] || finish hold "the fix would bring versions main never tested ($stray), so the release is yours to make."
  [ "$(git -C "$tree" diff --name-only)" = Cargo.lock ] || die "the update changed more than Cargo.lock"

  found=$(vulnerabilities "$tree" | cut -f1-3 | tr '\t' ' ' | paste -sd',')
  [ -z "$found" ] || finish none "main still has $found"

  workflows_from_main "$tree"
  commit_in "$tree" "fix(deps): update $(cut -f3 "$OUT/fixes.tsv" | listed) for $(cut -f1 "$OUT/fixes.tsv" | listed)

$(cut -f1,2 "$OUT/fixes.tsv" | sed 's/\t/: /')"
  echo "Fixes: $(cut -f1 "$OUT/fixes.tsv" | sort -u | paste -sd' ')" > "$OUT/trailers"
  {
    echo "**Automatic security release.** This is ${base#v} with only these packages updated. Nothing else that is unreleased on \`main\` is in it."
    echo
    echo "| Package | Update | Fixes |"
    echo "| --- | --- | --- |"
    awk -F'\t' '{ printf "| %s | %s → %s | [%s](https://rustsec.org/advisories/%s.html): %s |\n", $3, $4, $5, $1, $1, $2 }' "$OUT/fixes.tsv"
  } > "$OUT/notes.md"
  release_commit "$tree" "$(next_patch "$base")" "${base#v}"
  finish release "$base ships $(cut -f1 "$OUT/fixes.tsv" | sort -u | paste -sd' '), fixed on main"
}

# Versions in TREE's lockfile that are neither in the release BASE nor on main.
strays() { # TREE BASE
  locked < "$1/Cargo.lock" |
    LC_ALL=C comm -23 - <(git show "$2:Cargo.lock" | locked) |
    LC_ALL=C comm -23 - <(locked < Cargo.lock)
}

undo() {
  local good=$1 bad tree new
  bad=$(latest_tag)
  [[ "$good" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "'$good' doesn't look like v1.2.3"
  git rev-parse --quiet --verify "refs/tags/$good" > /dev/null || die "there is no release $good"
  older "${good#v}" "${bad#v}" || die "$good isn't older than $bad"
  tree=$(mktemp -d)/$APP
  git worktree add --quiet --detach "$tree" "$good"
  echo "base=$good"
  git -C "$tree" checkout --quiet "$bad" -- CHANGELOG.md
  workflows_from_main "$tree"
  commit_in "$tree" "fix: ship ${good#v} again in place of ${bad#v}"
  : > "$OUT/fixes.tsv"
  GOOD=${good#v} BAD=${bad#v}
  export GOOD BAD
  echo "Undoes: $bad" > "$OUT/trailers"
  echo "**${bad#v} is withdrawn.** This is ${good#v} again under a newer version, so that updates move you back to it. Any security fix that came with ${bad#v} is gone until the next release." > "$OUT/notes.md"
  new=$(next_patch "$bad")
  release_commit "$tree" "$new" "${bad#v}"
  finish release "$good ships again in place of $bad"
}

# On a checkout of main: makes the tag part of main's history, so that git
# describe, git-cliff and the next version all know about it. main's own code
# and lockfile stay as they are; only the version and the changelog change.
merge_back() {
  local tag=$1 new=${1#v} previous section
  git merge --quiet --strategy ours --no-ff --no-commit "$tag"
  previous=$(grep -o '^## \[[0-9][^]]*\]' CHANGELOG.md | head -n1 | tr -d '#[] ')
  section=$(mktemp)
  changelog_section <(git show "$tag:CHANGELOG.md") "$new" > "$section"
  [ -s "$section" ] || die "$tag has no changelog section"
  add_changelog . "$section" "$new" "$previous"
  if older "$(version_in .)" "$new"; then set_version . "$new"; fi
  git add --all
  commit_in . "chore(release): bring $tag back to main"
}

case "${1:-}" in
  plan) plan ;;
  undo) undo "${2:?a tag}" ;;
  merge-back) merge_back "${2:?a tag}" ;;
  *) sed -n '2,/^set -euo/s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac
