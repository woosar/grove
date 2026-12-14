#!/usr/bin/env bash
# Prints the next version tag for a merged pull request.
# Usage: next-version.sh <latest tag or empty> <head branch> <breaking|not-breaking>
# Rules: docs/versioning.md
set -euo pipefail

latest="${1:-}"
branch="$2"
breaking="$3"

if [[ -z "$latest" ]]; then
  latest="v0.0.0"
fi
if [[ ! "$latest" =~ ^v([0-9]+)\.([0-9]+)\.([0-9]+)$ ]]; then
  echo "latest tag '$latest' is not vMAJOR.MINOR.PATCH" >&2
  exit 1
fi
major="${BASH_REMATCH[1]}"
minor="${BASH_REMATCH[2]}"
patch="${BASH_REMATCH[3]}"

if [[ "$breaking" == "breaking" && "$major" -gt 0 ]]; then
  bump="major"
elif [[ "$breaking" == "breaking" || "$branch" == feature/* ]]; then
  # While MAJOR is 0, a breaking change bumps MINOR.
  bump="minor"
else
  bump="patch"
fi

case "$bump" in
  major) echo "v$((major + 1)).0.0" ;;
  minor) echo "v${major}.$((minor + 1)).0" ;;
  patch) echo "v${major}.${minor}.$((patch + 1))" ;;
esac
