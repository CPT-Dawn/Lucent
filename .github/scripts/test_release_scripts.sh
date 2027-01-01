#!/usr/bin/env bash
# Tests security_release.sh and release_pr.sh on a scratch project: what gets
# released, what doesn't, and what main looks like afterwards. Needs cargo, jq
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

# Flags every itoa up to 1.0.$BAD_PATCH in the lockfile next to the manifest.
mkdir "$work/bin"
cat > "$work/bin/cargo-deny" <<'STUB'
#!/usr/bin/env bash
while [ $# -gt 0 ]; do [ "$1" = --manifest-path ] && manifest=$2; shift; done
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

# A released 1.0.0 using itoa 1.0.5, then a main with an unreleased feature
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
  cp "$scripts"/{release_lib,security_release,release_pr}.sh .github/scripts/
  cat > .github/scripts/release_config.sh <<'CONFIG'
APP=Scratch SHIPPED_CRATE=Cargo.toml BUILD_WORKFLOW=release.yml KEEP_UNRELEASED=no
VERSIONED_DOCS=(README.md docs/newer.md)
UNSHIPPED=(.github '*.md')
release_subject() { echo "chore(release): v$1"; }
automatic_section() { printf '## [%s] - now\n\n- Automatic.\n' "$1"; }
prepared_section() { printf '## [%s] - now\n\n' "$1"; cat "$2" "$3"; }
link_changelog() { :; }
sign_steps() { echo "git tag -s v$1"; }
CONFIG
  cargo generate-lockfile --quiet
  cargo update --quiet -p itoa --precise 1.0.5
  git add -A
  git commit --quiet -m "feat: first"
  git tag -a v1.0.0 -m "Scratch 1.0.0"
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
check "a release without a vulnerability stays" says action none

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
check "the feature is prepared for a signature" says ready true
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

project
sed -i 's/^version = "1.0.0"/version = "1.1.0"/' Cargo.toml
run security_release.sh plan
check "a release waiting for a signature holds it" says action hold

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
check "a fix outside the allowed versions is held" says action hold

project
refute "an audit that breaks is an error, not a pass" env BREAK_AUDIT=1 OUT="$work/plan" .github/scripts/security_release.sh plan

project
git reset --quiet --hard v1.0.0
echo more >> README.md
git commit --quiet -am "docs: more"
run release_pr.sh
check "docs alone prepare no release" says ready false

echo
if ((failures)); then echo "$failures check(s) failed" >&2; exit 1; fi
echo "all checks passed"
