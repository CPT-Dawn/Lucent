#!/usr/bin/env bash
# Plans an automatic release (docs: CONTRIBUTING.md, Releases). Publishes nothing.
#
#   security_release.sh plan             is a release due? Then commit it
#   security_release.sh undo v1.2.3      commit 1.2.3 again as a newer version
#   security_release.sh may-publish v1.2.4 SHA   fails when that release is no
#                                        longer the next one (a late re-run)
#   security_release.sh merge-back v1.2.4   on main: record a release made here
#
# plan takes the first of these that applies:
#   1. main already has a version that isn't tagged: the owner merged the release
#      pull request. main is released as it is.
#   2. The last release has a known vulnerability and main has the fix. The
#      release is the last one plus main's versions of the crates RustSec flags,
#      and nothing else that is unreleased on main.
#   3. Something that ships has changed, and the last release is a week old (or
#      NOW is true). All of main is released, unless that is a major version:
#      those wait for the owner to merge the release pull request.
#
# plan and undo work in a worktree and write to OUT: notes.md and tag.txt. They
# print key=value lines for GITHUB_OUTPUT:
#   action   release, hold (a person is needed: see reason) or none
#   kind     security, ordinary or undo
#   version, tag, base, sha   the release, when there is one
set -euo pipefail
# shellcheck source=release_lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/release_lib.sh"

OUT=${OUT:-$(mktemp -d)}
REPO=${GITHUB_REPOSITORY:-CPT-Dawn/$APP}
RUN_URL=${RUN_URL:-https://github.com/$REPO/actions}
NOW=${NOW:-false}
MAX_PER_WEEK=3
MERGE_IT="Merge the release pull request"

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
  describe "$tree" "$new"
}

# Writes the tag's message and the end of the notes for the release NEW that is
# TREE's commit, and prints the outputs.
describe() { # TREE NEW
  local tree=$1 new=$2
  {
    echo "$APP $new"
    echo
    echo "Released automatically by GitHub Actions. Not signed by the maintainer."
    echo
    cat "$OUT/trailers"
    echo "Run: $RUN_URL"
  } > "$OUT/tag.txt"
  cat >> "$OUT/notes.md" <<NOTES

It was built, tested and installed on a clean Arch system by [this run]($RUN_URL). Its tag isn't signed: GitHub's build attestation takes that place. To check that a download came from this repository's release workflow:

\`\`\`sh
gh attestation verify FILE --repo $REPO --signer-workflow $REPO/.github/workflows/$BUILD_WORKFLOW --source-ref refs/heads/main
\`\`\`
NOTES
  printf 'version=%s\ntag=v%s\nsha=%s\n' "$new" "$new" "$(git -C "$tree" rev-parse HEAD)"
}

# The notes of an ordinary release: its changelog section without the heading.
ordinary_notes() { # DIR NEW
  changelog_section "$1/CHANGELOG.md" "$2" | tail -n +2 | trimmed > "$OUT/notes.md"
  [ -s "$OUT/notes.md" ] || finish hold "the changelog on main has no section for $2. Add it, and $2 releases itself."
  : > "$OUT/trailers"
}

# Whether the owner merged the release pull request that gave main its version.
# Only main's history and GitHub's own record count, not what a commit says.
owner_merged_it() {
  local commit number by
  commit=$(git log -1 --first-parent --format=%H -G'^version = ' -- Cargo.toml)
  number=$(gh api "repos/$REPO/commits/$commit/pulls" --jq '[.[] | select(.merged_at != null and .head.ref == "release-next" and .head.repo.full_name == .base.repo.full_name)][0].number // empty') ||
    die "can't read which pull request $commit came from"
  [ -n "$number" ] || return 1
  by=$(gh api "repos/$REPO/pulls/$number" --jq .merged_by.login) || die "can't read who merged #$number"
  [ "$by" = "${REPO%%/*}" ]
}

# Holds the release when main's dependencies are worse than the last release's.
audit_main() { # BASE TREE_OF_BASE
  local had has worse
  had=$(vulnerabilities "$2")
  has=$(vulnerabilities .)
  worse=$(LC_ALL=C comm -13 <(cut -f1,3 <<< "$had" | LC_ALL=C sort -u) <(cut -f1,3 <<< "$has" | LC_ALL=C sort -u) | tr '\t' ' ' | paste -sd',')
  [ -z "$worse" ] || finish hold "main has a vulnerability that $1 doesn't: $worse."
  cargo deny --config deny.toml --manifest-path "$SHIPPED_CRATE" check bans licenses sources >&2 ||
    finish hold "cargo-deny refuses main's dependencies (bans, licenses or sources)."
}

# main has a version that isn't tagged yet: release that commit.
release_main() { # BASE TREE_OF_BASE
  local base=$1 new
  new=$(version_in .)
  if older "$new" "${base#v}"; then
    finish hold "main is still at $new although $base is out. Re-run the job that brings $base back to main."
  fi
  if is_major "$new" "$base"; then
    owner_merged_it || finish hold "$new is a major version, and it didn't reach main through a release pull request that the owner merged. Release it by hand (CONTRIBUTING.md, Releases)."
  elif is_major "$(next_version "$base")" "$base"; then
    finish hold "main is at $new, but it has a breaking change since $base. Give it a major version and release it by hand (CONTRIBUTING.md, Releases)."
  fi
  audit_main "$base" "$2"
  ordinary_notes . "$new"
  echo "kind=ordinary"
  describe . "$new"
  finish release "$new is on main and isn't released yet"
}

# Releases all of main, when it is time. URGENT says why it can't wait for the
# week to end: a vulnerability that a new lockfile alone doesn't fix.
release_ordinary() { # BASE TREE_OF_BASE [URGENT]
  local base=$1 shipped=$2 urgent=${3:-} new tree author worse
  if [ -n "$urgent" ]; then
    worse=$(vulnerabilities . | cut -f1-3 | tr '\t' ' ' | paste -sd',')
    [ -z "$worse" ] || finish hold "$urgent main still has $worse."
  fi
  git merge-base --is-ancestor "$base" HEAD || finish hold "$base isn't part of main. Re-run the job that brings it back."
  ships_something_new "$base" || finish none "nothing that ships has changed since $base"
  new=$(next_version "$base")
  if undid_a_release "$base"; then
    finish hold "$base undid a release, so automatic releases are paused. $MERGE_IT to start them again with $new, once main no longer has what was bad."
  fi
  if is_major "$new" "$base"; then
    [ -z "$urgent" ] || finish hold "$urgent The fix is in $new, a major version. $MERGE_IT to release it."
    finish none "$new is a major version and waits for the owner to merge the release pull request"
  fi
  if [ -z "$urgent" ] && [ "$NOW" != true ] && [ "$(date +%s)" -lt "$(due "$base")" ]; then
    finish none "$new waits until $base is a week old, on $(date -u -d "@$(due "$base")" +%F)"
  fi
  too_many
  if author=$(git log -1 --format=%ae origin/release-next 2> /dev/null) && [ "$author" != "$GIT_AUTHOR_EMAIL" ]; then
    finish hold "someone has changed the release pull request by hand. $MERGE_IT to release $new as it says there, or delete its branch release-next."
  fi
  audit_main "$base" "$shipped"

  tree=$(mktemp -d)/$APP
  git worktree add --quiet --detach "$tree" HEAD
  prepare_release "$tree" "$new" "$base"
  ordinary_notes "$tree" "$new"
  echo "kind=ordinary"
  describe "$tree" "$new"
  finish release "$new has what changed since $base"
}

undid_a_release() { grep -q '^Undoes: ' <<< "$(git for-each-ref --format='%(contents)' "refs/tags/$1")"; } # TAG

# Stops here when the AUR has had enough releases for a week.
too_many() {
  local recent
  recent=$(git for-each-ref --format='%(creatordate:unix) %(contents)' 'refs/tags/v*' |
    awk -v since="$(($(date +%s) - 7 * 86400))" '/^[0-9]+ / { day = $1 } /^Released automatically/ && day > since { n++ } END { print n + 0 }')
  [ "$recent" -lt "$MAX_PER_WEEK" ] || finish hold "there were already $recent automatic releases in the last 7 days."
}

plan() {
  local base found tree crate old id title new stray
  base=$(latest_tag)
  [ -n "$base" ] || finish none "nothing has been released yet"
  tree=$(mktemp -d)/$APP
  echo "base=$base"
  git worktree add --quiet --detach "$tree" "$base"
  if [ "v$(version_in .)" != "$base" ]; then release_main "$base" "$tree"; fi

  found=$(vulnerabilities "$tree")
  [ -n "$found" ] || release_ordinary "$base" "$tree"
  say "$base ships:"; say "$found"
  if undid_a_release "$base"; then
    finish hold "$base has a known vulnerability, but it undid a release, so automatic releases are paused. $MERGE_IT to start them again, once main no longer has what was bad."
  fi
  too_many

  # Move each flagged crate to the version main has.
  : > "$OUT/fixes.tsv"
  while IFS=$'\t' read -r crate old id title; do
    new=$(version_on_main "$crate" "$old")
    if [ -z "$new" ]; then
      release_ordinary "$base" "$tree" "$base has $id in $crate $old, which needs more than a new lockfile version."
    fi
    if ! older "$old" "$new"; then
      say "$id in $crate $old has no fix on main yet"
      release_ordinary "$base" "$tree"
    fi
    printf '%s\t%s\t%s\t%s\t%s\n' "$id" "$title" "$crate" "$old" "$new" >> "$OUT/fixes.tsv"
  done <<< "$found"
  while IFS=$'\t' read -r crate old new; do
    # An earlier crate may have brought this one along.
    grep -qxF "$crate@$old" <<< "$(locked < "$tree/Cargo.lock")" || continue
    cargo update --quiet --manifest-path "$tree/Cargo.toml" -p "$crate@$old" --precise "$new" ||
      release_ordinary "$base" "$tree" "$base has a vulnerability in $crate $old, which can't move to $new without other changes."
  done < <(cut -f3-5 "$OUT/fixes.tsv" | sort -u)

  # Companions come along (zbus brings zbus_macros). Each must be a version
  # main has too, so nothing ships that main never tested.
  while read -r stray; do
    new=$(version_on_main "${stray%@*}" "${stray#*@}")
    [ -n "$new" ] && cargo update --quiet --manifest-path "$tree/Cargo.toml" -p "$stray" --precise "$new" || true
  done < <(strays "$tree" "$base")
  stray=$(strays "$tree" "$base" | paste -sd' ')
  [ -z "$stray" ] || release_ordinary "$base" "$tree" "The fix for $base alone would bring versions main never tested ($stray)."
  [ "$(git -C "$tree" diff --name-only)" = Cargo.lock ] || die "the update changed more than Cargo.lock"

  found=$(vulnerabilities "$tree" | cut -f1-3 | tr '\t' ' ' | paste -sd',')
  [ -z "$found" ] || release_ordinary "$base" "$tree"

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
  echo "kind=security"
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
  echo "kind=undo"
  release_commit "$tree" "$new" "${bad#v}"
  finish release "$good ships again in place of $bad"
}

# Releases don't overlap, but an old run can be started again after a newer one.
may_publish() { # TAG SHA
  local tag=$1 sha=$2 newest have
  newest=$(latest_tag)
  if [ -n "$newest" ] && older "${tag#v}" "${newest#v}"; then die "$newest is out, so $tag would take users back. Nothing was published."; fi
  if have=$(git rev-parse --quiet --verify "refs/tags/$tag^{commit}") && [ "$have" != "$sha" ]; then
    die "$tag is already another commit ($have). Nothing was published."
  fi
}

# On a checkout of main: makes the tag part of main's history, so that git
# describe, git-cliff and the next version all know about it. main's own code
# and lockfile stay as they are; only the version and the changelog change.
merge_back() {
  local tag=$1 new=${1#v} previous section
  if git merge-base --is-ancestor "$tag" HEAD; then say "$tag is part of main already"; return; fi
  git merge --quiet --strategy ours --no-ff --no-commit "$tag"
  previous=$(grep -o '^## \[[0-9][^]]*\]' CHANGELOG.md | head -n1 | tr -d '#[] ')
  section=$(mktemp)
  changelog_section <(git show "$tag:CHANGELOG.md") "$new" > "$section"
  [ -s "$section" ] || die "$tag has no changelog section"
  # main has it already when the release pull request was merged meanwhile.
  if ! grep -qF "## [$new]" CHANGELOG.md; then add_changelog . "$section" "$new" "$previous"; fi
  drop_released CHANGELOG.md "$section"
  if older "$(version_in .)" "$new"; then set_version . "$new"; fi
  git add --all
  commit_in . "chore(release): bring $tag back to main"
}

case "${1:-}" in
  plan) plan ;;
  undo) undo "${2:?a tag}" ;;
  may-publish) may_publish "${2:?a tag}" "${3:?a commit}" ;;
  merge-back) merge_back "${2:?a tag}" ;;
  *) sed -n '2,/^set -euo/s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac
