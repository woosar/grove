# Versioning

Every pull request merged into `master` gets a version tag `vMAJOR.MINOR.PATCH` and a GitHub Release. There is no merge without a new version: every pull request is at least a PATCH. Nobody tags by hand, and Claude never does: `.github/workflows/tag-on-merge.yml` does it when a pull request is merged.

## How the bump is chosen

The workflow reads the merged pull request's branch type and its labels:

| Pull request | Bump | Example |
|---|---|---|
| Has the `breaking` label | MAJOR (MINOR while on 0.x, see below) | `v1.4.2` → `v2.0.0` |
| Branch `feature/...` | MINOR | `v1.4.2` → `v1.5.0` |
| Branch `fix/...`, `chore/...`, `docs/...`, or no type prefix | PATCH | `v1.4.2` → `v1.4.3` |

- The tag message is the PR title, and the Release notes are the PR body, so the pull request template does double duty as the changelog.
- Before tagging, the workflow writes the version into `Cargo.toml` and `Cargo.lock` and commits that to `master` as `Release vX.Y.Z`. The tag goes on that commit. Never change these versions by hand or on a branch.
- The bump logic lives in `.github/scripts/next-version.sh`, which you can run locally:

  ```sh
  bash .github/scripts/next-version.sh v0.3.1 feature/12-copy-pipeline-output not-breaking   # v0.4.0
  ```

The branch type says what kind of change it is. That is why the type in the branch name matters (see `.claude/workflow/starting-work.md`): a feature on a `fix/` branch ships as a patch.

## What each bump means

Versions describe grove **as its users see it**, not the code. A huge refactor that behaves the same is a patch, and a one-line change that breaks something they rely on is breaking.

### MAJOR: breaking (`breaking` label)

After updating, a command that used to work fails or does something else, or saved data is lost. For example:

- A command-line argument (`[PATH]`, `--ascii`, `--copy`, `--journal`) is removed or renamed, or its meaning or default changes.
- An existing `journal.db` can't be opened any more, or it loses saved repositories, pipelines, settings or journal entries.
- `journal.db` moves to another place and the old file isn't picked up.

A schema change with a migration in `src/data_structures/journal.rs` isn't breaking. Changed key bindings and screen layouts aren't breaking either.

If a migration or a fallback keeps the old state or usage working, it isn't breaking. That is usually the better choice.

### MINOR: feature (`feature/` branch)

Users can do something they couldn't do before. For example:

- A new screen, dialog, action or key binding.
- A new command-line argument.
- A new theme or setting.

### PATCH: everything else (`fix/`, `chore/`, `docs/`)

The same product, just more correct or polished: bug fixes, performance work, refactors, tooling, dependencies and documentation.

When a pull request does several things, the biggest bump wins: a feature branch that also breaks something gets the `breaking` label.

## 0.x: before the first stable release

The project stays on major version 0 until its first stable release. While MAJOR is 0:

- `breaking` bumps MINOR instead of MAJOR, so a project that still changes a lot doesn't reach `v40.0.0`.
- Still add the `breaking` label when it applies: it's recorded on the pull request, and it starts to count after `v1.0.0`.

Going to `v1.0.0` is a deliberate step that the user takes by pushing that tag once. Neither the workflow nor Claude does it.

## Where the version shows up

- `grove --version` prints the version from `Cargo.toml` that the binary was built with.
- The [releases page](https://github.com/woosar/grove/releases) lists every version with its notes. Releases contain no binaries.

Run `git pull` after a merge, because the workflow adds the version commit to `master`.
