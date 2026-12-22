# Finishing work

From the first commit to an open pull request. This is part of the workflow in `git-workflow.md`, whose guardrails always apply.

## Commits

- **Subject:** imperative mood, 72 characters or less, no type prefix and no trailing period ("Fix the Windows build", not "fix: fixed build.").
- **Body:** after a blank line, a bullet list grouped by file or area. Each bullet says what changed and why. Wrap lines at about 72 characters.

  ```text
  Keep the journal selection visible while scrolling

  - journal_screen: clamp the scroll offset to the selected entry, because
    a filter could leave the selection outside the visible rows
  - journal_filter: add a test for a filter that matches nothing
  ```

- Commit in working steps while on a branch. Pull requests are squash-merged, so intermediate commits don't need to be perfect, but each one should still build.

## When to commit, push and open a PR

A request for a change is a request for a pull request. For an existing issue, an approved plan comes first; see "Plan before you start" in `starting-work.md`. Apart from that, do every step up to the open PR without asking, and then give the user the link. They review and merge.

- **A signed-off plan is fulfilled:** commit, push, write the plan review and open the PR.
- **A request without a plan,** even a small one such as a typo: commit, push and open the PR once it's done and checked.
- **Stop earlier only** if the user says so, or if you need a decision that only they can make. A question or a request to look into something isn't a request for a change.
- **Review comments on an open PR:** fix them in new commits on the same branch and push without asking.

## Plan review

When a signed-off plan has been carried out, review how it went before you open the PR, and put the result in the PR body under **Plan review**. Compare against the plan and the issue's acceptance criteria, not your memory of them, and check claims against the diff and the test output. PRs without a signed-off plan don't get this section.

- **Result vs. plan:** each step or acceptance criterion as done, changed or skipped, with the reason for anything not done as planned.
- **What went wrong:** wrong assumptions, rework and surprises, and what the plan should have known up front. If nothing did, say so in one line.
- **Issues filed:** links to every issue created along the way, or "none".
- **Lessons:** only for something likely to go wrong again. File an issue with the proposed wording for `CLAUDE.md` or the rules file and link it here. Don't change the rule in the same PR.

Be honest and brief: a skipped step or a failed check belongs here even if the PR is otherwise finished.

## Pull requests

- Open with `gh pr create --base master`. Open a normal PR, not a draft, unless the work is knowingly unfinished.
- **Title:** imperative, 72 characters or less, in the same style as a commit subject. PRs are squash-merged, so the title becomes the commit subject on `master`.
- **Body:** follow `.github/pull_request_template.md`:
  - **Summary:** what changed and why, in a few sentences.
  - **Changes:** bullets by file or area.
  - **How it was tested:** `cargo test`, `cargo clippy --all-targets` and what you tried by hand in the TUI, and what wasn't tested.
  - **Plan review:** only for a signed-off plan; see "Plan review" above.
  - **`Closes #N`:** links the issue. For a group, write one line per finished issue, each with its own `Closes`, because GitHub only closes the first one in `Closes #1, #2`.

  The body becomes the commit body on `master`, so write it for someone reading `git log` a year from now.
- **Version:** merging tags `master` with the next version, chosen from the branch type. Add the `breaking` label when the change meets the definition in `docs/versioning.md`.

```sh
gh pr create --base master --title "Copy pipeline output to the clipboard" --body-file <file>
```

## Repository settings

`woosar/grove` allows only squash merges, uses the PR title and body for the squash commit, and deletes the head branch after a merge. If one of these settings differs, tell the user instead of changing it.
