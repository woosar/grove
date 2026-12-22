use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::{Branch, Commit, DirtySummary, GitOutput, GraphRow, LaneAllocator, RepoStatus, Worktree};
use crate::helpers::{branch_slug, lossy, parse_numstat_z, same_path, short_path};

/// Everything grove knows about the active worktree at one point in time.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// Top level of the active worktree.
    pub workdir: PathBuf,
    /// The common git dir; groups all worktrees of one repo in the journal.
    pub common_dir: PathBuf,
    pub main_worktree: PathBuf,
    pub repo_name: String,
    pub status: RepoStatus,
    /// Local and remote branches, most recently committed first.
    pub branches: Vec<Branch>,
    pub worktrees: Vec<Worktree>,
    /// Local branches fully merged into the main branch.
    pub merged: HashSet<String>,
    pub main: Option<String>,
    pub remotes: Vec<String>,
    pub recent: Vec<Commit>,
    pub recent_graph: Vec<GraphRow>,
    /// `git config user.name` / `user.email`, used to tell which branches are mine.
    pub user_name: Option<String>,
    pub user_email: Option<String>,
}

impl Snapshot {
    /// `(toplevel, common git dir)` of the repository containing `cwd`.
    pub fn locate(cwd: &Path) -> Result<(PathBuf, PathBuf), GitOutput> {
        let args = crate::helpers::to_os_args(&["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-common-dir"]);
        let out = GitOutput::run(&args, cwd);
        if !out.ok() {
            return Err(out);
        }
        let text = out.stdout_text();
        let mut lines = text.lines();
        let top = PathBuf::from(lines.next().unwrap_or_default());
        let common = PathBuf::from(lines.next().unwrap_or_default());
        Ok((top, common))
    }

    pub fn load(cwd: &Path) -> Result<Snapshot> {
        let (workdir, common_dir) = Self::locate(cwd)
            .map_err(|o| anyhow::anyhow!("{}", o.stderr_text().trim()))?;
        let wd = workdir.as_path();

        let raw_status = GitOutput::read(wd, &["status", "--porcelain=v2", "--branch", "-z"])?;
        let unstaged = parse_numstat_z(&GitOutput::read(wd, &["diff", "--numstat", "-z"]).unwrap_or_default());
        let staged = parse_numstat_z(&GitOutput::read(wd, &["diff", "--cached", "--numstat", "-z"]).unwrap_or_default());
        let status = RepoStatus::parse(&raw_status, &staged, &unstaged);

        let remotes: Vec<String> = lossy(&GitOutput::read(wd, &["remote"]).unwrap_or_default())
            .lines()
            .map(str::to_string)
            .collect();
        let main = Self::detect_main(wd, &remotes);
        let config = |key: &str| {
            GitOutput::read(wd, &["config", "--get", key])
                .ok()
                .map(|b| lossy(&b).trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let user_name = config("user.name");
        let user_email = config("user.email");

        let refs = ["for-each-ref", "--sort=-committerdate", "", "refs/heads", "refs/remotes"];
        let mut branches = None;
        if let Some(m) = &main {
            let mut args = refs;
            let fmt = Branch::format(Some(m));
            args[2] = &fmt;
            // ahead-behind needs git ≥ 2.41; fall back below when it is refused
            branches = GitOutput::read(wd, &args).ok().map(|b| Branch::parse_for_each_ref(&b));
        }
        let branches = match branches {
            Some(b) => b,
            None => {
                let mut args = refs;
                let fmt = Branch::format(None);
                args[2] = &fmt;
                Branch::parse_for_each_ref(&GitOutput::read(wd, &args).context("reading branches")?)
            }
        };

        let merged: HashSet<String> = match &main {
            Some(m) => lossy(
                &GitOutput::read(wd, &["for-each-ref", &format!("--merged={m}"), "--format=%(refname:short)", "refs/heads"])
                    .unwrap_or_default(),
            )
            .lines()
            .map(str::to_string)
            .collect(),
            None => HashSet::new(),
        };

        let mut worktrees = Worktree::list(wd)?;
        for wt in &mut worktrees {
            if wt.bare || wt.prunable.is_some() || !wt.path.is_dir() {
                continue;
            }
            wt.dirty = GitOutput::read(&wt.path, &["status", "--porcelain=v2", "-z"])
                .ok()
                .map(|b| DirtySummary::from_porcelain_v2(&b));
        }
        let main_worktree = worktrees.first().map(|w| w.path.clone()).unwrap_or_else(|| workdir.clone());
        let repo_name = main_worktree
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "repo".to_string());

        let recent = match status.oid {
            Some(_) => Commit::parse_log(
                &GitOutput::read(wd, &["log", "--all", "--topo-order", "-z", Commit::FORMAT, "-n", "80"]).unwrap_or_default(),
                &remotes,
            ),
            None => Vec::new(),
        };
        let mut lanes = LaneAllocator::new();
        let recent_graph = recent.iter().map(|c| lanes.push(&c.oid, &c.parents)).collect();

        Ok(Snapshot {
            workdir,
            common_dir,
            main_worktree,
            repo_name,
            status,
            branches,
            worktrees,
            merged,
            main,
            remotes,
            recent,
            recent_graph,
            user_name,
            user_email,
        })
    }

    fn detect_main(wd: &Path, remotes: &[String]) -> Option<String> {
        let exists = |name: &str| {
            GitOutput::read(wd, &["show-ref", "--verify", "--quiet", &format!("refs/heads/{name}")]).is_ok()
        };
        for remote in remotes {
            if let Ok(out) = GitOutput::read(wd, &["symbolic-ref", "--short", "-q", &format!("refs/remotes/{remote}/HEAD")]) {
                let full = lossy(&out).trim().to_string();
                if let Some(name) = full.strip_prefix(&format!("{remote}/"))
                    && exists(name)
                {
                    return Some(name.to_string());
                }
            }
        }
        ["main", "master", "trunk"].into_iter().find(|n| exists(n)).map(str::to_string)
    }

    /// The cheap poll: raw `git status` output, compared between ticks.
    pub fn probe(cwd: &Path) -> Vec<u8> {
        GitOutput::read(cwd, &["status", "--porcelain=v2", "--branch", "-z"]).unwrap_or_default()
    }

    pub fn current_branch(&self) -> Option<&str> {
        self.status.branch.as_deref()
    }

    pub fn head_label(&self) -> String {
        match (&self.status.branch, &self.status.oid) {
            (Some(b), _) => b.clone(),
            (None, Some(oid)) => format!("detached at {}", &oid[..oid.len().min(7)]),
            (None, None) => "no commits yet".to_string(),
        }
    }

    pub fn local_branches(&self) -> impl Iterator<Item = &Branch> {
        self.branches.iter().filter(|b| !b.remote)
    }

    /// Remote branches with no local branch of the same name.
    pub fn remote_only(&self) -> impl Iterator<Item = &Branch> {
        self.branches
            .iter()
            .filter(|b| b.remote && !self.branches.iter().any(|l| !l.remote && l.name == b.local_name(&self.remotes)))
    }

    /// Whether the tip of `b` was authored by me: same email as `user.email`
    /// (ignoring case), or else the same name as `user.name`.
    pub fn is_mine(&self, b: &Branch) -> bool {
        let email = self.user_email.as_deref().is_some_and(|e| !b.author_email.is_empty() && e.eq_ignore_ascii_case(&b.author_email));
        let name = self.user_name.as_deref().is_some_and(|n| !b.author.is_empty() && n == b.author);
        email || name
    }

    /// Another worktree that has `branch` checked out.
    pub fn other_worktree_with(&self, branch: &str) -> Option<&Worktree> {
        self.worktrees
            .iter()
            .find(|w| w.branch.as_deref() == Some(branch) && !same_path(&w.path, &self.workdir))
    }

    pub fn remote(&self) -> &str {
        self.remotes
            .iter()
            .find(|r| *r == "origin")
            .or(self.remotes.first())
            .map(String::as_str)
            .unwrap_or("origin")
    }

    pub fn short_path(&self, path: &Path) -> String {
        short_path(path, &self.main_worktree)
    }

    /// `../<repo>.wt/<branch-slug>` next to the main checkout.
    pub fn suggest_worktree_path(&self, branch: &str) -> PathBuf {
        let parent = self.main_worktree.parent().map(Path::to_path_buf).unwrap_or_default();
        let base = parent.join(format!("{}.wt", self.repo_name));
        let slug = branch_slug(branch);
        let mut candidate = base.join(&slug);
        let mut n = 2;
        while candidate.exists() || self.worktrees.iter().any(|w| same_path(&w.path, &candidate)) {
            candidate = base.join(format!("{slug}-{n}"));
            n += 1;
        }
        candidate
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, OpenOptions};
    use std::time::{Duration, SystemTime};

    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let out = GitOutput::run(&crate::helpers::to_os_args(args), dir);
        assert!(out.ok(), "git {args:?}: {}", out.stderr_text());
    }

    /// Gives `file` a modification time that its index entry doesn't have. Days in the
    /// past, so that the entry never looks "racily clean" to git.
    fn make_stale(file: &Path, days_ago: u64) {
        let time = SystemTime::now() - Duration::from_secs(days_ago * 24 * 60 * 60);
        OpenOptions::new().write(true).open(file).unwrap().set_modified(time).unwrap();
    }

    #[test]
    fn background_reads_leave_the_index_alone() {
        let root = std::env::temp_dir().join(format!("grove-snapshot-index-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let repo = root.join("repo");
        let linked = root.join("linked");
        fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["config", "core.autocrlf", "false"]);
        git(&repo, &["config", "user.name", "grove"]);
        git(&repo, &["config", "user.email", "grove@example.com"]);
        fs::write(repo.join("file.txt"), "content\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "init"]);
        git(&repo, &["worktree", "add", "-q", "-b", "other", "../linked"]);
        let indexes = || [repo.join(".git/index"), repo.join(".git/worktrees/linked/index")].map(|index| fs::read(index).unwrap());

        make_stale(&repo.join("file.txt"), 1);
        make_stale(&linked.join("file.txt"), 1);
        let before = indexes();
        assert!(!Snapshot::probe(&repo).is_empty());
        assert!(indexes() == before, "probe rewrote an index");
        let snap = Snapshot::load(&repo).unwrap();
        assert!(indexes() == before, "load rewrote an index");
        assert_eq!(snap.worktrees.len(), 2);
        assert!(snap.status.changes.is_empty(), "a new modification time is not a change");

        // the entries really were stale: a `git status` the user runs does refresh them
        git(&repo, &["status"]);
        git(&linked, &["status"]);
        let after = indexes();
        assert!(after[0] != before[0] && after[1] != before[1], "git status had nothing to refresh");
        let _ = fs::remove_dir_all(root);
    }
}
