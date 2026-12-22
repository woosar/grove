use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;

use ratatui::style::Style;

use super::{
    Commit, CommitDetail, ErrorReport, GitOutput, Job, JobResult, Journal, JournalEntry, PipelineEvent, Plan, PreflightInfo,
    RunOutcome, RunRequest, ShellProcess, Snapshot, Step, StepState, StyledLine,
};
use crate::helpers::{cd_target, force_console_color, is_mutating, lexical_join, local_hms, lossy, next_dir, norm_path, now_ms, relative_to, remove_leftover_dir, remove_lock_file, to_string_args};

/// Runs the steps in order, stopping at the first that doesn't succeed. A step that is
/// just `cd` moves the following steps; grove handles it, since a shell would forget.
fn run_pipeline(run: u64, steps: &[String], root: &Path, cancel: &AtomicBool, tx: &Sender<JobResult>) {
    let emit = |event| {
        let _ = tx.send(JobResult::Pipeline { run, event });
    };
    let root = lexical_join(root, Path::new(""));
    let mut dir = root.clone();
    for (step, line) in steps.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        emit(PipelineEvent::StepStarted { step, dir: dir.clone() });
        let state = if let Some(target) = cd_target(line) {
            let next = next_dir(&root, &dir, target);
            if next.is_dir() {
                dir = next;
                StepState::Done
            } else {
                emit(PipelineEvent::Output(StyledLine::plain(format!("no such directory: {}", next.display()), Style::default())));
                StepState::Failed(None)
            }
        } else {
            match ShellProcess::spawn(&force_console_color(line), &dir).and_then(|p| p.wait(cancel, |l, partial| emit(if partial { PipelineEvent::Partial(l) } else { PipelineEvent::Output(l) }))) {
                Ok(Some(0)) => StepState::Done,
                Ok(_) if cancel.load(Ordering::Relaxed) => StepState::Cancelled,
                Ok(code) => StepState::Failed(code),
                Err(e) => {
                    emit(PipelineEvent::Output(StyledLine::plain(format!("couldn't run it: {e}"), Style::default())));
                    StepState::Failed(None)
                }
            }
        };
        emit(PipelineEvent::StepFinished { step, state });
        if state != StepState::Done {
            break;
        }
    }
    emit(PipelineEvent::Finished);
}

/// Background execution. Mutating plans run one at a time on a dedicated thread (two
/// git operations must never race on one index); reads each get a short-lived thread.
pub struct Worker {
    run_tx: Sender<RunRequest>,
    res_tx: Sender<JobResult>,
    res_rx: Receiver<JobResult>,
}

fn rev_parse(cwd: &Path, what: &str) -> Option<String> {
    GitOutput::read(cwd, &["rev-parse", "--verify", "-q", what])
        .ok()
        .map(|o| lossy(&o).trim().to_string())
        .filter(|s| !s.is_empty())
}

fn current_branch(cwd: &Path) -> Option<String> {
    GitOutput::read(cwd, &["symbolic-ref", "--short", "-q", "HEAD"])
        .ok()
        .map(|o| lossy(&o).trim().to_string())
        .filter(|s| !s.is_empty())
}

impl Worker {
    pub fn start(journal: Arc<Mutex<Journal>>) -> Worker {
        let (res_tx, res_rx) = channel();
        let (run_tx, run_rx) = channel::<RunRequest>();
        let tx = res_tx.clone();
        thread::spawn(move || {
            for req in run_rx {
                let outcome = Self::execute(&req, &journal);
                if tx.send(JobResult::Ran(Box::new(outcome))).is_err() {
                    break;
                }
            }
        });
        Worker { run_tx, res_tx, res_rx }
    }

    pub fn send(&self, job: Job) {
        if let Job::Run(req) = job {
            let _ = self.run_tx.send(*req);
            return;
        }
        let tx = self.res_tx.clone();
        if let Job::Pipeline { run, steps, root, cancel } = job {
            thread::spawn(move || run_pipeline(run, &steps, &root, &cancel, &tx));
            return;
        }
        thread::spawn(move || {
            let _ = tx.send(Self::read(job));
        });
    }

    pub fn try_recv(&self) -> Option<JobResult> {
        self.res_rx.try_recv().ok()
    }

    fn read(job: Job) -> JobResult {
        match job {
            Job::Refresh { cwd, seq } => {
                let result = Snapshot::load(&cwd).map(Box::new).map_err(|e| e.to_string());
                JobResult::Snapshot { cwd, seq, result }
            }
            Job::Probe { cwd } => JobResult::Probe { bytes: Snapshot::probe(&cwd), cwd },
            Job::Preflight { cwd, target, dirty } => {
                let info = PreflightInfo::load(&cwd, &target, &dirty);
                JobResult::Preflight { cwd, target, info }
            }
            Job::LogPage { cwd, rev_args, skip, generation, remotes } => {
                let mut args: Vec<String> =
                    vec!["log".into(), "--topo-order".into(), "-z".into(), Commit::FORMAT.into(), format!("--skip={skip}"), "-n".into(), "200".into()];
                // the path filter (after `--`) has to stay last
                args.extend(rev_args.iter().cloned());
                let commits = GitOutput::read(&cwd, &args).map(|b| Commit::parse_log(&b, &remotes)).unwrap_or_default();
                let total = (skip == 0).then(|| {
                    let mut count: Vec<String> = vec!["rev-list".into(), "--count".into()];
                    count.extend(rev_args.iter().cloned());
                    GitOutput::read(&cwd, &count).ok().and_then(|o| lossy(&o).trim().parse().ok()).unwrap_or(0)
                });
                JobResult::LogPage { generation, skip, commits, total }
            }
            Job::Detail { cwd, oid, remotes } => {
                let get = |args: &[&str]| GitOutput::read(&cwd, args).unwrap_or_default();
                let header = get(&["show", "-s", CommitDetail::HEADER_FORMAT, &oid]);
                let numstat = get(&["show", "--format=", "-z", "--numstat", "--diff-merges=first-parent", &oid]);
                let names = get(&["show", "--format=", "-z", "--name-status", "--diff-merges=first-parent", &oid]);
                let contains = get(&["branch", "-a", "--contains", &oid, "--format=%(refname:short)"]);
                let mut patch = get(&["show", "--format=", "--patch", "--diff-merges=first-parent", &oid]);
                patch.truncate(512 * 1024);
                JobResult::Detail(Box::new(CommitDetail::parse(&header, &numstat, &names, &contains, &patch, &remotes)))
            }
            Job::DiffFile { cwd, from, to, path } => {
                let result = GitOutput::read(&cwd, &["diff", "--no-color", "--no-ext-diff", &from, &to])
                    .map_err(|e| format!("{e:#}"))
                    .and_then(|bytes| {
                        std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
                        Ok(bytes.iter().filter(|b| **b == b'\n').count())
                    });
                JobResult::DiffFile { path, result }
            }
            Job::Run(_) | Job::Pipeline { .. } => unreachable!("these run on threads of their own"),
        }
    }

    fn execute(req: &RunRequest, journal: &Mutex<Journal>) -> RunOutcome {
        let cwd = req.cwd.as_path();
        let mut outcome = RunOutcome {
            plan: req.plan.clone(),
            cwd: req.cwd.clone(),
            entry_ids: Vec::new(),
            failure: None,
            stopped: None,
            stdout: String::new(),
            warnings: Vec::new(),
        };
        let repo_root = norm_path(&req.snapshot.common_dir);
        for (i, step) in req.plan.steps.iter().enumerate() {
            match step {
                Step::Git(args) => {
                    let sargs = to_string_args(args);
                    let mutating = is_mutating(&sargs);
                    let branch = current_branch(cwd);
                    let head_before = if mutating { rev_parse(cwd, "HEAD") } else { None };
                    let mut note = Vec::new();
                    if sargs.first().is_some_and(|s| s == "branch")
                        && sargs.iter().any(|a| matches!(a.as_str(), "-d" | "-D" | "--delete"))
                    {
                        for name in sargs.iter().skip(1).filter(|a| !a.starts_with('-')) {
                            if let Some(oid) = rev_parse(cwd, &format!("refs/heads/{name}")) {
                                note.push(format!("{}{name} at {oid}", JournalEntry::NOTE_DELETED));
                            }
                        }
                    }
                    let started_at = now_ms();
                    let out = GitOutput::run(args, cwd);
                    let head_after = if mutating { rev_parse(cwd, "HEAD") } else { None };
                    if !out.ok() {
                        // nothing was deleted when git refused
                        note.clear();
                    }
                    let entry = JournalEntry {
                        id: 0,
                        started_at,
                        duration_ms: out.duration_ms,
                        repo_root: repo_root.clone(),
                        worktree: norm_path(cwd),
                        branch,
                        via: req.via.clone(),
                        argv: sargs.clone(),
                        exit_code: out.status,
                        stdout: Some(out.stdout_text()),
                        stderr: Some(out.stderr_text()),
                        reflog_before: head_before.clone(),
                        head_before,
                        head_after,
                        mutating,
                        parent_id: req.parent,
                        note: (!note.is_empty()).then(|| note.join("\n")),
                    };
                    let id = journal.lock().ok().and_then(|j| j.insert(&entry).ok());
                    outcome.entry_ids.extend(id);
                    outcome.stdout.push_str(&out.stdout_text());
                    if !out.ok() {
                        let retry = Plan { steps: req.plan.steps[i..].to_vec(), cwd: Some(req.cwd.clone()), ..req.plan.clone() };
                        outcome.failure = Some(ErrorReport::build(&sargs, &out, id, &req.snapshot, &retry));
                        break;
                    }
                }
                Step::Copy { from, to, files } => {
                    for f in files {
                        let dest = to.join(f);
                        if let Some(dir) = dest.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        if let Err(e) = std::fs::copy(from.join(f), &dest) {
                            outcome.warnings.push(format!("couldn't copy {}: {e}", f.display()));
                        }
                    }
                }
                Step::RemoveDir { path, stop_at } => {
                    if let Err(e) = remove_leftover_dir(path, stop_at) {
                        outcome.warnings.push(format!("couldn't delete {}: {e}", path.display()));
                    }
                }
                Step::RemoveLock(path) => {
                    if let Err(e) = remove_lock_file(path) {
                        outcome.stopped = Some(format!("couldn't delete {}: {e}. The steps after it didn't run.", relative_to(path, cwd)));
                        break;
                    }
                }
            }
        }
        if let (Some(parent), Some(first)) = (req.parent, outcome.entry_ids.first())
            && let Ok(j) = journal.lock()
        {
            let result = if outcome.failure.is_some() || outcome.stopped.is_some() { "It failed too." } else { "It succeeded." };
            let _ = j.append_note(
                parent,
                &format!(
                    "you chose \"{}\" in the error dialog at {} (entry #{first}). {result}",
                    req.label,
                    local_hms(now_ms())
                ),
            );
        }
        outcome
    }
}
