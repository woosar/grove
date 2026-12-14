#!/usr/bin/env bash
# Writes a version into the root Cargo.toml and the workspace entries of Cargo.lock.
# Usage: stamp-version.sh <vMAJOR.MINOR.PATCH>   (run from the repo root)
# Only fits workspaces whose crates share one version: the root [package],
# or [workspace.package] with version.workspace = true in every member.
set -euo pipefail

if [[ ! "${1:-}" =~ ^v([0-9]+\.[0-9]+\.[0-9]+)$ ]]; then
  echo "version '${1:-}' is not vMAJOR.MINOR.PATCH" >&2
  exit 1
fi
version="${BASH_REMATCH[1]}"

current="$(awk '
  /^\[/ { section = $0 }
  (section == "[package]" || section == "[workspace.package]") && /^version = "/ { split($0, part, "\""); print part[2]; exit }
' Cargo.toml)"
if [[ -z "$current" ]]; then
  echo "no version under [package] or [workspace.package] in Cargo.toml" >&2
  exit 1
fi

awk -v v="$version" '
  /^\[/ { section = $0 }
  (section == "[package]" || section == "[workspace.package]") && /^version = "/ { $0 = "version = \"" v "\"" }
  { print }
' Cargo.toml > Cargo.toml.tmp
mv Cargo.toml.tmp Cargo.toml

if [[ -f Cargo.lock ]]; then
  # Packages without a source are the local ones.
  awk -v old="$current" -v v="$version" '
    BEGIN { RS = ""; first = 1 }
    {
      if ($0 ~ /^\[\[package\]\]/ && $0 !~ /\nsource = / && index($0, "\nversion = \"" old "\""))
        sub(/\nversion = "[^"]*"/, "\nversion = \"" v "\"")
      printf "%s%s", (first ? "" : "\n\n"), $0
      first = 0
    }
    END { printf "\n" }
  ' Cargo.lock > Cargo.lock.tmp
  mv Cargo.lock.tmp Cargo.lock
fi
