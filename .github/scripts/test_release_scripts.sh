#!/usr/bin/env bash
# Tests security_release.sh, release_pr.sh and release_issues.sh on a scratch
# project: what gets released, what doesn't, what main looks like afterwards, and
# what the owner is told. Needs cargo, jq
# and crates.io. The advisories are made up (a stand-in cargo-deny).
#
#   test_release_scripts.sh
set -euo pipefail

scripts=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
export HOME="$work" GIT_CONFIG_NOSYSTEM=1
git() { command git -c user.name=T -c user.email=t@example.com "$@"; }
failures=0
check() { # DESCRIPTION COMMAND...
  local what=$1
  shift
  if "$@" > /dev/null 2>&1; then echo "ok:   $what"; else echo "FAIL: $what"; failures=$((failures + 1)); fi
}
refute() { # DESCRIPTION COMMAND...
  local what=$1
  shift
  if "$@" > /dev/null 2>&1; then echo "FAIL: $what"; failures=$((failures + 1)); else echo "ok:   $what"; fi
}

# Stands in for GitHub: who merged the pull request of commit $MERGED_COMMIT.
mkdir "$work/bin"
cat > "$work/bin/gh" <<'STUB'
#!/usr/bin/env bash
case "$2" in
  */commits/"${MERGED_COMMIT:-none}"/pulls) json='[{"number": 7, "merged_at": "now", "head": {"ref": "'${MERGED_BRANCH:-release-next}'", "repo": {"full_name": "'${MERGED_FROM:-owner/scratch}'"}}, "base": {"repo": {"full_name": "owner/scratch"}}}]' ;;
  */commits/*/pulls) json='[]' ;;
  */pulls/7) json='{"merged_by": {"login": "'${MERGED_BY:-owner}'"}}' ;;
  *) echo "unexpected: gh $*" >&2; exit 1 ;;
esac
jq -r "$4" <<< "$json"
STUB
chmod +x "$work/bin/gh"
export GITHUB_REPOSITORY=owner/scratch

# Flags every itoa up to 1.0.$BAD_PATCH in the lockfile next to the manifest.
cat > "$work/bin/cargo-deny" <<'STUB'
#!/usr/bin/env bash
args=$*
while [ $# -gt 0 ]; do [ "$1" = --manifest-path ] && manifest=$2; shift; done
case " $args " in *" bans "*) exit "${BAD_LICENSE:-0}" ;; esac
[ "${BREAK_AUDIT:-}" ] && { echo '{"type":"log"}' >&2; exit 1; }
found=$(awk -F'"' '/^name = /{n=$2} /^version = /&&n=="itoa"{print $2}' "$(dirname "$manifest")/Cargo.lock")
status=0
if [ "${found##*.}" -le "${BAD_PATCH:-0}" ]; then
  status=1
  echo "{\"type\":\"diagnostic\",\"fields\":{\"code\":\"vulnerability\",\"graphs\":[{\"Krate\":{\"name\":\"itoa\",\"version\":\"$found\"}}],\"advisory\":{\"id\":\"RUSTSEC-0000-0001\",\"title\":\"Bad \`digits\`\"}}}" >&2
fi
echo '{"type":"summary","fields":{}}' >&2
exit $status
STUB
chmod +x "$work/bin/cargo-deny"
export PATH="$work/bin:$PATH"

# A 1.0.0 released today using itoa 1.0.5, then a main with an unreleased feature
# and itoa 1.0.10.
project() {
  rm -rf "$work/project"
  mkdir -p "$work/project/src" "$work/project/.github"/{scripts,workflows}
  cd "$work/project"
  git init --quiet --initial-branch main
  # Like a runner: nobody has told git who they are.
  git config user.useConfigOnly true
  printf '[package]\nname = "scratch"\nversion = "1.0.0"\nedition = "2021"\n\n[dependencies]\nitoa = "1"\n' > Cargo.toml
  echo 'fn main() {}' > src/main.rs
  printf '# Changelog\n\n## [1.0.0] - 2026-01-01\n\n- First.\n' > CHANGELOG.md
  echo 'Install v1.0.0, not 11.0.0.' > README.md
  echo /target > .gitignore
  touch deny.toml
  echo old | tee .github/workflows/ci.yml > .github/workflows/gone.yml
  cp "$scripts"/{release_lib,security_release,release_pr,release_issues}.sh .github/scripts/
  cat > .github/scripts/release_config.sh <<'CONFIG'
APP=Scratch SHIPPED_CRATE=Cargo.toml BUILD_WORKFLOW=release.yml KEEP_UNRELEASED=no
VERSIONED_DOCS=(README.md docs/newer.md)
UNSHIPPED=(.github '*.md')
release_subject() { echo "chore(release): v$1"; }
automatic_section() { printf '## [%s] - now\n\n- Automatic.\n' "$1"; }
prepared_section() { printf '## [%s] - now\n\n' "$1"; cat "$2" "$3"; }
link_changelog() { :; }
also_major() { ! git diff --quiet "$1" HEAD -- protocol; }
CONFIG
  cargo generate-lockfile --quiet
  cargo update --quiet -p itoa --precise 1.0.5
  git add -A
  git commit --quiet -m "feat: first"
  GIT_COMMITTER_DATE=${RELEASED:-$(date -u +%FT%TZ)} git tag -a v1.0.0 -m "Scratch 1.0.0"
  echo '// unreleased' > src/feature.rs
  echo new > .github/workflows/ci.yml
  rm .github/workflows/gone.yml
  git add -A
  git commit --quiet -m "feat: unreleased work"
  cargo update --quiet -p itoa --precise 1.0.10
  git commit --quiet -am "fix(deps): update itoa"
}
run() { # SCRIPT ARGS...: writes what the script printed to $work/out
  local script=.github/scripts/$1
  shift
  rm -rf "$work/plan"
  mkdir "$work/plan"
  OUT="$work/plan" "$script" "$@" > "$work/out" 2> "$work/err"
}
value() { sed -n "s/^$1=//p" "$work/out"; }
says() { [ "$(value "$1")" = "$2" ]; }
itoa_in() { [ "$(git show "$1:Cargo.lock" | awk -F'"' '/^name = /{n=$2} /^version = /&&n=="itoa"{print $2}')" = "$2" ]; }

project
run security_release.sh plan
check "a release of today stays" says action none

BAD_PATCH=12 run security_release.sh plan
check "nothing is released while main has no fix" says action none

export BAD_PATCH=7
run security_release.sh plan
sha=$(value sha)
check "a fix on main is released" says action release
check "as the next patch version" says tag v1.0.1
check "with main's version of the crate" itoa_in "$sha" 1.0.10
refute "without the unreleased feature" git cat-file -e "$sha:src/feature.rs"
check "changing only what a release changes" test "$(git diff --name-only v1.0.0 "$sha" | paste -sd' ')" = ".github/workflows/ci.yml .github/workflows/gone.yml CHANGELOG.md Cargo.lock Cargo.toml README.md"
check "with main's workflow files, which GitHub insists on" git diff --quiet main "$sha" -- .github/workflows
check "docs name the new version, and only it" test "$(git show "$sha:README.md")" = "Install v1.0.1, not 11.0.0."
check "the tag says it is automatic" grep -q '^Released automatically .* Not signed' "$work/plan/tag.txt"
check "the notes carry no markup from the advisory" grep -q 'Bad digits' "$work/plan/notes.md"

git tag -a v1.0.1 -F "$work/plan/tag.txt" "$sha"
run security_release.sh merge-back v1.0.1
check "main takes the new version" grep -q '^version = "1.0.1"' Cargo.toml
check "main keeps the feature" test -f src/feature.rs
check "main's history has the tag" git merge-base --is-ancestor v1.0.1 HEAD
check "main's changelog lists it once" test "$(grep -c '^## \[1.0.1\]' CHANGELOG.md)" = 1
run security_release.sh plan
check "the same fix isn't released twice" says action none

run release_pr.sh
check "the feature is prepared for the next release" says ready true
check "as a minor version" says version 1.1.0
git switch --quiet main

run security_release.sh undo v1.0.0
sha=$(value sha)
check "undoing makes a newer version" says tag v1.0.2
check "with the older crate" itoa_in "$sha" 1.0.5
check "and main's workflow files" git diff --quiet main "$sha" -- .github/workflows
check "and keeps the withdrawn release in the changelog" grep -q '^## \[1.0.1\]' <(git show "$sha:CHANGELOG.md")
git tag -a v1.0.2 -F "$work/plan/tag.txt" "$sha"
run security_release.sh merge-back v1.0.2
run security_release.sh plan
check "after an undo, automatic releases pause" says action hold

run release_pr.sh
git switch --quiet main
git merge --quiet --squash release-next
git commit --quiet -m "chore(release): v1.1.0 (#7)"
run security_release.sh plan
check "until the release pull request is merged" says tag v1.1.0

project
for n in 1 2 3; do
  git tag -a "v0.0.$n" -m "Scratch" -m "Released automatically by GitHub Actions."
done
run security_release.sh plan
check "a fourth automatic release in a week is held" says action hold

project
sed -i 's/^itoa = "1"/itoa = "0.4"/' Cargo.toml
cargo update --quiet
git commit --quiet -am "fix(deps)!: another itoa"
run security_release.sh plan
check "a fix that only a major version has is held" says action hold
check "and the reason says what to do" grep -q 'Merge the release pull request' "$work/out"

project
sed -i 's/^itoa = "1"/itoa = "0.4"/' Cargo.toml
cargo update --quiet
git commit --quiet -am "fix(deps): another itoa"
run security_release.sh plan
check "a fix that needs more than the lockfile releases main that day" says tag v1.1.0

project
refute "an audit that breaks is an error, not a pass" env BREAK_AUDIT=1 OUT="$work/plan" .github/scripts/security_release.sh plan

# Ordinary releases. Nothing is vulnerable from here on, unless a test says so.
unset BAD_PATCH
RELEASED="$(date -u -d '8 days ago' +%FT%TZ)"
export RELEASED

project
run security_release.sh plan
sha=$(value sha)
check "main is released once the last release is a week old" says tag v1.1.0
check "as an ordinary release" says kind ordinary
check "with everything on main" git cat-file -e "$sha:src/feature.rs"
check "as one commit on top of main" test "$(git rev-parse "$sha^")" = "$(git rev-parse main)"
check "that changes only the version and the changelog" test "$(git diff --name-only main "$sha" | paste -sd' ')" = "CHANGELOG.md Cargo.lock Cargo.toml README.md"
check "its tag counts as automatic" grep -q '^Released automatically' "$work/plan/tag.txt"
check "its notes say how to verify it" grep -q 'gh attestation verify' "$work/plan/notes.md"
check "main itself is untouched" test -z "$(git status --porcelain)"

# While it is built and tested, more lands on main.
printf '# Changelog\n\n## Unreleased\n\n### Fixed\n\n- Later.\n\n## [1.0.0] - 2026-01-01\n\n- First.\n' > CHANGELOG.md
echo '// later' > src/later.rs
git add -A
git commit --quiet -m "fix: later"
later=$(git rev-parse HEAD)
git tag -a v1.1.0 -F "$work/plan/tag.txt" "$sha"
run security_release.sh merge-back v1.1.0
check "main takes an ordinary release back" grep -q '^version = "1.1.0"' Cargo.toml
check "and keeps what landed meanwhile" test -f src/later.rs
check "still listed as unreleased" test "$(sed -n '/^## Unreleased/,/^## \[1.1.0\]/p' CHANGELOG.md | paste -sd'|')" = "## Unreleased||### Fixed||- Later.||## [1.1.0] - now"
before=$(git rev-parse HEAD)
run security_release.sh merge-back v1.1.0
check "bringing it back twice changes nothing" test "$(git rev-parse HEAD)" = "$before"
run security_release.sh plan
check "what landed meanwhile waits for the next week" says action none
check "a re-run of the same release may publish" .github/scripts/security_release.sh may-publish v1.1.0 "$sha"
refute "the same version from another commit may not" .github/scripts/security_release.sh may-publish v1.1.0 "$later"
refute "an older release started again may not" .github/scripts/security_release.sh may-publish v1.0.1 "$later"
check "the next release may" .github/scripts/security_release.sh may-publish v1.1.1 "$later"

# What a release says is taken out of Unreleased, whatever else is there.
project
printf '# Changelog\n\n## Unreleased\n\n### Added\n\n- A feature.\n\n## [1.0.0] - 2026-01-01\n\n- First.\n' > CHANGELOG.md
git commit --quiet -am "docs: say what is new"
run security_release.sh plan
git tag -a v1.1.0 -F "$work/plan/tag.txt" "$(value sha)"
check "the release has what Unreleased says" grep -q '^- A feature' "$work/plan/notes.md"
sed -i 's/^- A feature\.$/&\n- Another.\n\n### Fixed\n\n- A bug./' CHANGELOG.md
git commit --quiet -am "fix: a bug"
run security_release.sh merge-back v1.1.0
check "and only that leaves it" test "$(sed -n '/^## Unreleased/,/^## \[1.1.0\]/p' CHANGELOG.md | paste -sd'|')" = "## Unreleased||### Added||- Another.||### Fixed||- A bug.||## [1.1.0] - now"
check "the released line is listed once" test "$(grep -c '^- A feature' CHANGELOG.md)" = 1

RELEASED="$(date -u -d '7 days ago' +%FT23:59:59Z)" project
run security_release.sh plan
check "a week is counted in days, so the daily run doesn't miss it by an hour" says tag v1.1.0
RELEASED="$(date -u -d '6 days ago' +%FT00:00:00Z)" project
run security_release.sh plan
check "a younger release keeps main waiting" says action none
NOW=true run security_release.sh plan
check "unless it is asked for now" says tag v1.1.0

# A security fix and an ordinary release are due at once.
project
BAD_PATCH=7 run security_release.sh plan
check "the security fix goes first" says kind security
check "alone" says tag v1.0.1
git tag -a v1.0.1 -F "$work/plan/tag.txt" "$(value sha)"
run security_release.sh merge-back v1.0.1
run security_release.sh plan
check "and the rest waits a week from then" says action none
NOW=true run security_release.sh plan
check "to go out on top of it" says tag v1.1.0

project
BAD_PATCH=12 run security_release.sh plan
check "a vulnerability without a fix doesn't stop an ordinary release" says tag v1.1.0
BAD_LICENSE=1 run security_release.sh plan
check "a license cargo-deny refuses does" says action hold
git checkout --quiet -b theirs
echo more >> src/main.rs
git -c user.name=someone commit --quiet -am "by hand"
git update-ref refs/remotes/origin/release-next theirs
git switch --quiet main
run security_release.sh plan
check "a release pull request changed by hand isn't passed over" says action hold

project
git reset --quiet --hard v1.0.0
cargo update --quiet -p itoa --precise 1.0.10
sed -i 's/^\[dependencies\]$/[dev-dependencies]/' Cargo.toml
git commit --quiet -am "test: itoa is for tests"
sed -i '0,/^version = "1.0.0"/s//version = "1.0.1"/' Cargo.toml
cargo update --quiet --workspace
git commit --quiet -am "chore(release): v1.0.1"
GIT_COMMITTER_DATE=$RELEASED git tag -a v1.0.1 -m "Scratch 1.0.1"
cargo update --quiet -p itoa --precise 1.0.11
git commit --quiet -am "fix(deps): update itoa"
run security_release.sh plan
check "an update of a dev-dependency releases nothing" says reason "nothing that ships has changed since v1.0.1"

# Major versions.
for message in "feat!: new config" "fix(api)!: new config" "feat: new config

BREAKING CHANGE: the old one is gone" "feat: new config (#3)

* feat(config)!: drop the old one"; do
  project
  git commit --quiet --allow-empty -m "$message"
  run security_release.sh plan
  check "a major version doesn't release itself (${message%%$'\n'*})" says action none
done
NOW=true run security_release.sh plan
check "not even when asked for now" says action none
BAD_PATCH=7 run security_release.sh plan
check "and a security fix doesn't wait for it" says tag v1.0.1

project
echo 2 > protocol
git add protocol
git commit --quiet -m "feat: new protocol"
run security_release.sh plan
check "the project's own rule makes one too" grep -q '^reason=2.0.0 is a major version' "$work/out"
run release_pr.sh
check "the release pull request asks for it" says major true
check "and says that merging is the yes" grep -q 'Merging this is your yes' "$work/plan/body.md"
git update-ref refs/remotes/origin/release-next release-next
git switch --quiet main
run release_pr.sh
check "it is asked again while nothing changes" says major true
check "without a new commit" says ready current
git merge --quiet --squash release-next
git commit --quiet -m "chore(release): v2.0.0 (#7)"
merged=$(git rev-parse HEAD)
run security_release.sh plan
check "a major version someone else put on main is held" says action hold
MERGED_COMMIT=$merged MERGED_BY=someone run security_release.sh plan
check "also when somebody else merged it" says action hold
MERGED_COMMIT=$merged MERGED_FROM=fork/scratch run security_release.sh plan
check "or when it came from a fork's release-next" says action hold
MERGED_COMMIT=$merged run security_release.sh plan
check "the owner's merge releases it" says tag v2.0.0
check "main's own commit" says sha "$merged"
check "with its changelog as the notes" grep -q 'indirect ones only\|itoa' "$work/plan/notes.md"
echo '// fix' >> src/main.rs
git commit --quiet -am "fix: what the release's checks found"
MERGED_COMMIT=$merged run security_release.sh plan
check "after a failed release, so does a fix on main" says sha "$(git rev-parse HEAD)"
git tag -a v2.0.0 -F "$work/plan/tag.txt" HEAD
before=$(git rev-parse HEAD)
run security_release.sh merge-back v2.0.0
check "there is nothing to bring back then" test "$(git rev-parse HEAD)" = "$before"

project
git commit --quiet --allow-empty -m "feat!: new config"
run release_pr.sh
git switch --quiet main
git merge --quiet --no-ff release-next -m "Merge pull request #7"
MERGED_COMMIT=$(git rev-parse HEAD) run security_release.sh plan
check "a merge commit is a yes as much as a squash" says tag v2.0.0

project
run release_pr.sh
git switch --quiet main
git merge --quiet --no-ff release-next -m "Merge pull request #7"
git commit --quiet --allow-empty -m "feat!: one more thing"
run security_release.sh plan
check "a breaking change doesn't slip into a minor version" says action hold

project
git tag -a v1.0.1 -m "Scratch" -m "Released automatically by GitHub Actions." -m "Undoes: v1.0.0"
run security_release.sh plan
check "a release that isn't on main yet holds the next" says action hold

project
run security_release.sh plan
git tag -a v1.1.0 -F "$work/plan/tag.txt" "$(value sha)"
run security_release.sh merge-back v1.1.0
run security_release.sh undo v1.0.0
check "an undo replaces an ordinary release too" says tag v1.1.1
git tag -a v1.1.1 -F "$work/plan/tag.txt" "$(value sha)"
run security_release.sh merge-back v1.1.1
NOW=true run security_release.sh plan
check "and pauses ordinary releases" says action hold
run release_pr.sh
git switch --quiet main
git merge --quiet --squash release-next
git commit --quiet -m "chore(release): (#7)"
run security_release.sh plan
check "until the release pull request is merged" says kind ordinary

# The issues for the owner. $ISSUE is open, $ISSUE_BY opened it, and the release
# is on GitHub when $PUBLISHED. What gets written goes to $work/wrote.
cat > "$work/bin/gh" <<'STUB'
#!/usr/bin/env bash
case "$1 $2" in
  "issue list") jq -n --arg title "${ISSUE:-}" --arg by "${ISSUE_BY:-app/github-actions}" '[{number: 5, title: $title, author: {login: $by}}]' | jq -r "${*: -1}" ;;
  "pr list") echo '[{"url": "theirs", "isCrossRepository": true}, {"url": "ours", "isCrossRepository": false}]' | jq -r "${*: -1}" ;;
  "release view") [ "${PUBLISHED:-}" ] && echo "The notes." ;;
  *) printf '%s\n' "$*" >> "$WROTE" ;;
esac
STUB
export WROTE="$work/wrote"
tells() { # VAR=VALUE... COMMAND
  : > "$WROTE"
  env "${@:1:$#-1}" RUN_URL=run .github/scripts/release_issues.sh "${*: -1}"
}
wrote() { grep -q -- "$1" "$WROTE"; }
stuck="A release needs you"
ready=(PLAN=success ACTION=release KIND=ordinary VERSION=1.1.0 TAG=v1.1.0)

tells "${ready[@]}" RELEASE=skipped MERGE_BACK=success report
check "a release that fails its checks asks for the owner" wrote "^issue create --title $stuck .*nothing was published.* --assignee owner"
tells "${ready[@]}" RELEASE=failure MERGE_BACK=success ISSUE="$stuck" report
check "in the same issue the next day" wrote '^issue edit 5 .*nothing was published'
tells "${ready[@]}" RELEASE=failure MERGE_BACK=success ISSUE="$stuck" ISSUE_BY=someone report
check "not in one somebody else opened" wrote '^issue create'
tells "${ready[@]}" RELEASE=failure PUBLISHED=1 MERGE_BACK=success report
check "a failed AUR push says what to re-run" wrote 'Re-run failed jobs'
tells "${ready[@]}" RELEASE=success PUBLISHED=1 MERGE_BACK=success report
check "an ordinary release that went well opens no issue" test ! -s "$WROTE"
tells "${ready[@]}" RELEASE=success PUBLISHED=1 MERGE_BACK=success ISSUE="$stuck" report
check "and closes the one that was open" wrote '^issue close 5'
tells "${ready[@]}" RELEASE=success PUBLISHED=1 MERGE_BACK=failure report
check "a release that isn't back on main asks for the owner" wrote "^issue create --title $stuck "
tells "${ready[@]}" KIND=security RELEASE=success PUBLISHED=1 MERGE_BACK=success report
check "a security release says so" wrote '^issue create --title Scratch 1.1.0 was released automatically'
tells PLAN=failure ACTION= report
check "a broken check asks for the owner" wrote "^issue create --title $stuck "
tells PLAN=success ACTION=hold REASON="Because." report
check "a held release says why, and links our own pull request" wrote 'Because. The release pull request is ours\.'
tells PLAN=success ACTION=none REASON="nothing" ISSUE="$stuck" report
check "nothing to release closes the issue" wrote '^issue close 5'
tells MAJOR=true VERSION=2.0.0 ask
check "a major version asks for the owner's yes" wrote '^issue create --title A major version needs your yes --body Scratch 2.0.0 '
check "with the pull request to merge" wrote 'open ours and tap Merge'
tells MAJOR=false VERSION=1.1.0 ISSUE="A major version needs your yes" ask
check "and stops asking once it is settled" wrote '^issue close 5'

project
git reset --quiet --hard v1.0.0
echo more >> README.md
git commit --quiet -am "docs: more"
run release_pr.sh
check "docs alone prepare no release" says ready false
run security_release.sh plan
check "and release nothing" says reason "nothing that ships has changed since v1.0.0"

echo
if ((failures)); then echo "$failures check(s) failed" >&2; exit 1; fi
echo "all checks passed"
