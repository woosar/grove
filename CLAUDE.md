# grove

A terminal UI around the git command line, written in Rust with ratatui.

## Workflow

Every change goes from an issue to a branch to a pull request that the user merges. Follow `.claude/rules/git-workflow.md` for issues, branches, worktrees, commits and pull requests; it says when to read the details in `.claude/workflow/`. Never commit or push to `master`, and never set versions or tags by hand (`docs/versioning.md` explains how they are made), unless the user confirms it as "The user's word comes first" in the workflow file describes.

Rust code follows `.claude/rules/rust.md`. Existing code doesn't meet all of these rules yet. Apply them to the code you write, and don't refactor the rest unless the task asks for it.
