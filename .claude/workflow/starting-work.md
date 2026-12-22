# Starting work

From an issue to a branch that is ready to work on. This is part of the workflow in `git-workflow.md`, whose guardrails always apply. What comes after the work is in `finishing-work.md`.

## Issues

GitHub Issues are the backlog for both planned work and bugs.

- Every change starts with an issue. When the user asks for a change or signs off a plan and there is no issue for it yet, create one without asking. Create it **before** the branch, because the branch name carries its number. Problems you find while working on something else get an issue too; see "Findings along the way" in `git-workflow.md`.
- Use the templates in `.github/ISSUE_TEMPLATE/`:
  - **Feature:** goal, acceptance criteria, notes.
  - **Bug:** steps to reproduce, expected, actual.
- Use one type label per issue, matching the branch type:

  | Branch type | Label |
  |---|---|
  | `feature` | `enhancement` |
  | `fix` | `bug` |
  | `chore` | `chore` |
  | `docs` | `documentation` |

```sh
gh issue create --title "Copy pipeline output to the clipboard" --label enhancement --body-file <file>
```

### Group issues that share context

Every issue handled by itself reads its code and background from scratch. Issues that touch the same context cost fewer tokens each when they are done together, in one pull request. So when the user asks you to work on an issue ("work on issue 12") or on the backlog ("let's work on the issues"), look for such issues first, before you plan:

1. **List all open issues** with `gh issue list --state open --limit 200 --json number,title,labels`. Open the body only where the title suggests a match, and don't read code for this: finding a group must cost less than it saves. Leave out issues that already have a branch or an open pull request.
2. **Look for groups:** issues that change the same files or types, or need the same background. The same label or a similar title isn't enough. Keep a group small enough for one session and for a pull request that can be reviewed in one go. Features and fixes can share a group, but urgent and breaking issues stay separate.
3. **Ask** with the interactive question tool, and never group without a yes. Name the issues and the context they share, and say so if a fix would have to wait for a feature in the same pull request.
   - **One issue named:** look only for others that fit it, and offer to do it alone too.
   - **Several issues named** ("work on 12 and 14"): don't search for more. If they share context, ask whether to do them in one pull request or separately. If they don't, say so and do them one after another.
   - **The backlog:** show all groups and the issues left over in one overview, suggest which to start with, and let the user pick. Start only that one.

   If nothing fits together, don't ask about grouping; say so in one line and carry on.

A request for a new change that has no issue yet starts without this search.

A group is then handled like one issue: one branch, one pull request, and one interview and plan with a section for each issue. Being in a group settles nothing about an issue, so ask about every decision it leaves open. The issues themselves stay as they are: don't merge, rewrite or refile them.

- **An issue turns out much bigger than planned, or is blocked:** drop it from the group without asking and finish the others. Leave it open with a comment on what you found, and explain it in the plan review.
- **The pull request is open:** if the user picked the group from the backlog, name the next one and wait. If it needs other context, suggest a fresh session for it, because that is cheaper.

### Plan before you start

Issues are often too vague to build from. When you are told to work on an existing issue ("address issue 12"), go into plan mode and interview the user until there is a plan, without being asked to and even if the issue looks simple. Skip this only if the user says so, or if you filed the issue in this conversation for a change you had already discussed.

Do the check in "Before you start" in `git-workflow.md` first, because plan mode allows no changes. Then:

1. **Update the skills.** The interview uses the plugin `mattpocock-skills`. If it is installed, run this before plan mode too:

   ```sh
   claude plugin marketplace update claude-plugins-official
   claude plugin update mattpocock-skills@claude-plugins-official
   ```

   A new version only loads after `/reload-plugins` or a restart. Tell the user about it, and carry on with the version that is loaded. Carry on too if the update fails.
2. **Enter plan mode** with the `EnterPlanMode` tool, unless you are in it already. Stay in it until the plan is approved.
3. **Read** the issue, its comments and the code it touches.
4. **Interview the user** with the skills `grilling` and `domain-modeling`. Start both: together they are `grill-with-docs`, which only the user can start. If they are missing, do the same without them: ask in rounds, recommend an answer to each question, look up facts yourself, and go on until no decision is open. Mention once that `claude plugin install mattpocock-skills@claude-plugins-official` adds them.

   Always ask with the interactive `AskUserQuestion` tool and never in plain chat text, even if a skill describes another format. Put the recommended answer first. If a round has more questions than fit in one prompt, ask several prompts in a row.
5. **Write the plan** from the answers: the decisions, the steps, the acceptance criteria, how to test it, and any glossary entries and decision records to write. If the issue leaves nothing open, go straight to this step.
6. **Ask for approval** with the `ExitPlanMode` tool. The approval also confirms the result of the interview, so don't ask for that separately.
7. **Implement it** as soon as it is approved. It is now a signed-off plan: carry it out up to the open PR without asking again. Don't post the plan on the issue.

Glossary entries and decision records can't be written in plan mode. Collect them in the plan, and write them on the issue's branch after the approval, never on `master`.
The main session does the planning before it starts an agent, because the agent can't ask the user. It gives the agent the full approved plan, because the agent can't see it otherwise.

## Branches

Name new branches `<type>/<issue>-<kebab-case-summary>`:

- `feature/12-copy-pipeline-output`: new behavior or content
- `fix/13-journal-scroll`: a bug fix
- `chore/<n>-...`: tooling, settings, generated files, dependencies
- `docs/<n>-...`: documentation only

Branch from `master` once it is up to date; see "Before you start" in `git-workflow.md`. One branch per issue, or per group the user agreed to; see "Group issues that share context" above. A group's branch carries the number of its main issue: the one the user named, or the biggest if they named several or none. Its type is `feature` if any issue in the group is one.

### Worktrees

Work on every issue, or group of issues, in its own git worktree on a new branch. The main checkout stays on `master`, so it is always clean to branch from, and several issues can be in progress at once.

- Worktrees live next to the main checkout, in `grove.wt/`, named after the branch without its type:

  ```sh
  git fetch
  git worktree add --no-track -b fix/13-journal-scroll ../grove.wt/13-journal-scroll origin/master
  ```

- **Always deploy a new agent to a new worktree,** one agent per worktree, even when only one issue is in progress. The main session creates the issue, the branch and the worktree, then starts the agent and stays in the main checkout to coordinate. An agent that was deployed to a worktree does the work itself and doesn't deploy another one.
- Tell the agent the path of its worktree, the issue number, or all of them for a group, and the decisions already made, because it starts without the conversation. Tell it to read `.claude/workflow/finishing-work.md` before its first commit, and not this file. It must not edit anything outside its worktree: two agents in one checkout overwrite each other's files and commit each other's changes.
- **A fresh worktree only has what is in git.** It builds and tests without any setup, but its `target/` is empty, so the first build compiles every dependency. The spec and mockups in `design/` are not in git: read them in the main checkout (`../../grove/design/` from a worktree), if they exist there.
- **Code rules don't load by themselves in a worktree.** The rules in `.claude/rules/rust.md` only load for files inside the folder the session was started in. Tell the agent to read the ones that fit its files, in its own worktree, before it writes code.
- **Run one build at a time,** across all worktrees. Every worktree compiles all dependencies itself, including the bundled SQLite, and parallel builds can use up the memory. Run cargo with `-j 1`. That includes agents: they can write code at the same time, but their builds and tests take turns.
- Remove the worktree once its pull request is merged: `git worktree remove ../grove.wt/13-journal-scroll`. If git refuses because of uncommitted work, look at that work instead of using `--force`.
