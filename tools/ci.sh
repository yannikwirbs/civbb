#!/usr/bin/env bash
# GitHub Actions result of a pushed commit: one line per workflow run; for a failed job, only its error lines.
# Only runs a push or pull request started, plus the newest scheduled one: nightly runs pile up on an idle HEAD and
# would push the ones that matter off the list.
# A Markdown-only push starts no `ci` run: then the newest one on main is shown too, or a red one would stay unseen. Red
# nightly runs of the last three days are listed even when a later night was green.
# Never blocks unless --wait is given (then run it in the background). Default commit: HEAD.
# Usage: tools/ci.sh [--wait] [commit]
set -u
repo=yannikwirbs/civbb
wait=
if [ "${1:-}" = --wait ]; then wait=1; shift; fi
sha=$(git rev-parse "${1:-HEAD}") || exit 2
list() {
  gh run list --repo $repo --commit "$sha" --limit 200 --json databaseId,workflowName,status,conclusion,event \
    --jq '([.[] | select(.event != "schedule")] + [.[] | select(.event == "schedule")][:1])[]
      | "\(.databaseId) \(.workflowName) \(.status) \(.conclusion)"'
}
runs=$(list)
if [ -z "$runs" ]; then
  echo "ci: no runs for ${sha:0:7} (not pushed, or GitHub has not listed them yet)"
  exit 0
fi
if [ -n "$wait" ]; then
  for id in $(echo "$runs" | awk '$3 != "completed" {print $1}'); do
    gh run watch "$id" --repo $repo --exit-status > /dev/null 2>&1
  done
  runs=$(list)
fi
rc=0
ran=$sha
if ! echo "$runs" | grep -q ' ci '; then
  older=$(gh run list --repo $repo --workflow ci.yml --branch main --event push --limit 1 \
    --json databaseId,headSha,status,conclusion --jq '.[] | "\(.databaseId) ci \(.status) \(.conclusion) \(.headSha)"')
  runs="$runs
$older"
fi
for nightly in fuzz deny release; do
  gh run list --repo $repo --workflow $nightly.yml --event schedule --limit 10 \
    --json databaseId,createdAt,headSha,conclusion \
    --jq '.[] | select(.conclusion == "failure" and (.createdAt | fromdate) > now - 3 * 86400)
      | "ci: nightly '$nightly' of \(.createdAt[:10]) failed on \(.headSha[:7]) (gh run view \(.databaseId) --log-failed)"' \
    2> /dev/null
done
while read -r id name status conclusion of; do
  [ -n "$id" ] || continue
  sha=${of:-$ran}
  if [ "$status" != completed ]; then
    echo "ci: ${sha:0:7} $name $status"
    continue
  fi
  echo "ci: ${sha:0:7} $name $conclusion"
  [ "$conclusion" = success ] || [ "$conclusion" = skipped ] && continue
  rc=1
  for job in $(gh run view "$id" --repo $repo --json jobs --jq '.jobs[] | select(.conclusion == "failure") | "\(.databaseId)"'); do
    echo "  job $job (full log: gh api repos/$repo/actions/jobs/$job/logs):"
    gh api "repos/$repo/actions/jobs/$job/logs" 2>/dev/null | sed 's/^[0-9TZ:.-]* //' \
      | grep -aE 'error(\[|:)|warning: unused|panicked|FAILED|failed|^test .* \.\.\. FAILED|xtask:|##\[error\]' \
      | grep -av '^\s*$\|\[36;1m' | head -40 | sed 's/^/    /'
  done
done <<< "$runs"
exit $rc
