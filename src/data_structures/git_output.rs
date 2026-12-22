use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{Result, bail};

use crate::helpers::{command_line, lossy, to_os_args};

/// Result of one `git` invocation. The runner always passes `-c color.ui=never`, and
/// sets `LC_ALL=C` so stderr phrases stay stable for classification.
#[derive(Clone, Debug, Default)]
pub struct GitOutput {
    /// `None` when git could not be spawned or was killed by a signal.
    pub status: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub duration_ms: i64,
}

impl GitOutput {
    pub fn run(args: &[OsString], cwd: &Path) -> GitOutput {
        Self::finish(Command::new("git"), args, cwd)
    }

    /// Runs `command`, a git command that may already have options, with `args` in `cwd`.
    fn finish(mut command: Command, args: &[OsString], cwd: &Path) -> GitOutput {
        let started = Instant::now();
        // tests build their repositories in the temp folder, which may itself be inside
        // one: keep git from finding that one
        #[cfg(test)]
        command.env("GIT_CEILING_DIRECTORIES", std::env::temp_dir());
        let result = command
            .arg("-c")
            .arg("color.ui=never")
            .args(args)
            .current_dir(cwd)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .env("LANGUAGE", "C")
            .env("GIT_PAGER", "cat")
            // never block on an editor nobody can see; git falls back to its default message
            .env("GIT_EDITOR", "true")
            .env("GIT_SEQUENCE_EDITOR", "true")
            .stdin(Stdio::null())
            .output();
        let duration_ms = started.elapsed().as_millis() as i64;
        match result {
            Ok(out) => GitOutput { status: out.status.code(), stdout: out.stdout, stderr: out.stderr, duration_ms },
            Err(e) => GitOutput {
                status: None,
                stdout: Vec::new(),
                stderr: format!("grove: could not run git: {e}").into_bytes(),
                duration_ms,
            },
        }
    }

    /// Runs a read-only query that has to succeed, returning stdout. It never takes
    /// `index.lock`: grove runs these in the background, where the lock would make a git
    /// command in another terminal fail, or stay behind if git is killed.
    pub fn read<S: AsRef<str>>(cwd: &Path, args: &[S]) -> Result<Vec<u8>> {
        let argv = to_os_args(args);
        let mut command = Command::new("git");
        // `status` would write the refreshed index back
        command.env("GIT_OPTIONAL_LOCKS", "0");
        // `diff` does the same, but ignores GIT_OPTIONAL_LOCKS
        command.args(["-c", "diff.autoRefreshIndex=false"]);
        let out = Self::finish(command, &argv, cwd);
        if !out.ok() {
            bail!("{} failed: {}", command_line(&argv), lossy(&out.stderr).trim());
        }
        Ok(out.stdout)
    }

    pub fn ok(&self) -> bool {
        self.status == Some(0)
    }

    pub fn stdout_text(&self) -> String {
        lossy(&self.stdout)
    }

    pub fn stderr_text(&self) -> String {
        lossy(&self.stderr)
    }
}
