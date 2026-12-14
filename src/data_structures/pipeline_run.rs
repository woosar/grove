use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ratatui::style::Style;

use super::{Job, PipelineEvent, StepState, StyledLine};
use crate::helpers::relative_to;

/// Output lines kept for scrolling; a long build drops its oldest lines first.
const MAX_LINES: usize = 20_000;

/// One pipeline run, going on or finished: per-step progress and captured output.
pub struct PipelineRun {
    /// Tells this run's events apart from those of runs going on at the same time.
    pub id: u64,
    pub name: String,
    pub steps: Vec<String>,
    pub states: Vec<StepState>,
    /// The worktree it started in.
    pub root: PathBuf,
    /// `(is a step header, text)`
    pub output: VecDeque<(bool, StyledLine)>,
    /// The unfinished line a step is writing (a progress counter), shown below `output`.
    pub partial: Option<StyledLine>,
    /// Lines received over the whole run, including dropped ones.
    pub total_lines: usize,
    /// `total_lines` when the last step started: where its command line is, or was before
    /// it got dropped.
    step_start: usize,
    pub finished: bool,
    /// The user has seen how it ended; the header stops pointing at it.
    pub seen: bool,
    cancel: Arc<AtomicBool>,
    started: Instant,
    took: Option<Duration>,
}

impl PipelineRun {
    pub fn new(id: u64, name: String, steps: Vec<String>, root: PathBuf) -> Self {
        PipelineRun {
            id,
            name,
            states: vec![StepState::Pending; steps.len()],
            steps,
            root,
            output: VecDeque::new(),
            partial: None,
            total_lines: 0,
            step_start: 0,
            finished: false,
            seen: false,
            cancel: Arc::new(AtomicBool::new(false)),
            started: Instant::now(),
            took: None,
        }
    }

    pub fn job(&self) -> Job {
        Job::Pipeline { run: self.id, steps: self.steps.clone(), root: self.root.clone(), cancel: self.cancel.clone() }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_running(&self) -> bool {
        !self.finished
    }

    pub fn failed(&self) -> bool {
        self.states.iter().any(|s| matches!(s, StepState::Failed(_)))
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn elapsed(&self) -> Duration {
        self.took.unwrap_or_else(|| self.started.elapsed())
    }

    /// Steps finished successfully so far.
    pub fn done_count(&self) -> usize {
        self.states.iter().filter(|s| **s == StepState::Done).count()
    }

    /// The whole log as plain text, as far as it is still held; `None` without any output.
    pub fn log_text(&self) -> Option<String> {
        self.text_from(0)
    }

    /// The part of the log that belongs to the last started step, from its command line to
    /// its `exit N`. Without the command line if that has been dropped.
    pub fn last_step_text(&self) -> Option<String> {
        let dropped = self.total_lines - self.output.len();
        self.text_from(self.step_start.saturating_sub(dropped))
    }

    /// The lines of `output` from index `start` on, and the one still being written.
    fn text_from(&self, start: usize) -> Option<String> {
        let lines: Vec<String> = self.output.iter().skip(start).map(|(_, line)| line).chain(&self.partial).map(StyledLine::text).collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    fn push(&mut self, header: bool, line: StyledLine) {
        self.partial = None;
        if self.output.len() == MAX_LINES {
            self.output.pop_front();
        }
        self.output.push_back((header, line));
        self.total_lines += 1;
    }

    pub fn on_event(&mut self, event: PipelineEvent) {
        match event {
            PipelineEvent::StepStarted { step, dir } => {
                self.states[step] = StepState::Running;
                self.step_start = self.total_lines;
                let at = relative_to(&dir, &self.root);
                let at = if at == "." { String::new() } else { format!("{at} ") };
                self.push(true, StyledLine::plain(format!("{at}$ {}", self.steps[step]), Style::default()));
            }
            PipelineEvent::Output(line) => self.push(false, line),
            PipelineEvent::Partial(line) => self.partial = Some(line),
            PipelineEvent::StepFinished { step, state } => {
                self.states[step] = state;
                if let Some(line) = self.partial.take() {
                    self.push(false, line);
                }
                match state {
                    StepState::Failed(Some(code)) => self.push(true, StyledLine::plain(format!("exit {code}"), Style::default())),
                    StepState::Cancelled => self.push(true, StyledLine::plain("cancelled", Style::default())),
                    _ => {}
                }
            }
            PipelineEvent::Finished => {
                self.finished = true;
                self.took = Some(self.started.elapsed());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(steps: &[&str]) -> PipelineRun {
        PipelineRun::new(1, "build".into(), steps.iter().map(|s| s.to_string()).collect(), PathBuf::from("/repo"))
    }

    fn start(run: &mut PipelineRun, step: usize, dir: &str) {
        run.on_event(PipelineEvent::StepStarted { step, dir: PathBuf::from(dir) });
    }

    fn print(run: &mut PipelineRun, line: &str) {
        run.on_event(PipelineEvent::Output(StyledLine::parse(line.as_bytes(), &mut Style::default())));
    }

    fn finish(run: &mut PipelineRun, step: usize, state: StepState) {
        run.on_event(PipelineEvent::StepFinished { step, state });
    }

    #[test]
    fn the_log_is_plain_unwrapped_text_with_step_headers() {
        let mut run = run(&["cargo build", "pnpm test"]);
        assert_eq!(run.log_text(), None);
        assert_eq!(run.last_step_text(), None);
        let long = "word ".repeat(100);
        start(&mut run, 0, "/repo");
        print(&mut run, &format!("\x1b[31m{long}\x1b[0mend"));
        print(&mut run, "");
        finish(&mut run, 0, StepState::Done);
        start(&mut run, 1, "/repo/web");
        print(&mut run, "ok");
        finish(&mut run, 1, StepState::Done);
        run.on_event(PipelineEvent::Finished);
        assert_eq!(run.log_text().unwrap(), format!("$ cargo build\n{long}end\n\nweb $ pnpm test\nok"));
        assert_eq!(run.last_step_text().unwrap(), "web $ pnpm test\nok");
    }

    #[test]
    fn the_last_step_after_a_failure_is_the_failed_one() {
        let mut run = run(&["one", "two", "three"]);
        start(&mut run, 0, "/repo");
        print(&mut run, "fine");
        finish(&mut run, 0, StepState::Done);
        start(&mut run, 1, "/repo");
        // output that looks like a header or an ending doesn't cut the step short
        print(&mut run, "$ two");
        print(&mut run, "exit 1");
        print(&mut run, "broken");
        finish(&mut run, 1, StepState::Failed(Some(3)));
        run.on_event(PipelineEvent::Finished);
        assert_eq!(run.last_step_text().unwrap(), "$ two\n$ two\nexit 1\nbroken\nexit 3");
        assert_eq!(run.log_text().unwrap(), "$ one\nfine\n$ two\n$ two\nexit 1\nbroken\nexit 3");
    }

    #[test]
    fn a_running_step_includes_its_unfinished_line() {
        let mut run = run(&["one", "two"]);
        start(&mut run, 0, "/repo");
        finish(&mut run, 0, StepState::Done);
        start(&mut run, 1, "/repo");
        print(&mut run, "compiling");
        run.on_event(PipelineEvent::Partial(StyledLine::plain("50%", Style::default())));
        assert_eq!(run.last_step_text().unwrap(), "$ two\ncompiling\n50%");
        assert_eq!(run.log_text().unwrap(), "$ one\n$ two\ncompiling\n50%");
        // cancelling turns it into a finished line
        finish(&mut run, 1, StepState::Cancelled);
        assert_eq!(run.last_step_text().unwrap(), "$ two\ncompiling\n50%\ncancelled");
    }

    #[test]
    fn dropped_lines_do_not_shift_the_last_step() {
        let mut run = run(&["one", "two"]);
        start(&mut run, 0, "/repo");
        (0..10).for_each(|i| print(&mut run, &format!("old {i}")));
        finish(&mut run, 0, StepState::Done);
        start(&mut run, 1, "/repo");
        // the first step's 11 lines are dropped; the second one's command line is the oldest left
        (1..MAX_LINES).for_each(|i| print(&mut run, &format!("new {i}")));
        let text = run.last_step_text().unwrap();
        assert!(text.starts_with("$ two\nnew 1\n"), "{}", &text[..40]);
        // now the command line and the first line of output go too
        print(&mut run, "last");
        finish(&mut run, 1, StepState::Failed(Some(1)));
        let text = run.last_step_text().unwrap();
        assert!(text.starts_with("new 2\n"), "{}", &text[..40]);
        assert!(text.ends_with("\nlast\nexit 1"));
        assert_eq!(text.lines().count(), MAX_LINES);
        assert_eq!(run.log_text().unwrap(), text);
    }
}
