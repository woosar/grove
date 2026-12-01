use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::{
    Action, Branch, ChangeArea, Commit, FileChange, InternalOp, KeyBinding, Pipeline, Plan, PreflightInfo, PromptKind,
    Snapshot, Step, Verdict, Worktree,
};
use crate::helpers::{pad, relative_age, relative_to, short_oid, truncate};

/// How far behind main a branch may be before switching to it warns.
const FAR_BEHIND: usize = 20;

const HELP_SWITCH: &str = "git switch <branch>\n\nMoves HEAD to another branch and updates the files in your checkout to match it.\n\nUncommitted changes come along as long as they don't touch files that differ between the two branches. If they do, git refuses and nothing is lost; grove then offers ways through (stash, a separate worktree, or discarding).\n\nA branch can only be checked out in one worktree at a time. If it is checked out elsewhere, grove offers to jump to that worktree instead.\n\nUndo: switch back with `git switch -` (grove's u does this).";
const HELP_JUMP: &str = "Jump to worktree (grove only)\n\nThe branch is checked out in another worktree, so git won't check it out here as well. Jumping makes that worktree grove's active context (a new grove tab). No git command runs and nothing changes on disk.";
const HELP_WORKTREE_ADD: &str = "git worktree add <path> <branch>\n\nCreates a second checkout of the same repository in another directory. Both share history, branches and stash, but each has its own files, index and HEAD. You can build and run two branches side by side without stashing.\n\nRemove it later with `git worktree remove <path>`; the branch stays.";
const HELP_MERGE: &str = "git merge --no-ff --no-edit <branch>\n\nCreates a merge commit on the current branch that joins in <branch>'s history. --no-ff always makes the merge commit, even when a fast-forward would be possible, so the side branch stays visible in the graph.\n\nIf both sides changed the same lines, git stops with conflicts; grove shows which files and offers abort/continue.\n\nUndo: `git reset --keep <HEAD before>` (grove's u).";
const HELP_REBASE: &str = "git rebase <branch>\n\nReplays the commits of your current branch that <branch> doesn't have on top of <branch>, one by one. The result is a linear history; your commits get new ids.\n\nStops at the first conflict. You can then resolve and continue, or abort to get back exactly where you were.\n\nDon't rebase commits others have already pulled.\n\nUndo: `git reset --keep <HEAD before>` (grove's u).";
const HELP_DELETE: &str = "git branch -d <branch>\n\nDeletes the branch name. The commits stay in the repository until garbage-collected, but become hard to find.\n\n-d refuses when the branch has commits not merged into its upstream or HEAD; -D deletes anyway. A branch checked out in any worktree can't be deleted.\n\nUndo: grove records the branch's commit before deleting, so u recreates it with `git branch <name> <oid>`.";
const HELP_PRUNE_REMOTE_MINE: &str = "git push <remote> --delete <branches…>\n\nDeletes, on the remote, every branch listed under \"Remote only\" whose tip commit you authored: the author email matches your user.email, or the author name matches your user.name. The main branch is never included. All of them go in one push per remote.\n\nThis changes the shared remote, so other people lose those branches too.\n\nUndo: grove's u can't bring them back. The confirmation lists each branch's commit; while it is still in your repository, `git push <remote> <commit>:refs/heads/<branch>` restores it.";
const HELP_UPSTREAM: &str = "git branch --set-upstream-to=<remote>/<branch> <branch>\n\nTells git which remote branch this one tracks. Afterwards `git pull` and `git push` know where to go, and ahead/behind counts appear.";
const HELP_RENAME: &str = "git branch -m <old> <new>\n\nRenames a local branch. Its upstream setting and reflog move along. The remote branch (if any) keeps its old name.";
const HELP_TRACK: &str = "git switch --track <remote>/<branch>\n\nCreates a local branch with the same name that tracks the remote branch, and switches to it.";
const HELP_OPEN_WT: &str = "Open worktree (grove only)\n\nMakes that worktree grove's active context in a new grove tab. No git command runs. ctrl-tab cycles open tabs.";
const HELP_PRUNE: &str = "git worktree prune --verbose\n\nRemoves git's administrative records for worktrees whose directories no longer exist (e.g. deleted with a file manager instead of `git worktree remove`). While such a record exists its branch counts as checked out and can't be checked out anywhere else.\n\nOnly the records go; branches and commits stay.";
const HELP_LOCK: &str = "git worktree lock --reason <why> <path> / git worktree unlock <path>\n\nA locked worktree is protected from `git worktree prune` and `remove` — useful for checkouts on removable drives or long CI runs.";
const HELP_REMOVE_WT: &str = "git worktree remove <path>\n\nDeletes the worktree's directory and git's record of it. Refuses if the worktree has modified or untracked files, or is locked. The branch it had checked out stays.

Afterwards grove deletes whatever git left of the directory (e.g. files held open on Windows) and parent directories that are empty now, such as <repo>.wt/.";
const HELP_FORCE_REMOVE_WT: &str = "git worktree remove --force <path>

Deletes the worktree's directory even though it has modified or untracked files; those files exist nowhere else and are gone for good. A locked worktree needs --force twice. The branch it had checked out stays.

Afterwards grove deletes whatever git left of the directory and parent directories that are empty now, such as <repo>.wt/.";
const HELP_MOVE_WT: &str = "git worktree move <path> <new-path>\n\nMoves a worktree's directory and updates git's records. The main worktree and locked worktrees can't be moved.";
const HELP_STAGE: &str = "git add -- <path> / git restore --staged -- <path>\n\nStaging puts the file's current content into the index, so the next commit includes it. Unstaging takes it back out of the index; your edits in the file are untouched.";
const HELP_COMMIT: &str = "git commit -m <message>\n\nRecords everything staged as a new commit on the current branch.\n\nUndo: `git reset --soft HEAD~1` keeps the changes staged; grove's u uses `git reset --keep <HEAD before>`.";
const HELP_DISCARD: &str = "git restore -- <path> / git clean -f -- <path>\n\nThrows away uncommitted edits to the file (or deletes the untracked file). These edits were never committed, so git can't bring them back.";
const HELP_SHOW: &str = "git show <commit>\n\nShows the commit's message and the full patch it introduced.";
const HELP_CHECKOUT: &str = "git switch --detach <commit>\n\nChecks out a commit directly instead of a branch (\"detached HEAD\"). Good for looking around or bisecting. Commits made there belong to no branch; create one with `git switch -c <name>` before leaving, or they'll be hard to find.";
const HELP_CHERRY: &str = "git cherry-pick <commit>\n\nCopies the changes of one commit onto the current branch as a new commit. The original stays where it is.\n\nStops on conflicts; abort returns to where you were.";
const HELP_REVERT: &str = "git revert --no-edit <commit>\n\nCreates a new commit that undoes the changes of <commit>. History isn't rewritten, so it's safe on shared branches.";
const HELP_RESET: &str = "git reset <mode> <commit>\n\nMoves the current branch to <commit>.\n  --soft   keeps all changes since then staged\n  --mixed  keeps them as unstaged edits\n  --keep   keeps your uncommitted edits, refuses if they'd be overwritten\n  --hard   throws away all uncommitted work — not recoverable\n\nCommits after <commit> stay reachable via the reflog for a while; grove's u can move back.";
const HELP_RESET_HARD_HEAD: &str = "git reset --hard HEAD

Puts the index and every tracked file back to the last commit: staged and unstaged edits, and unresolved merges, are thrown away. Untracked and ignored files are left alone (C removes untracked ones).

These edits were never committed, so git can't bring them back.";
const HELP_CLEAN: &str = "git clean -fd

Deletes every untracked file and directory in the worktree. Ignored files (build output, node_modules…) stay; tracked files aren't touched (H resets those).

Untracked files exist nowhere else, so they're gone for good.";
const HELP_DISCARD_ALL: &str = "git reset --hard HEAD && git clean -fd

Puts the worktree back exactly to its last commit: staged and unstaged edits are thrown away and untracked files and directories are deleted. Ignored files (build output, node_modules…) stay.

None of it was ever committed, so git can't bring it back.";
const HELP_STAGE_SELECTION: &str = "git add -- <paths> / git restore --staged -- <paths>

Checked files go into the index, so the next commit includes them; unchecking a staged file takes it back out. Your edits in the files are never touched. With c, the commit dialog opens once the files are staged.";
const HELP_TAG: &str = "git tag <name> <commit>\n\nCreates a lightweight tag: a fixed name for a commit, e.g. a release. Tags aren't pushed unless you push them explicitly.";
const HELP_COPY: &str = "Copy (grove only)\n\nCopies to the clipboard via the terminal (OSC 52). No git command runs.";
const HELP_PULL: &str = "git pull --ff-only --prune\n\nFetches and then fast-forwards your branch to its upstream. --ff-only refuses when both sides have new commits (diverged), instead of creating a merge commit behind your back; grove then offers rebase or merge. --prune drops remote-tracking branches deleted on the remote, so branches whose upstream is gone show up (X on the Branches screen deletes them).\n\nWithout an upstream (or on a detached HEAD) grove runs `git fetch --prune <remote>` instead: it downloads new commits and branches but never touches your branches or files.";
const HELP_PUSH: &str = "git push\n\nUploads your branch's new commits to its upstream. Rejected when the remote has commits you don't (someone else pushed); pull first, or force with --force-with-lease if you rewrote history on purpose.\n\nWithout an upstream, grove runs `git push -u <remote> <branch>`, which also sets it.";
const HELP_PREVIOUS: &str = "git switch -\n\nSwitches back to the branch you were on before.";
const HELP_PRUNE_MERGED: &str = "git branch -d <branches…>\n\nDeletes local branches whose commits are all in the main branch. -d still refuses anything unmerged, so nothing is lost. Branches checked out in a worktree are skipped.";
const HELP_COMMIT_PUSH: &str = "git add -A && git commit -m <message> && git push\n\nStages every change (including new and deleted files), commits it with your message and pushes the branch. Stops at the first step that fails; a rejected push (the remote has commits you don't) offers pull-then-push.\n\nWithout an upstream, the push is `git push -u <remote> <branch>`, which also sets it.\n\nUndo: u on the commit entry moves the branch back (`git reset --keep`); an already pushed commit stays on the remote.";
const HELP_UNTRACK: &str = "git rm --cached -r -- <paths>\n\nRemoves the files from the index only: git stops tracking them, but they stay on disk untouched and show up as untracked. The next commit records them as deleted from the repository (other clones lose the file when they pull).\n\nAdd the paths to .gitignore so they don't get added again; ctrl-g in the dialog checks tracked files that .gitignore already matches.\n\nUndo before committing: `git add <paths>`.";
const HELP_PRUNE_GONE: &str = "git branch -D <branches…>\n\nDeletes local branches whose upstream branch was deleted on the remote (shown as \"gone\"), typically after their pull request was merged. Pull (p) prunes remote-tracking branches, so gone upstreams show up after it.\n\n-D is used because squash- or rebase-merged branches don't look merged to git; the confirmation marks those as (unmerged). The current branch, the main branch and branches checked out in a worktree are skipped.\n\nUndo: grove records each branch's commit before deleting, so u recreates them all.";
const HELP_NEW_BRANCH: &str = "git switch -c <name>\n\nCreates a branch at the current commit and switches to it. Uncommitted changes come along.";
const HELP_PIPELINE: &str = "Run pipeline (grove only)\n\nRuns the saved command lines in order, in a shell (cmd on Windows, sh elsewhere), and stops at the first one that fails. It starts in the root of the active worktree, so relative paths work in every worktree of this repository.\n\nA step that is just `cd <dir>` carries over to the following steps, relative to where the previous step ran; a bare `cd` goes back to the worktree root. `cd x && build` affects only that one line.\n\nCommands can't read input: stdin is closed. Several pipelines can run at once, each once per worktree. Git and the rest of grove stay usable during a run; x cancels the run shown, including whatever it started. Runs aren't journaled and u can't undo them.

Colors: tools are asked for colored output (FORCE_COLOR, CLICOLOR_FORCE, CARGO_TERM_COLOR), and a plain `dotnet build`/`test`/`publish`… line gets -clp:ForceConsoleColor, since MSBuild otherwise colors only a real console.";

/// Builds every action grove offers, with preflight verdicts from the current snapshot.
pub struct ActionFactory<'a> {
    snap: &'a Snapshot,
    preflight: &'a HashMap<String, PreflightInfo>,
}

impl<'a> ActionFactory<'a> {
    pub fn new(snap: &'a Snapshot, preflight: &'a HashMap<String, PreflightInfo>) -> Self {
        ActionFactory { snap, preflight }
    }

    fn rel(&self, path: &Path) -> String {
        relative_to(path, &self.snap.workdir)
    }

    fn current(&self) -> String {
        self.snap.head_label()
    }

    fn main(&self) -> &str {
        self.snap.main.as_deref().unwrap_or("main")
    }

    // ---- branches -------------------------------------------------------------------

    pub fn switch(&self, b: &Branch) -> Action {
        if b.remote {
            return self.track(b);
        }
        let mut verdict = Verdict::Ok;
        if b.is_head {
            verdict = Verdict::blocked(format!("already on {}", b.name));
        } else if let Some(wt) = self.snap.other_worktree_with(&b.name) {
            verdict = Verdict::Blocked {
                reason: format!("already checked out in {}", self.snap.short_path(&wt.path)),
                alternative: Some(KeyBinding::enter()),
            };
        } else if let Some(info) = self.preflight.get(&b.name).filter(|i| !i.overlap.is_empty()) {
            let n = info.overlap.len();
            verdict = Verdict::Warn(format!(
                "{n} change{} would be overwritten — git will refuse; grove offers ways through",
                if n == 1 { "" } else { "s" }
            ));
        } else if let Some((_, behind)) = b.vs_main.filter(|(_, behind)| *behind > FAR_BEHIND) {
            verdict = Verdict::Warn(format!("{behind} commits behind {}", self.main()));
        }
        Action::new(KeyBinding::ch('s'), "switch", Plan::git(&["switch", &b.name]))
            .explain("switches branches; never touches files you haven't changed")
            .help(HELP_SWITCH)
            .verdict(verdict)
    }

    /// The long description the quick switcher shows under the command.
    pub fn switch_detail(&self, b: &Branch) -> String {
        let name = b.local_name(&self.snap.remotes);
        let dirty = self.snap.status.modified_count() + self.snap.status.count(ChangeArea::Untracked);
        let overlap = self.preflight.get(name).map(|i| i.overlap.len());
        let changes = match (dirty, overlap) {
            (0, _) => "Your checkout is clean.".to_string(),
            (n, Some(0)) => format!(
                "Your {n} local change{} don't overlap with it, so they come along.",
                if n == 1 { "" } else { "s" }
            ),
            (n, Some(k)) => format!("{k} of your {n} local changes differ on {name}; git will refuse."),
            (n, None) => format!("You have {n} local change{}; checking overlap…", if n == 1 { "" } else { "s" }),
        };
        if b.remote {
            format!("Creates local {name} tracking {}, then moves HEAD there. {changes}", b.name)
        } else {
            format!("Moves HEAD to {name}. {changes}")
        }
    }

    pub fn jump(&self, wt: &Worktree) -> Action {
        Action::new(KeyBinding::enter(), "jump", Plan::internal(InternalOp::OpenWorktree(wt.path.clone())))
            .explain("open that worktree in a new tab instead")
            .help(HELP_JUMP)
    }

    fn track(&self, b: &Branch) -> Action {
        let local = b.local_name(&self.snap.remotes).to_string();
        let mut action = Action::new(KeyBinding::ch('s'), "switch", Plan::git(&["switch", "--track", &b.name]))
            .explain(format!("creates local {local} tracking {} and switches to it", b.name))
            .help(HELP_TRACK);
        if self.snap.branches.iter().any(|l| !l.remote && l.name == local) {
            action.verdict = Verdict::blocked(format!("local branch {local} already exists — switch to it instead"));
        }
        action
    }

    pub fn switch_and_rebase(&self, b: &Branch) -> Action {
        let name = b.local_name(&self.snap.remotes).to_string();
        let mut plan = if b.remote { Plan::git(&["switch", "--track", &b.name]) } else { Plan::git(&["switch", &name]) };
        plan = plan.and(&["rebase", self.main()]);
        let mut action = Action::new(KeyBinding::ctrl('r'), "switch + rebase", plan)
            .explain(format!("switch to {name}, then replay its commits onto {}", self.main()))
            .help(HELP_REBASE);
        action.verdict = self.switch(b).verdict;
        action
    }

    pub fn create_branch(&self, name: &str) -> Action {
        Action::new(KeyBinding::enter(), "create", Plan::git(&["switch", "-c", name]))
            .explain(format!("creates {name} at {} and switches to it", self.current()))
            .help(HELP_NEW_BRANCH)
    }

    /// `git worktree add` for an existing branch (local or remote), then open it.
    pub fn branch_worktree(&self, b: &Branch) -> Action {
        let name = b.local_name(&self.snap.remotes).to_string();
        let path = self.snap.suggest_worktree_path(&name);
        let plan = if b.remote {
            self.worktree_add_plan(&name, Some(&b.name), &path, true, Vec::new(), true)
        } else {
            self.worktree_add_plan(&name, None, &path, false, Vec::new(), true)
        };
        let mut action = Action::new(KeyBinding::ch('w'), "worktree", plan)
            .explain(format!("open {name} in a new worktree at {} — your checkout stays as it is", self.rel(&path)))
            .help(HELP_WORKTREE_ADD);
        if let Some(wt) = (!b.remote).then(|| self.snap.other_worktree_with(&b.name)).flatten() {
            action.verdict = Verdict::blocked(format!("already checked out in {}", self.snap.short_path(&wt.path)));
        } else if b.is_head && !b.remote {
            action.verdict = Verdict::blocked("checked out right here");
        }
        action
    }

    pub fn worktree_add_plan(
        &self,
        branch: &str,
        base: Option<&str>,
        path: &Path,
        new_branch: bool,
        copy: Vec<PathBuf>,
        open: bool,
    ) -> Plan {
        let rel = self.rel(path);
        let mut args: Vec<OsString> = vec!["worktree".into(), "add".into()];
        if new_branch {
            if base.is_some_and(|b| self.snap.branches.iter().any(|r| r.remote && r.name == b)) {
                args.push("--track".into());
            }
            args.extend(["-b".into(), branch.into(), rel.into()]);
            if let Some(base) = base {
                args.push(base.into());
            }
        } else {
            args.extend([rel.into(), branch.into()]);
        }
        let mut plan = Plan::git_os(args);
        if !copy.is_empty() {
            plan = plan.and_step(Step::Copy { from: self.snap.workdir.clone(), to: path.to_path_buf(), files: copy });
        }
        if open {
            plan = plan.then(InternalOp::OpenWorktree(path.to_path_buf()));
        }
        plan
    }

    pub fn branch_actions(&self, b: &Branch) -> Vec<Action> {
        if b.remote {
            return self.remote_branch_actions(b);
        }
        let mut out = vec![self.switch(b)];
        if let Some(wt) = self.snap.other_worktree_with(&b.name) {
            out.push(self.jump(wt));
        } else if !b.is_head {
            out.push(self.branch_worktree(b));
        }
        let current = self.current();
        let mut merge = Action::new(KeyBinding::ch('m'), "merge", Plan::git(&["merge", "--no-ff", "--no-edit", &b.name]))
            .explain(format!("merges {} into {current} with a merge commit", b.name))
            .note("→ into current")
            .help(HELP_MERGE);
        let head_only = self.preflight.get(&b.name).map(|i| i.head_only);
        let mut rebase = Action::new(KeyBinding::ch('r'), "rebase", Plan::git(&["rebase", &b.name]))
            .explain(format!("replays your commits on top of {}, one by one; stops at the first conflict", b.name))
            .note(match head_only {
                Some(n) => format!("replays your {n} commit{}", if n == 1 { "" } else { "s" }),
                None => "replays your commits".to_string(),
            })
            .help(HELP_REBASE);
        if b.is_head {
            merge.verdict = Verdict::blocked("can't merge a branch into itself");
            rebase.verdict = Verdict::blocked("can't rebase a branch onto itself");
        } else if self.snap.status.branch.is_none() {
            rebase.verdict = Verdict::blocked("HEAD is detached — switch to a branch first");
        } else if b.vs_main.is_some_and(|(ahead, _)| ahead == 0) && self.snap.merged.contains(&b.name) {
            merge.note = "already merged — nothing to do".to_string();
        }
        out.push(merge);
        out.push(rebase);
        out.push(self.delete_branch(b));
        out.push(self.set_upstream(b));
        out.push(
            Action::new(KeyBinding::ch('R'), "rename", Plan::internal(InternalOp::Prompt(PromptKind::RenameBranch(b.name.clone()))))
                .explain(format!("rename {} (asks for the new name)", b.name))
                .help(HELP_RENAME),
        );
        out
    }

    pub fn delete_branch(&self, b: &Branch) -> Action {
        let mut action = Action::new(KeyBinding::ch('d'), "delete", Plan::git(&["branch", "-d", &b.name]))
            .explain(format!("deletes the branch name {}; u recreates it", b.name))
            .help(HELP_DELETE);
        if b.is_head {
            action.verdict = Verdict::blocked("refused: it's the current branch");
            action.note = "refused: current branch".to_string();
        } else if let Some(wt) = self.snap.worktrees.iter().find(|w| w.branch.as_deref() == Some(&b.name)) {
            action.verdict = Verdict::blocked(format!("refused: in use by worktree {}", self.snap.short_path(&wt.path)));
            action.note = "refused: in use".to_string();
        } else if self.snap.main.as_deref() != Some(&b.name) && !self.snap.merged.contains(&b.name) && b.upstream.is_none() {
            action.verdict = Verdict::Warn(format!("not merged into {} — -d will refuse", self.main()));
        }
        action
    }

    fn set_upstream(&self, b: &Branch) -> Action {
        let candidate = format!("{}/{}", self.snap.remote(), b.name);
        let has_remote = self.snap.branches.iter().any(|r| r.remote && r.name == candidate);
        if has_remote && b.upstream.as_deref() != Some(&candidate) {
            Action::new(
                KeyBinding::ch('u'),
                "upstream",
                Plan::git(&["branch", &format!("--set-upstream-to={candidate}"), &b.name]),
            )
            .explain(format!("makes {} track {candidate}", b.name))
            .help(HELP_UPSTREAM)
        } else {
            Action::new(KeyBinding::ch('u'), "upstream", Plan::internal(InternalOp::Prompt(PromptKind::SetUpstream(b.name.clone()))))
                .explain(format!("choose the remote branch {} tracks", b.name))
                .help(HELP_UPSTREAM)
        }
    }

    fn remote_branch_actions(&self, b: &Branch) -> Vec<Action> {
        let mut track = self.track(b);
        track.key = KeyBinding::enter();
        let mut merge = Action::new(KeyBinding::ch('m'), "merge", Plan::git(&["merge", "--no-ff", "--no-edit", &b.name]))
            .explain(format!("merges {} into {}", b.name, self.current()))
            .note("→ into current")
            .help(HELP_MERGE);
        let mut rebase = Action::new(KeyBinding::ch('r'), "rebase", Plan::git(&["rebase", &b.name]))
            .explain(format!("replays your commits on top of {}", b.name))
            .help(HELP_REBASE);
        if self.snap.status.branch.is_none() {
            merge.verdict = Verdict::blocked("HEAD is detached — switch to a branch first");
            rebase.verdict = merge.verdict.clone();
        }
        vec![track, self.branch_worktree(b), merge, rebase]
    }

    pub fn previous_branch(&self) -> Action {
        Action::new(KeyBinding::ch('-'), "previous", Plan::git(&["switch", "-"]))
            .explain("switches back to the branch you were on before")
            .help(HELP_PREVIOUS)
    }

    pub fn new_branch(&self) -> Action {
        Action::new(KeyBinding::ch('n'), "new", Plan::internal(InternalOp::Prompt(PromptKind::NewBranch)))
            .explain(format!("create a branch at {} and switch to it (asks for the name)", self.current()))
            .help(HELP_NEW_BRANCH)
    }

    pub fn prune_merged(&self) -> Action {
        let names: Vec<&str> = self
            .snap
            .local_branches()
            .filter(|b| self.snap.merged.contains(&b.name))
            .filter(|b| !b.is_head && self.snap.main.as_deref() != Some(&b.name))
            .filter(|b| !self.snap.worktrees.iter().any(|w| w.branch.as_deref() == Some(&b.name)))
            .map(|b| b.name.as_str())
            .collect();
        let mut args = vec!["branch", "-d"];
        args.extend(names.iter().copied());
        let mut action = Action::new(KeyBinding::ch('D'), "prune merged", Plan::git(&args))
            .explain(format!("deletes {} branch{} already merged into {}", names.len(), if names.len() == 1 { "" } else { "es" }, self.main()))
            .help(HELP_PRUNE_MERGED);
        if names.is_empty() {
            action.verdict = Verdict::blocked(format!("no merged branches to prune (relative to {})", self.main()));
        } else {
            action.confirm = Some(format!("Delete these merged branches?\n  {}", names.join("\n  ")));
        }
        action
    }

    /// `X` on Branches: delete local branches whose upstream was deleted on the remote.
    pub fn prune_gone(&self) -> Action {
        let names: Vec<&str> = self
            .snap
            .local_branches()
            .filter(|b| b.upstream_gone)
            .filter(|b| !b.is_head && self.snap.main.as_deref() != Some(&b.name))
            .filter(|b| !self.snap.worktrees.iter().any(|w| w.branch.as_deref() == Some(&b.name)))
            .map(|b| b.name.as_str())
            .collect();
        let mut args = vec!["branch", "-D"];
        args.extend(names.iter().copied());
        let n = names.len();
        let mut action = Action::new(KeyBinding::ch('X'), "prune gone", Plan::git(&args))
            .explain(format!("deletes {n} branch{} whose upstream is gone from the remote; u recreates them", if n == 1 { "" } else { "es" }))
            .help(HELP_PRUNE_GONE)
            .destructive();
        if names.is_empty() {
            action.verdict = Verdict::blocked("no branches with a gone upstream — p fetches with --prune");
        } else {
            let list: Vec<String> = names
                .iter()
                .map(|n| if self.snap.merged.contains(*n) { n.to_string() } else { format!("{n}  (unmerged)") })
                .collect();
            action.confirm = Some(format!("Delete these branches whose upstream is gone?\n  {}", list.join("\n  ")));
        }
        action
    }

    /// `K` on Branches: delete my remote branches that have no local branch, in one push
    /// per remote.
    pub fn prune_remote_mine(&self) -> Action {
        let snap = self.snap;
        let doomed: Vec<&Branch> = snap
            .remote_only()
            .filter(|b| snap.is_mine(b))
            .filter(|b| snap.main.as_deref() != Some(b.local_name(&snap.remotes)))
            .collect();
        let mut by_remote: Vec<(&str, Vec<&str>)> = Vec::new();
        for b in &doomed {
            let local = b.local_name(&snap.remotes);
            let remote = b.name.strip_suffix(local).and_then(|r| r.strip_suffix('/')).unwrap_or(snap.remote());
            match by_remote.iter_mut().find(|(r, _)| *r == remote) {
                Some((_, names)) => names.push(local),
                None => by_remote.push((remote, vec![local])),
            }
        }
        let mut plan = Plan::default();
        for (remote, names) in &by_remote {
            let mut args = vec!["push", *remote, "--delete"];
            args.extend(names.iter().copied());
            plan = plan.and(&args);
        }
        let n = doomed.len();
        let mut action = Action::new(KeyBinding::ch('K'), "prune my remote", plan)
            .explain(format!("deletes {n} remote branch{} you authored that have no local branch", if n == 1 { "" } else { "es" }))
            .help(HELP_PRUNE_REMOTE_MINE)
            .destructive();
        if snap.user_email.is_none() && snap.user_name.is_none() {
            action.verdict = Verdict::blocked("grove can't tell which branches are yours — set user.email or user.name first");
        } else if doomed.is_empty() {
            action.verdict = Verdict::blocked("no remote-only branches authored by you");
        } else {
            let name_w = doomed.iter().map(|b| b.name.chars().count()).max().unwrap_or(0).min(36);
            let rows: Vec<String> = doomed
                .iter()
                .map(|b| {
                    let row = format!("  {}  {}  {}  {}", pad(&b.name, name_w), short_oid(&b.oid), pad(&relative_age(b.time), 4), b.subject);
                    truncate(&row, 84)
                })
                .collect();
            let remotes: Vec<&str> = by_remote.iter().map(|(r, _)| *r).collect();
            action.confirm = Some(format!(
                "Delete {n} remote branch{} on {}? Everyone loses them.\n{}",
                if n == 1 { "" } else { "es" },
                remotes.join(", "),
                rows.join("\n")
            ));
        }
        action
    }

    // ---- worktrees ------------------------------------------------------------------

    pub fn worktree_actions(&self, wt: &Worktree) -> Vec<Action> {
        let here = crate::helpers::same_path(&wt.path, &self.snap.workdir);
        let rel = self.rel(&wt.path);
        let mut open = Action::new(KeyBinding::enter(), "open", Plan::internal(InternalOp::OpenWorktree(wt.path.clone())))
            .explain("switch grove to this worktree (new tab) — no git command runs")
            .help(HELP_OPEN_WT);
        if wt.prunable.is_some() {
            open.verdict = Verdict::blocked("the directory is gone — prune it instead");
        } else if here {
            open.verdict = Verdict::blocked("you're already here");
        }

        let any_prunable = self.snap.worktrees.iter().any(|w| w.prunable.is_some());
        let mut prune = Action::new(KeyBinding::ch('p'), "prune", Plan::git(&["worktree", "prune", "--verbose"]))
            .explain("drops git's records of worktrees whose directories are gone")
            .help(HELP_PRUNE);
        if !any_prunable {
            prune.verdict = Verdict::blocked("nothing to prune — every worktree directory exists");
        }

        let mut lock = if wt.locked.is_some() {
            Action::new(KeyBinding::ch('L'), "unlock", Plan::git(&["worktree", "unlock", &rel]))
                .explain("allows prune and remove again")
                .help(HELP_LOCK)
        } else {
            Action::new(KeyBinding::ch('L'), "lock", Plan::internal(InternalOp::Prompt(PromptKind::LockWorktree(wt.path.clone()))))
                .explain("protects it from prune and remove (asks for a reason)")
                .note("protect from prune")
                .help(HELP_LOCK)
        };
        if wt.is_main {
            lock.verdict = Verdict::blocked("the main worktree can't be locked");
        }

        let cleanup = Step::RemoveDir {
            path: wt.path.clone(),
            stop_at: self.snap.main_worktree.parent().map(Path::to_path_buf).unwrap_or_default(),
        };
        let mut remove = Action::new(KeyBinding::ch('x'), "remove", Plan::git(&["worktree", "remove", &rel]).and_step(cleanup.clone()))
            .explain("deletes the worktree directory; its branch stays")
            .note("refuses if dirty")
            .help(HELP_REMOVE_WT);
        remove.verdict = if wt.is_main {
            Verdict::blocked("the main worktree can't be removed")
        } else if here {
            Verdict::blocked("you're in it — open another worktree first")
        } else if wt.prunable.is_some() {
            Verdict::Blocked { reason: "the directory is already gone — prune instead".into(), alternative: Some(KeyBinding::ch('p')) }
        } else if let Some(reason) = &wt.locked {
            Verdict::blocked(if reason.is_empty() { "locked".to_string() } else { format!("locked: \"{reason}\"") })
        } else if let Some(d) = wt.dirty.filter(|d| !d.is_clean()) {
            Verdict::blocked(format!("has uncommitted work: {}", d.describe()))
        } else {
            Verdict::Ok
        };

        let mut force_args = vec!["worktree", "remove", "--force"];
        if wt.locked.is_some() {
            force_args.push("--force");
        }
        force_args.push(&rel);
        let mut lost = Vec::new();
        if let Some(d) = wt.dirty.filter(|d| !d.is_clean()) {
            lost.push(format!("Its uncommitted work is deleted for good: {}.", d.describe()));
        }
        if let Some(reason) = &wt.locked {
            lost.push(if reason.is_empty() { "It is locked.".to_string() } else { format!("It is locked: \"{reason}\".") });
        }
        let mut force = Action::new(KeyBinding::ch('X'), "force rm", Plan::git(&force_args).and_step(cleanup))
            .explain("deletes the worktree directory even with uncommitted work or a lock; its branch stays")
            .note("deletes uncommitted work")
            .help(HELP_FORCE_REMOVE_WT)
            .destructive()
            .confirm(format!("Force-remove {rel}? {}", if lost.is_empty() { "Nothing uncommitted is lost.".to_string() } else { lost.join(" ") }));
        force.verdict = if wt.is_main {
            Verdict::blocked("the main worktree can't be removed")
        } else if here {
            Verdict::blocked("you're in it — open another worktree first")
        } else if wt.prunable.is_some() {
            Verdict::Blocked { reason: "the directory is already gone — prune instead".into(), alternative: Some(KeyBinding::ch('p')) }
        } else {
            Verdict::Ok
        };

        let mut mv = Action::new(KeyBinding::ch('m'), "move", Plan::internal(InternalOp::Prompt(PromptKind::MoveWorktree(wt.path.clone()))))
            .explain("moves the worktree directory (asks for the new path)")
            .help(HELP_MOVE_WT);
        if wt.is_main {
            mv.verdict = Verdict::blocked("the main worktree can't be moved");
        } else if wt.locked.is_some() {
            mv.verdict = Verdict::blocked("locked — unlock first");
        }

        let [reset, clean, discard] = self.worktree_cleanup_actions(wt);
        if wt.prunable.is_some() {
            vec![prune, open, reset, clean, discard, lock, remove, force, mv]
        } else {
            vec![open, reset, clean, discard, prune, lock, remove, force, mv]
        }
    }

    /// `H` / `C` / `D` on the Worktrees screen: reset, clean, or both, in the selected
    /// worktree (run there, whichever worktree grove is in).
    fn worktree_cleanup_actions(&self, wt: &Worktree) -> [Action; 3] {
        let rel = self.snap.short_path(&wt.path);
        let dirty = wt.dirty.unwrap_or_default();
        let tracked = dirty.modified + dirty.staged + dirty.conflicted;
        let gone = if wt.prunable.is_some() {
            Some("the directory is gone — prune it instead")
        } else if wt.bare {
            Some("a bare repository has no files to reset")
        } else if wt.dirty.is_none() {
            Some("couldn't read its status")
        } else {
            None
        };
        let blocked_unless = |ok: bool, why: &str| match gone {
            Some(reason) => Verdict::blocked(reason),
            None if !ok => Verdict::blocked(why),
            None => Verdict::Ok,
        };
        let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });

        let reset = Action::new(KeyBinding::ch('H'), "reset hard", Plan::git(&["reset", "--hard", "HEAD"]).in_dir(wt.path.clone()))
            .explain(format!("throws away staged and unstaged edits in {rel} — not recoverable; untracked files stay"))
            .note("drops edits")
            .help(HELP_RESET_HARD_HEAD)
            .destructive()
            .confirm(format!("Throw away {} in {rel}? Not recoverable; untracked files stay.", plural(tracked, "change", "changes")))
            .verdict(blocked_unless(tracked > 0, "nothing to reset — no staged or unstaged changes"));
        let clean = Action::new(KeyBinding::ch('C'), "clean", Plan::git(&["clean", "-fd"]).in_dir(wt.path.clone()))
            .explain(format!("deletes untracked files and directories in {rel} — not recoverable; ignored files stay"))
            .note("deletes untracked")
            .help(HELP_CLEAN)
            .destructive()
            .confirm(format!(
                "Delete {} in {rel}? Not recoverable; ignored files stay.",
                plural(dirty.untracked, "untracked entry", "untracked entries")
            ))
            .verdict(blocked_unless(dirty.untracked > 0, "nothing untracked to clean"));
        let discard = Action::new(
            KeyBinding::ch('D'),
            "discard all",
            Plan::git(&["reset", "--hard", "HEAD"]).and(&["clean", "-fd"]).in_dir(wt.path.clone()),
        )
        .explain(format!("puts {rel} back to its last commit: edits dropped, untracked files deleted — not recoverable"))
        .note("back to HEAD")
        .help(HELP_DISCARD_ALL)
        .destructive()
        .confirm(format!("Discard all uncommitted work in {rel} ({})? Not recoverable; ignored files stay.", dirty.describe()))
        .verdict(blocked_unless(!dirty.is_clean(), "nothing to discard — the worktree is clean"));
        [reset, clean, discard]
    }

    // ---- status ---------------------------------------------------------------------

    pub fn file_actions(&self, fc: &FileChange) -> Vec<Action> {
        let path = fc.path.to_string_lossy().replace('\\', "/");
        let stage = match fc.area {
            ChangeArea::Staged => Action::new(KeyBinding::ch('a'), "unstage", Plan::git(&["restore", "--staged", "--", &path]))
                .explain("takes it out of the next commit; your edits stay"),
            _ => Action::new(KeyBinding::ch('a'), "stage", Plan::git(&["add", "--", &path]))
                .explain(if fc.area == ChangeArea::Conflicted { "marks the conflict as resolved" } else { "adds it to the next commit" }),
        }
        .help(HELP_STAGE);
        let mut discard = match fc.area {
            ChangeArea::Untracked => Action::new(KeyBinding::ch('X'), "delete", Plan::git(&["clean", "-f", "--", &path]))
                .explain("deletes the untracked file — not recoverable"),
            _ => Action::new(KeyBinding::ch('X'), "discard", Plan::git(&["restore", "--", &path]))
                .explain("throws away your edits to this file — not recoverable"),
        }
        .help(HELP_DISCARD)
        .destructive()
        .confirm(format!("Discard your changes to {path}? These edits were never committed."));
        if fc.area == ChangeArea::Staged {
            discard.verdict = Verdict::Blocked { reason: "staged — unstage it first".into(), alternative: Some(KeyBinding::ch('a')) };
        }
        vec![stage, self.commit(), self.stage_all(), discard]
    }

    pub fn commit(&self) -> Action {
        let staged = self.snap.status.count(ChangeArea::Staged);
        let mut action = Action::new(KeyBinding::ch('c'), "commit", Plan::internal(InternalOp::CommitDialog { then_switch: None }))
            .explain(format!("commit {staged} staged file{} (asks for a message)", if staged == 1 { "" } else { "s" }))
            .help(HELP_COMMIT);
        if staged == 0 {
            action.verdict = Verdict::Blocked { reason: "nothing staged — press a to stage".into(), alternative: Some(KeyBinding::ch('a')) };
        }
        action
    }

    /// `S` on the dashboard: asks for a message, then stages everything, commits and pushes.
    pub fn commit_push(&self) -> Action {
        let st = &self.snap.status;
        let n = st.changes.iter().map(|c| &c.path).collect::<std::collections::HashSet<_>>().len();
        let mut action = Action::new(
            KeyBinding::ch('S'),
            "commit & push",
            Plan::internal(InternalOp::Prompt(PromptKind::Commit { then_switch: None, push: true })),
        )
        .explain(format!("stages {n} changed file{}, commits and pushes (asks for a message)", if n == 1 { "" } else { "s" }))
        .help(HELP_COMMIT_PUSH);
        action.verdict = if n == 0 {
            Verdict::blocked("nothing to commit — the working tree is clean")
        } else if st.branch.is_none() {
            Verdict::blocked("HEAD is detached — switch to a branch first")
        } else if self.snap.remotes.is_empty() {
            Verdict::blocked("no remote configured")
        } else {
            Verdict::Ok
        };
        action
    }

    /// What the commit & push prompt runs for `message`.
    pub fn commit_and_push(&self, message: &str) -> Action {
        let st = &self.snap.status;
        let remote = self.snap.remote();
        let branch = st.branch.as_deref().unwrap_or("HEAD");
        let plan = Plan::git(&["add", "-A"]).and(&["commit", "-m", message]);
        let (plan, target) = match &st.upstream {
            Some(u) => (plan.and(&["push"]), u.clone()),
            None => (plan.and(&["push", "-u", remote, branch]), format!("{remote}/{branch} (sets it as upstream)")),
        };
        Action::new(KeyBinding::ch('S'), "commit & push", plan)
            .explain(format!("stages everything, commits and pushes to {target}"))
            .help(HELP_COMMIT_PUSH)
    }

    /// The untrack dialog's `ctrl-s`: `git rm --cached` the checked paths (folders end in `/`).
    pub fn untrack(&self, paths: &[String], files: usize) -> Action {
        let mut args = vec!["rm", "--cached", "-r", "--quiet", "--"];
        args.extend(paths.iter().map(|p| p.trim_end_matches('/')));
        let s = if files == 1 { "" } else { "s" };
        let mut action = Action::new(KeyBinding::ch('U'), "untrack", Plan::git(&args))
            .explain(format!("stops tracking {files} file{s}; they stay on disk as untracked files — add them to .gitignore to keep them out"))
            .help(HELP_UNTRACK);
        if paths.is_empty() {
            action.verdict = Verdict::blocked("nothing checked — space checks a file or folder");
        } else {
            let list: Vec<&str> = paths.iter().take(12).map(String::as_str).collect();
            let more = paths.len() - list.len();
            let tail = if more > 0 { format!("\n  … and {more} more") } else { String::new() };
            action.confirm = Some(format!(
                "Untrack {files} file{s}? They stay on disk; the next commit removes them from the repository.\n  {}{tail}",
                list.join("\n  ")
            ));
        }
        action
    }

    pub fn stage_all(&self) -> Action {
        Action::new(KeyBinding::ch('A'), "stage all", Plan::git(&["add", "-A"]))
            .explain("stages every change, including untracked files")
            .help(HELP_STAGE)
    }

    /// The stage dialog's `⏎` (and `c`, with `commit`): stage the checked paths, unstage
    /// the unchecked ones, and optionally open the commit dialog. `staged_after` is how
    /// many paths will have something staged once it ran.
    pub fn stage_selection(&self, add: &[String], unstage: &[String], staged_after: usize, commit: bool) -> Action {
        let mut plan = Plan::default();
        if !add.is_empty() {
            let mut args = vec!["add", "--"];
            args.extend(add.iter().map(String::as_str));
            plan = plan.and(&args);
        }
        if !unstage.is_empty() {
            let mut args = vec!["restore", "--staged", "--"];
            args.extend(unstage.iter().map(String::as_str));
            plan = plan.and(&args);
        }
        let files = |n: usize| format!("{n} file{}", if n == 1 { "" } else { "s" });
        let mut what = Vec::new();
        if !add.is_empty() {
            what.push(format!("stages {}", files(add.len())));
        }
        if !unstage.is_empty() {
            what.push(format!("unstages {}", files(unstage.len())));
        }
        let (key, label) = if commit { (KeyBinding::ch('c'), "stage + commit") } else { (KeyBinding::enter(), "stage") };
        let mut action = Action::new(key, label, plan).help(HELP_STAGE_SELECTION);
        if commit {
            action.plan = action.plan.then(InternalOp::CommitDialog { then_switch: None });
            what.push(format!("then asks for the message to commit {}", files(staged_after)));
            if staged_after == 0 {
                action.verdict = Verdict::blocked("nothing checked — space checks a file, a checks all");
            }
        } else if what.is_empty() {
            action.verdict = Verdict::blocked("nothing changed — space checks a file, a checks all");
        }
        action.explain(what.join(", "))
    }

    /// Global `H`: back to HEAD, dropping staged and unstaged edits.
    pub fn reset_hard_head(&self) -> Action {
        let st = &self.snap.status;
        let n = st.count(ChangeArea::Staged) + st.count(ChangeArea::Unstaged) + st.count(ChangeArea::Conflicted);
        let wt = self.snap.short_path(&self.snap.workdir);
        let mut action = Action::new(KeyBinding::ch('H'), "reset hard", Plan::git(&["reset", "--hard", "HEAD"]))
            .explain("throws away every staged and unstaged edit — not recoverable; untracked files stay")
            .help(HELP_RESET_HARD_HEAD)
            .destructive()
            .confirm(format!(
                "Throw away {n} changed file{} in {wt}? Not recoverable; untracked files stay.",
                if n == 1 { "" } else { "s" }
            ));
        if n == 0 {
            action.verdict = Verdict::blocked("nothing to reset — no staged or unstaged changes");
        }
        action
    }

    /// Global `C`: delete untracked files and directories.
    pub fn clean_untracked(&self) -> Action {
        let n = self.snap.status.count(ChangeArea::Untracked);
        let wt = self.snap.short_path(&self.snap.workdir);
        let mut action = Action::new(KeyBinding::ch('C'), "clean", Plan::git(&["clean", "-fd"]))
            .explain("deletes untracked files and directories — not recoverable; ignored files stay")
            .help(HELP_CLEAN)
            .destructive()
            .confirm(format!(
                "Delete {n} untracked entr{} in {wt}? Not recoverable; ignored files stay.",
                if n == 1 { "y" } else { "ies" }
            ));
        if n == 0 {
            action.verdict = Verdict::blocked("nothing untracked to clean");
        }
        action
    }

    // ---- commits --------------------------------------------------------------------

    pub fn commit_actions(&self, c: &Commit) -> Vec<Action> {
        let short = short_oid(&c.oid).to_string();
        let current = self.current();
        let diff = Action::new(KeyBinding::enter(), "diff", Plan::git(&["show", "--stat", "--patch", &short]).with_output())
            .explain("shows the full commit and patch")
            .help(HELP_SHOW);
        let checkout = Action::new(KeyBinding::ch('c'), "checkout", Plan::git(&["switch", "--detach", &short]))
            .explain("looks at this commit directly; HEAD is detached until you switch back")
            .verdict(Verdict::Warn("detaches HEAD — commits made there belong to no branch".into()))
            .confirm(format!("Check out {short} with a detached HEAD?"))
            .help(HELP_CHECKOUT);
        let mut pick = Action::new(KeyBinding::ch('p'), "cherry-pick", Plan::git(&["cherry-pick", &short]))
            .explain(format!("copies this commit onto {current} as a new commit; the original stays where it is"))
            .help(HELP_CHERRY);
        let mut revert = Action::new(KeyBinding::ch('R'), "revert", Plan::git(&["revert", "--no-edit", &short]))
            .explain(format!("adds a commit on {current} that undoes this one"))
            .help(HELP_REVERT);
        if c.parents.len() > 1 {
            pick.verdict = Verdict::blocked("merge commit — pick the individual commits instead");
            revert.verdict = Verdict::blocked("merge commit — use `git revert -m 1` from the : prompt");
        }
        let reset = Action::new(KeyBinding::ch('x'), "reset to here", Plan::internal(InternalOp::ResetMenu(c.oid.clone())))
            .explain(format!("moves {current} to {short} (choose soft / mixed / keep)"))
            .help(HELP_RESET);
        let tag = Action::new(KeyBinding::ch('t'), "tag", Plan::internal(InternalOp::Prompt(PromptKind::Tag(c.oid.clone()))))
            .explain(format!("names {short} with a tag (asks for the name)"))
            .help(HELP_TAG);
        let copy = Action::new(KeyBinding::ch('y'), "copy hash", Plan::internal(InternalOp::Copy(c.oid.clone())))
            .explain("copies the full hash to the clipboard")
            .help(HELP_COPY);
        vec![diff, checkout, pick, revert, reset, tag, copy]
    }

    /// The `x` submenu. `--hard` sits last, red, behind a red confirm.
    pub fn reset_actions(&self, oid: &str) -> Vec<Action> {
        let short = short_oid(oid).to_string();
        let current = self.current();
        let mut keep = Action::new(KeyBinding::ch('k'), "keep", Plan::git(&["reset", "--keep", &short]))
            .explain(format!("moves {current} to {short}; keeps your uncommitted edits, refuses if they'd be lost"))
            .help(HELP_RESET);
        let soft = Action::new(KeyBinding::ch('s'), "soft", Plan::git(&["reset", "--soft", &short]))
            .explain(format!("moves {current} to {short}; changes since then stay staged"))
            .help(HELP_RESET);
        let mixed = Action::new(KeyBinding::ch('m'), "mixed", Plan::git(&["reset", "--mixed", &short]))
            .explain(format!("moves {current} to {short}; changes since then become unstaged edits"))
            .help(HELP_RESET);
        let hard = Action::new(KeyBinding::ch('H'), "hard", Plan::git(&["reset", "--hard", &short]))
            .explain("throws away all uncommitted work — not recoverable")
            .help(HELP_RESET)
            .destructive()
            .confirm(format!("Reset --hard to {short}? Uncommitted work in this worktree is lost for good."));
        if self.snap.status.branch.is_none() {
            keep.verdict = Verdict::Warn("HEAD is detached — only HEAD moves".into());
        }
        vec![keep, soft, mixed, hard]
    }

    // ---- pipelines ------------------------------------------------------------------

    pub fn run_pipeline(&self, p: &Pipeline, running: bool) -> Action {
        let mut action = Action::new(KeyBinding::enter(), "run", Plan::internal(InternalOp::RunPipeline(p.clone())))
            .explain(p.display())
            .help(HELP_PIPELINE);
        if running {
            action.verdict = Verdict::blocked("already running in this worktree — x cancels it");
        } else if p.steps.is_empty() {
            action.verdict = Verdict::Blocked { reason: "no steps yet — press a to add one".into(), alternative: Some(KeyBinding::ch('a')) };
        }
        action
    }

    pub fn delete_pipeline(&self, p: &Pipeline) -> Action {
        Action::new(KeyBinding::ch('d'), "delete", Plan::internal(InternalOp::DeletePipeline(p.clone())))
            .explain(p.display())
            .destructive()
            .confirm(format!("Delete pipeline {}?", p.name))
    }

    // ---- remote ---------------------------------------------------------------------

    /// `p`: pull when the branch tracks something, otherwise just fetch.
    pub fn pull(&self) -> Action {
        let st = &self.snap.status;
        let remote = self.snap.remote().to_string();
        let mut action = match (&st.branch, &st.upstream) {
            (Some(_), Some(u)) => {
                let mut a = Action::new(KeyBinding::ch('p'), "pull", Plan::git(&["pull", "--ff-only", "--prune"]))
                    .explain(format!("fetches and fast-forwards to {u}; refuses to create merges behind your back"))
                    .help(HELP_PULL);
                if st.ahead > 0 && st.behind > 0 {
                    a.verdict = Verdict::Warn(format!(
                        "diverged: {} local and {} upstream commits — --ff-only will refuse",
                        st.ahead, st.behind
                    ));
                }
                a
            }
            (b, _) => {
                let why = match b {
                    None => "HEAD is detached".to_string(),
                    Some(b) => format!("{b} has no upstream"),
                };
                Action::new(KeyBinding::ch('p'), "fetch", Plan::git(&["fetch", "--prune", &remote]))
                    .explain(format!("{why}, so this only fetches from {remote}; your branches and files stay as they are"))
                    .help(HELP_PULL)
            }
        };
        if self.snap.remotes.is_empty() {
            action.verdict = Verdict::blocked("no remote configured");
        }
        action
    }

    pub fn push(&self) -> Action {
        let st = &self.snap.status;
        let remote = self.snap.remote().to_string();
        let Some(branch) = st.branch.clone() else {
            return Action::new(KeyBinding::ch('P'), "push", Plan::git(&["push"]))
                .help(HELP_PUSH)
                .verdict(Verdict::blocked("HEAD is detached — nothing to push"));
        };
        if st.upstream.is_none() {
            let mut action = Action::new(KeyBinding::ch('P'), "push", Plan::git(&["push", "-u", &remote, &branch]))
                .explain(format!("uploads {branch} and sets {remote}/{branch} as its upstream"))
                .help(HELP_PUSH)
                .verdict(Verdict::Warn(format!("no upstream yet — -u sets {remote}/{branch}")));
            if self.snap.remotes.is_empty() {
                action.verdict = Verdict::blocked("no remote configured");
            }
            return action;
        }
        let mut action = Action::new(KeyBinding::ch('P'), "push", Plan::git(&["push"]))
            .explain(format!("uploads {} commit{} to {}", st.ahead, if st.ahead == 1 { "" } else { "s" }, st.upstream.as_deref().unwrap_or("")))
            .help(HELP_PUSH);
        if st.behind > 0 {
            action.verdict = Verdict::Warn(format!("upstream has {} commit{} you don't — push will be rejected", st.behind, if st.behind == 1 { "" } else { "s" }));
        } else if st.ahead == 0 {
            action.verdict = Verdict::Warn("nothing to push — already up to date".into());
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(name: &str, track: &str) -> Branch {
        let up = if track.is_empty() { String::new() } else { format!("origin/{name}") };
        let raw = format!("refs/heads/{name}\0{name}\0abc\0{up}\0{track}\0100\0 \0\0\0subj\n");
        Branch::parse_for_each_ref(raw.as_bytes()).remove(0)
    }

    fn snap() -> Snapshot {
        let mut head = branch("main", "");
        head.is_head = true;
        let mut snap = Snapshot {
            branches: vec![head, branch("gone-a", "[gone]"), branch("gone-wt", "[gone]"), branch("kept", "[ahead 1]"), branch("gone-b", "[gone]")],
            main: Some("main".into()),
            remotes: vec!["origin".into()],
            worktrees: vec![Worktree { branch: Some("gone-wt".into()), ..Default::default() }],
            ..Default::default()
        };
        snap.merged.insert("gone-a".into());
        snap.status.branch = Some("main".into());
        snap
    }

    #[test]
    fn prune_gone_skips_head_main_and_worktrees() {
        let snap = snap();
        let pre = HashMap::new();
        let a = ActionFactory::new(&snap, &pre).prune_gone();
        assert_eq!(a.plan.display(Path::new(".")), "git branch -D gone-a gone-b");
        assert!(a.destructive && !a.verdict.is_blocked());
        let confirm = a.confirm.unwrap();
        assert!(confirm.contains("gone-b  (unmerged)") && !confirm.contains("gone-a  (unmerged)"));
    }

    fn remote(name: &str, email: &str) -> Branch {
        let raw = format!("refs/remotes/origin/{name}\0origin/{name}\0abc1234def\0\0\0100\0 \0\0\0subj\0Someone\0{email}\n");
        Branch::parse_for_each_ref(raw.as_bytes()).remove(0)
    }

    #[test]
    fn prune_remote_mine_deletes_only_my_remote_only_branches() {
        let mut snap = snap();
        snap.branches.extend([
            remote("kept", "me@x.org"),
            remote("mine-a", "ME@x.org"),
            remote("theirs", "other@x.org"),
            remote("mine-b", "me@x.org"),
            remote("main", "me@x.org"),
        ]);
        let pre = HashMap::new();
        assert!(ActionFactory::new(&snap, &pre).prune_remote_mine().verdict.is_blocked(), "no identity → blocked");
        snap.user_email = Some("me@x.org".into());
        let a = ActionFactory::new(&snap, &pre).prune_remote_mine();
        assert_eq!(a.plan.display(Path::new(".")), "git push origin --delete mine-a mine-b");
        assert!(a.destructive && !a.verdict.is_blocked());
        let confirm = a.confirm.unwrap();
        assert!(confirm.contains("origin/mine-a") && confirm.contains("abc1234") && !confirm.contains("theirs"));
        snap.user_email = Some("nobody@x.org".into());
        assert!(ActionFactory::new(&snap, &pre).prune_remote_mine().verdict.is_blocked());
    }

    #[test]
    fn commit_and_push_stages_commits_and_pushes() {
        let mut snap = snap();
        let pre = HashMap::new();
        let a = ActionFactory::new(&snap, &pre).commit_and_push("msg");
        assert_eq!(a.plan.steps.len(), 3);
        assert!(a.plan.display(Path::new(".")).ends_with("git push -u origin main"));
        snap.status.upstream = Some("origin/main".into());
        let a = ActionFactory::new(&snap, &pre).commit_and_push("msg");
        assert!(a.plan.display(Path::new(".")).starts_with("git add -A && git commit -m msg && git push"));
        // a clean tree has nothing to commit
        assert!(ActionFactory::new(&snap, &pre).commit_push().verdict.is_blocked());
    }

    #[test]
    fn untrack_collapses_into_one_command() {
        let snap = snap();
        let pre = HashMap::new();
        let a = ActionFactory::new(&snap, &pre).untrack(&["target/".into(), "notes.txt".into()], 7);
        assert_eq!(a.plan.display(Path::new(".")), "git rm --cached -r --quiet -- target notes.txt");
        assert!(a.confirm.unwrap().starts_with("Untrack 7 files?"));
        assert!(ActionFactory::new(&snap, &pre).untrack(&[], 0).verdict.is_blocked());
    }
}
