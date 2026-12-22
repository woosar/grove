use std::path::{Path, PathBuf};

use super::{Pipeline, PromptKind, ScreenId};
use crate::helpers::{diff_file_name, relative_to, short_oid as short};

/// Something grove does itself, without running git.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InternalOp {
    /// Make a worktree the active context, opening a tab for it if needed.
    OpenWorktree(PathBuf),
    GoTo(ScreenId),
    /// Ask for a commit message; optionally switch branches afterwards.
    CommitDialog { then_switch: Option<String> },
    Copy(String),
    Prompt(PromptKind),
    /// Open the new-worktree form, prefilled with a branch.
    NewWorktreeForm(Option<String>),
    /// The soft / mixed / keep / hard submenu for resetting to a commit.
    ResetMenu(String),
    /// Open the `:` prompt prefilled with a command line (without `git `).
    EditRaw(String),
    RunPipeline(Pipeline),
    /// One command from the `!` prompt, run like a one-step pipeline.
    RunShell(String),
    /// Cancel the run with this id.
    CancelPipeline(u64),
    /// Create an empty pipeline and start recording its steps.
    CreatePipeline(String),
    /// Store changed steps or a new name; `next` keeps recording at that step index.
    SavePipeline { pipeline: Pipeline, next: Option<usize> },
    DeletePipeline(Pipeline),
    /// Write `git diff from to` to a file in the worktree root.
    WriteDiff { from: String, to: String },
    /// Switch to the color scheme with this id and remember it.
    SetTheme(String),
}

impl InternalOp {
    /// Whether it opens a part of grove that works on the active worktree, so that it
    /// can't help with a problem in another one.
    pub fn is_about_active_worktree(&self) -> bool {
        match self {
            InternalOp::GoTo(_)
            | InternalOp::CommitDialog { .. }
            | InternalOp::ResetMenu(_)
            | InternalOp::EditRaw(_)
            | InternalOp::RunPipeline(_)
            | InternalOp::RunShell(_)
            | InternalOp::WriteDiff { .. } => true,
            InternalOp::OpenWorktree(_)
            | InternalOp::Copy(_)
            | InternalOp::Prompt(_)
            | InternalOp::NewWorktreeForm(_)
            | InternalOp::CancelPipeline(_)
            | InternalOp::CreatePipeline(_)
            | InternalOp::SavePipeline { .. }
            | InternalOp::DeletePipeline(_)
            | InternalOp::SetTheme(_) => false,
        }
    }

    /// Paths are shown relative to `cwd`, like the git commands next to them.
    pub fn describe(&self, cwd: &Path) -> String {
        match self {
            InternalOp::OpenWorktree(p) => format!("open worktree {}", relative_to(p, cwd)),
            InternalOp::GoTo(s) => format!("go to {}", s.title()),
            InternalOp::CommitDialog { then_switch: Some(b) } => format!("open the commit dialog, then switch to {b}"),
            InternalOp::CommitDialog { then_switch: None } => "open the commit dialog".to_string(),
            InternalOp::Copy(_) => "copy to clipboard".to_string(),
            InternalOp::Prompt(kind) => format!("ask for {}", kind.title().to_lowercase()),
            InternalOp::NewWorktreeForm(_) => "open the new-worktree form".to_string(),
            InternalOp::ResetMenu(oid) => format!("choose how to reset to {}", &oid[..oid.len().min(7)]),
            InternalOp::EditRaw(cmd) => format!("open the : prompt with `git {cmd}`"),
            InternalOp::RunPipeline(p) => format!("run pipeline {}", p.name),
            InternalOp::RunShell(line) => format!("run `{line}`"),
            InternalOp::CancelPipeline(_) => "cancel the pipeline run".to_string(),
            InternalOp::CreatePipeline(name) => format!("create pipeline {name}"),
            InternalOp::SavePipeline { pipeline, .. } => format!("save pipeline {}", pipeline.name),
            InternalOp::DeletePipeline(p) => format!("delete pipeline {}", p.name),
            InternalOp::WriteDiff { from, to } => format!("write git diff {} {} to {}", short(from), short(to), diff_file_name(from, to)),
            InternalOp::SetTheme(id) => format!("use the {id} theme"),
        }
    }
}
