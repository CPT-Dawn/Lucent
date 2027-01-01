#!/usr/bin/env bash
# The issues that automatic releases open for the owner, each kept to one.
#
#   release_issues.sh report   after a run of security-release.yml. Takes its
#                              PLAN, ACTION, KIND, REASON, VERSION, TAG, RELEASE
#                              (the job's result), MERGE_BACK and RUN_URL
#   release_issues.sh ask      after a run of release-pr.yml: a major version
#                              waits for the owner. Takes MAJOR and VERSION
set -euo pipefail
# shellcheck source=release_lib.sh
source "$(dirname "${BASH_SOURCE[0]}")/release_lib.sh"

export GH_REPO=$GITHUB_REPOSITORY
OWNER=${GITHUB_REPOSITORY%%/*}

# The open issue this opened before, if any. Anyone can open one by that title,
# so it has to come from a workflow.
open_issue() { # TITLE
  TITLE=$1 gh issue list --state open --limit 200 --json number,title,author \
    --jq '[.[] | select(.title == env.TITLE and .author.login == "app/github-actions")][0].number // empty'
}
tell() { # TITLE BODY
  local issue
  issue=$(open_issue "$1")
  if [ -n "$issue" ]; then
    gh issue edit "$issue" --body "$2"
  else
    gh issue create --title "$1" --body "$2" --assignee "$OWNER"
  fi
}
settle() { # TITLE COMMENT
  local issue
  issue=$(open_issue "$1")
  if [ -n "$issue" ]; then gh issue close "$issue" --comment "$2"; fi
}
# A fork can have a branch of this name too.
release_pr() { gh pr list --head release-next --state open --json url,isCrossRepository --jq '[.[] | select(.isCrossRepository | not)][0].url // empty'; }

report() {
  local stuck="A release needs you" pr body
  if [ "$PLAN" != success ]; then
    tell "$stuck" "The check for a release [failed]($RUN_URL). Nothing was released. It tries again tomorrow, and this closes itself once it works."
  elif [ "$ACTION" = hold ]; then
    pr=$(release_pr)
    tell "$stuck" "Nothing was released: $REASON ${pr:+The release pull request is $pr. }See [the run]($RUN_URL)."
  elif [ "$ACTION" = none ]; then
    settle "$stuck" "Settled: $REASON."
  elif [ "$RELEASE" != success ]; then
    if gh release view "$TAG" > /dev/null 2>&1; then
      tell "$stuck" "$TAG is on GitHub, but part of the AUR update [failed]($RUN_URL). Use *Re-run failed jobs* there; it picks up where it stopped."
    else
      tell "$stuck" "$TAG [failed its checks]($RUN_URL), so nothing was published and the AUR still has the last release. It tries again tomorrow."
    fi
  elif [ "$KIND" = ordinary ]; then
    # One that went well needs no issue: GitHub's release page has it.
    if [ "$MERGE_BACK" != success ]; then
      tell "$stuck" "$TAG is out, but bringing its version and changelog back to main [failed]($RUN_URL). Re-run that job: until then, nothing else is released."
    else
      settle "$stuck" "$TAG is out."
    fi
  else
    body=$(gh release view "$TAG" --json body --jq .body)
    if [ "$MERGE_BACK" != success ]; then
      body="$body

**Still open:** bringing the version and changelog back to main [failed]($RUN_URL). Re-run that job: until then, nothing else is released."
    fi
    # shellcheck disable=SC2153 # VERSION comes from the workflow
    gh issue create --title "$APP $VERSION was released automatically" --assignee "$OWNER" --body "$body

[$TAG on GitHub](https://github.com/$GH_REPO/releases/tag/$TAG). The AUR has it too. Nothing is needed from you; close this when you have read it.

If it turns out to be bad, \`gh workflow run security-release.yml -f undo=OLDER_TAG\` ships the older one again and pauses automatic releases. \`gh workflow disable security-release.yml\` stops them."
    settle "$stuck" "$TAG is out."
  fi
}

ask() {
  local title="A major version needs your yes" pr
  if [ "$MAJOR" != true ]; then
    settle "$title" "No major version is waiting any more."
    return
  fi
  pr=$(release_pr)
  [ -n "$pr" ] || die "release-next has no open pull request to ask about"
  tell "$title" "$APP $VERSION has a breaking change, so it doesn't release itself.

**To release it, open $pr and tap Merge.** Nothing else is needed: it is then tested, installed on a clean Arch system and published by itself. A failure publishes nothing and opens an issue.

To wait, do nothing. Security fixes still go out on their own, and everything else waits with this version."
}

case "${1:-}" in
  report) report ;;
  ask) ask ;;
  *) sed -n '2,/^set -euo/s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac
