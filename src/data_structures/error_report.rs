use std::path::{Path, PathBuf};

use super::{AffectedItem, GitOutput, GroveError, Plan, Remedy, RepoStatus, Snapshot};
use crate::helpers::{lossy, same_path, to_os_args};

/// Everything the error dialog shows for one failed command.
#[derive(Clone, Debug)]
pub struct ErrorReport {
    pub error: GroveError,
    pub args: Vec<String>,
    pub exit: Option<i32>,
    pub duration_ms: i64,
    pub entry_id: Option<i64>,
    /// Raw git output, stderr first, verbatim.
    pub raw: String,
    pub affected: Vec<AffectedItem>,
    pub remedies: Vec<Remedy>,
    /// The active worktree, which commands are displayed relative to. The remedies run
    /// where the command failed.
    pub cwd: PathBuf,
}

impl ErrorReport {
    /// Classifies the failure and gathers the extra context the dialog needs; may run
    /// a few read-only git commands, so call it off the UI thread. `retry` is the failed
    /// step and everything after it, set to run in the directory where it failed. `snap`
    /// is of the active worktree, which may be another one.
    pub fn build(args: &[String], out: &GitOutput, entry_id: Option<i64>, snap: &Snapshot, retry: &Plan) -> ErrorReport {
        let stderr = lossy(&out.stderr);
        let stdout = lossy(&out.stdout);
        let combined = format!("{stderr}\n{stdout}");
        let error = GroveError::classify(args, out.status, &combined);
        let dir = retry.cwd.as_deref().unwrap_or(&snap.workdir);
        let elsewhere = (!same_path(dir, &snap.workdir)).then(|| Self::snapshot_of(dir, snap));
        let failed = elsewhere.as_ref().unwrap_or(snap);
        let affected = match &error {
            GroveError::WouldOverwrite { files, target, .. } => {
                let touching = |f: &str| -> usize {
                    let Some(t) = target else { return 0 };
                    let argv = to_os_args(&["rev-list", "--count", &format!("HEAD..{t}"), "--", f]);
                    let out = GitOutput::run(&argv, &failed.workdir);
                    out.stdout_text().trim().parse().unwrap_or(0)
                };
                GroveError::affected_files(files, target.as_deref(), failed, touching)
            }
            GroveError::MergeConflict { files, .. } => files
                .iter()
                .map(|f| AffectedItem { marker: 'U', name: f.clone(), detail: "changed on both sides".into(), fine: false })
                .collect(),
            GroveError::LockFile { path } => vec![GroveError::affected_lock(path, dir)],
            _ => Vec::new(),
        };
        let mut remedies = error.remedies(args, failed, &affected, retry);
        if !same_path(&failed.workdir, &snap.workdir) {
            remedies = Remedy::open_instead(remedies, &failed.workdir);
        }
        if elsewhere.is_some() {
            remedies = remedies.into_iter().map(|r| r.in_dir(dir)).collect();
        }
        let raw = if stdout.trim().is_empty() || !combined.contains("CONFLICT") {
            stderr.trim_end().to_string()
        } else {
            format!("{}\n{}", stdout.trim_end(), stderr.trim_end()).trim().to_string()
        };
        ErrorReport {
            error,
            args: args.to_vec(),
            exit: out.status,
            duration_ms: out.duration_ms,
            entry_id,
            raw,
            affected,
            remedies,
            cwd: snap.workdir.clone(),
        }
    }

    /// The state of the worktree at `dir`. If it can't be read, what `active` knows about
    /// the repository, without the files and the branch of the active worktree.
    fn snapshot_of(dir: &Path, active: &Snapshot) -> Snapshot {
        Snapshot::load(dir)
            .unwrap_or_else(|_| Snapshot { workdir: dir.to_path_buf(), status: RepoStatus::default(), ..active.clone() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remedies_stay_out_of_the_active_worktree_when_the_failed_one_is_unreadable() {
        let gone = std::env::temp_dir().join(format!("grove-gone-{}", std::process::id()));
        let snap = Snapshot { workdir: std::env::temp_dir().join("grove-active"), ..Default::default() };
        let out = GitOutput { status: Some(1), stdout: b"CONFLICT (content): Merge conflict in a".to_vec(), ..Default::default() };
        let args = ["merge".to_string(), "main".to_string()];
        let report = ErrorReport::build(&args, &out, None, &snap, &Plan::git(&args).in_dir(gone.clone()));
        assert_eq!(report.remedies.len(), 3);
        assert!(report.remedies.iter().filter(|r| !r.plan.is_internal()).all(|r| r.plan.cwd.as_ref() == Some(&gone)));
        assert!(report.remedies.iter().all(|r| !matches!(r.plan.then, Some(super::super::InternalOp::GoTo(_)))));
    }
}
