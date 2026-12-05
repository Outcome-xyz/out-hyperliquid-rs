#!/usr/bin/env bash
# Run in a disposable CI checkout after all main CI jobs pass.
set -euo pipefail
[[ $PERCENTAGE =~ ^(100\.0|[0-9]{1,2}\.[0-9])%$ ]]
if git show-ref --verify --quiet refs/remotes/origin/coverage-badge; then
  git switch --track origin/coverage-badge
  # An older run can finish after a newer run or be manually rerun.
  previous=$(cat revision)
  if git merge-base --is-ancestor "$GITHUB_SHA" "$previous"; then
    exit 0
  fi
else
  git switch --orphan coverage-badge
fi

printf '%s\n' "$GITHUB_SHA" > revision
cat > coverage.svg <<SVG
<svg xmlns="http://www.w3.org/2000/svg" width="182" height="20" role="img" aria-label="Rust SDK coverage: $PERCENTAGE">
  <title>Rust SDK line coverage: $PERCENTAGE</title>
  <rect width="182" height="20" rx="3" fill="#17638a"/>
  <path d="M3 0h121v20H3a3 3 0 0 1-3-3V3a3 3 0 0 1 3-3" fill="#555"/>
  <g fill="#fff" text-anchor="middle" font-family="Verdana,sans-serif" font-size="11">
    <text x="62" y="14">Rust SDK coverage</text>
    <text x="153" y="14">$PERCENTAGE</text>
  </g>
</svg>
SVG
git add coverage.svg revision
git -c user.name='github-actions[bot]' -c user.email='41898282+github-actions[bot]@users.noreply.github.com' commit -m "Update Rust SDK coverage to $PERCENTAGE"
git push origin HEAD:refs/heads/coverage-badge
