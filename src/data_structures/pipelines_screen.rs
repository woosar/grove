use std::path::Path;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::{Action, Ctx, Effect, InternalOp, Pipeline, PipelineRun, PromptKind, StepState};
use crate::helpers::{cd_target, home_tilde, keep_visible, nav, next_dir, pad, relative_to, same_path, step, str_width, truncate, wrap_text};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Focus {
    #[default]
    List,
    Steps,
    Output,
}

/// Screen 6: saved command pipelines of this repository, and the output of the last run.
#[derive(Default)]
pub struct PipelinesScreen {
    focus: Focus,
    sel: usize,
    offset: usize,
    step_sel: usize,
    step_offset: usize,
    /// Rows scrolled up from the end of the output; 0 follows new output.
    scroll_back: usize,
    /// `total_lines` at the last draw, to hold the view still while scrolled up.
    drawn_lines: usize,
    /// Id of the run shown in Output; the newest run when unset or gone.
    view: Option<u64>,
}

impl PipelinesScreen {
    pub fn select(&mut self, index: usize) {
        self.sel = index;
        self.step_sel = 0;
    }

    pub fn select_step(&mut self, index: usize) {
        self.step_sel = index;
    }

    pub fn on_run_started(&mut self, id: u64) {
        self.set_view(Some(id));
    }

    fn set_view(&mut self, id: Option<u64>) {
        if id != self.view {
            self.view = id;
            self.scroll_back = 0;
            self.drawn_lines = 0;
        }
    }

    /// The run shown in the Output pane.
    pub fn viewed<'a>(&self, ctx: &Ctx<'a>) -> Option<&'a PipelineRun> {
        let runs = ctx.pipeline_runs;
        self.view.and_then(|id| runs.iter().find(|r| r.id == id)).or(runs.last())
    }

    fn selected<'a>(&self, ctx: &Ctx<'a>) -> Option<&'a Pipeline> {
        ctx.pipelines.get(self.sel.min(ctx.pipelines.len().saturating_sub(1)))
    }

    /// The newest run of `p` in the active worktree.
    fn latest_here<'a>(p: &Pipeline, ctx: &Ctx<'a>) -> Option<&'a PipelineRun> {
        ctx.pipeline_runs.iter().rev().find(|r| r.name == p.name && same_path(&r.root, &ctx.snap.workdir))
    }

    pub fn preview(&self, ctx: &Ctx) -> Option<Action> {
        let p = self.selected(ctx)?;
        Some(ctx.actions().run_pipeline(p, Self::latest_here(p, ctx).is_some_and(PipelineRun::is_running)))
    }

    /// Shows the run `delta` places further along the list of runs.
    fn cycle_view(&mut self, ctx: &Ctx, delta: isize) {
        let runs = ctx.pipeline_runs;
        let Some(current) = self.viewed(ctx) else { return };
        let at = runs.iter().position(|r| r.id == current.id).unwrap_or(0) as isize;
        let next = (at + delta).rem_euclid(runs.len() as isize) as usize;
        self.set_view(Some(runs[next].id));
    }

    /// The footer drops hints from the end when they don't fit, so the copy keys come after
    /// the ones that run things and switch panes.
    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        match self.focus {
            Focus::List => vec![
                ("n", "new"),
                ("⏎", "run"),
                ("a", "add steps"),
                ("x", "cancel run"),
                ("R", "rename"),
                ("d", "delete"),
                ("!", "one-off command"),
                ("tab", "pane"),
                ("?", "help/keys"),
                ("y/Y", "copy log/step"),
            ],
            Focus::Steps => vec![
                ("a", "add"),
                ("⏎", "edit"),
                ("d", "remove"),
                ("J/K", "reorder"),
                ("r", "run"),
                ("x", "cancel run"),
                ("tab", "pane"),
                ("y/Y", "copy log/step"),
                ("esc", "back"),
            ],
            Focus::Output => vec![
                ("j/k", "scroll"),
                ("g/G", "top / follow"),
                (", / .", "other runs"),
                ("r", "run"),
                ("x", "cancel run"),
                ("tab", "pane"),
                ("y/Y", "copy log/step"),
                ("esc", "back"),
            ],
        }
    }

    fn step_prompt(pipeline: &Pipeline, at: usize, replace: bool) -> Effect {
        Effect::Internal(InternalOp::Prompt(PromptKind::PipelineStep { pipeline: pipeline.clone(), at, replace }))
    }

    fn save(pipeline: Pipeline) -> Effect {
        Effect::Internal(InternalOp::SavePipeline { pipeline, next: None })
    }

    fn copy(text: Option<String>) -> Effect {
        match text {
            Some(text) => Effect::Internal(InternalOp::Copy(text)),
            None => Effect::Message("there is no output to copy".into()),
        }
    }

    pub fn handle_key(&mut self, key: &KeyEvent, ctx: &Ctx) -> Option<Effect> {
        match key.code {
            KeyCode::Tab => {
                self.focus = match self.focus {
                    Focus::List => Focus::Steps,
                    Focus::Steps => Focus::Output,
                    Focus::Output => Focus::List,
                };
                return Some(Effect::Nothing);
            }
            KeyCode::BackTab => {
                self.focus = match self.focus {
                    Focus::List => Focus::Output,
                    Focus::Steps => Focus::List,
                    Focus::Output => Focus::Steps,
                };
                return Some(Effect::Nothing);
            }
            KeyCode::Esc if self.focus != Focus::List => {
                self.focus = Focus::List;
                return Some(Effect::Nothing);
            }
            KeyCode::Char('n') => return Some(Effect::Internal(InternalOp::Prompt(PromptKind::NewPipeline))),
            KeyCode::Char('x') => {
                return Some(match self.viewed(ctx).filter(|r| r.is_running()) {
                    Some(run) => Effect::Internal(InternalOp::CancelPipeline(run.id)),
                    None => Effect::Message("nothing is running".into()),
                });
            }
            KeyCode::Char('y') => return Some(Self::copy(self.viewed(ctx).and_then(PipelineRun::log_text))),
            KeyCode::Char('Y') => return Some(Self::copy(self.viewed(ctx).and_then(PipelineRun::last_step_text))),
            KeyCode::Char('r') => return self.preview(ctx).map(|a| Effect::run(a, "r")),
            _ => {}
        }
        match self.focus {
            Focus::List => self.list_key(key, ctx),
            Focus::Steps => self.steps_key(key, ctx),
            Focus::Output => self.output_key(key, ctx),
        }
    }

    fn list_key(&mut self, key: &KeyEvent, ctx: &Ctx) -> Option<Effect> {
        if let Some(s) = nav(key, self.sel, ctx.pipelines.len()) {
            if s != self.sel {
                self.step_sel = 0;
                // follow the selection to its run, if it has one here
                if let Some(run) = ctx.pipelines.get(s).and_then(|p| Self::latest_here(p, ctx)) {
                    self.set_view(Some(run.id));
                }
            }
            self.sel = s;
            return Some(Effect::Nothing);
        }
        let p = self.selected(ctx)?;
        match key.code {
            KeyCode::Enter => self.preview(ctx).map(|a| Effect::run(a, "⏎")),
            KeyCode::Char('a') => Some(Self::step_prompt(p, p.steps.len(), false)),
            KeyCode::Char('e') => {
                self.focus = Focus::Steps;
                Some(Effect::Nothing)
            }
            KeyCode::Char('R') => Some(Effect::Internal(InternalOp::Prompt(PromptKind::RenamePipeline(p.clone())))),
            KeyCode::Char('d') => Some(Effect::run(ctx.actions().delete_pipeline(p), "d")),
            _ => None,
        }
    }

    fn steps_key(&mut self, key: &KeyEvent, ctx: &Ctx) -> Option<Effect> {
        let p = self.selected(ctx)?;
        let len = p.steps.len();
        if let Some(s) = nav(key, self.step_sel, len) {
            self.step_sel = s;
            return Some(Effect::Nothing);
        }
        let sel = self.step_sel.min(len.saturating_sub(1));
        match key.code {
            KeyCode::Char('a') => Some(Self::step_prompt(p, if len == 0 { 0 } else { sel + 1 }, false)),
            KeyCode::Enter | KeyCode::Char('e') if len > 0 => Some(Self::step_prompt(p, sel, true)),
            KeyCode::Char('d') if len > 0 => {
                let mut changed = p.clone();
                changed.steps.remove(sel);
                self.step_sel = sel.min(len.saturating_sub(2));
                Some(Self::save(changed))
            }
            KeyCode::Char(c @ ('J' | 'K')) if len > 1 => {
                let to = step(sel, if c == 'J' { 1 } else { -1 }, len);
                let mut changed = p.clone();
                changed.steps.swap(sel, to);
                self.step_sel = to;
                Some(Self::save(changed))
            }
            _ => None,
        }
    }

    fn output_key(&mut self, key: &KeyEvent, ctx: &Ctx) -> Option<Effect> {
        if let KeyCode::Char(c @ (',' | '.')) = key.code {
            self.cycle_view(ctx, if c == '.' { 1 } else { -1 });
            return Some(Effect::Nothing);
        }
        self.scroll_back = match key.code {
            KeyCode::Char('k') | KeyCode::Up => self.scroll_back + 1,
            KeyCode::Char('j') | KeyCode::Down => self.scroll_back.saturating_sub(1),
            KeyCode::PageUp | KeyCode::Char(' ') => self.scroll_back + 20,
            KeyCode::PageDown => self.scroll_back.saturating_sub(20),
            // clamped to the first row when drawn
            KeyCode::Char('g') | KeyCode::Home => usize::MAX / 2,
            KeyCode::Char('G') | KeyCode::End => 0,
            _ => return None,
        };
        Some(Effect::Nothing)
    }

    pub fn draw(&mut self, f: &mut Frame, area: Rect, ctx: &Ctx) {
        if area.width >= 100 {
            let [left, right] = Layout::horizontal([Constraint::Percentage(38), Constraint::Min(0)]).spacing(1).areas(area);
            let list_h = (ctx.pipelines.len() as u16 + 2).clamp(5, left.height / 2);
            let [list, steps] = Layout::vertical([Constraint::Length(list_h), Constraint::Min(0)]).areas(left);
            self.draw_list(f, list, ctx);
            self.draw_steps(f, steps, ctx);
            self.draw_output(f, right, ctx);
        } else {
            let [list, steps, output] =
                Layout::vertical([Constraint::Percentage(25), Constraint::Percentage(30), Constraint::Min(0)]).areas(area);
            self.draw_list(f, list, ctx);
            self.draw_steps(f, steps, ctx);
            self.draw_output(f, output, ctx);
        }
    }

    fn draw_list(&mut self, f: &mut Frame, area: Rect, ctx: &Ctx) {
        let t = ctx.theme;
        let g = &t.g;
        let focused = self.focus == Focus::List;
        let block = t.pane(format!("Pipelines {} {}", g.sep, ctx.pipelines.len()), "this repo", focused);
        let inner = block.inner(area);
        f.render_widget(block, area);
        let w = inner.width as usize;
        self.sel = self.sel.min(ctx.pipelines.len().saturating_sub(1));
        if ctx.pipelines.is_empty() {
            let mut lines = vec![Line::from(vec![t.key("n"), Span::styled(" record a pipeline", t.text())])];
            lines.push(Line::from(vec![t.key_dim("!"), Span::styled(" run one command", t.text())]));
            f.render_widget(Paragraph::new(lines), inner);
            return;
        }
        let h = inner.height as usize;
        keep_visible(&mut self.offset, self.sel, h);
        let mut lines = Vec::new();
        for (i, p) in ctx.pipelines.iter().enumerate().skip(self.offset).take(h) {
            let selected = i == self.sel;
            let count = format!("{} step{}", p.steps.len(), if p.steps.len() == 1 { "" } else { "s" });
            let name_w = w.saturating_sub(count.len() + 5);
            let (state, color) = match Self::latest_here(p, ctx) {
                Some(r) if r.is_running() => (g.spinner[0], t.accent),
                Some(r) if r.failed() || r.cancelled() => (g.cross, t.err),
                Some(_) => (g.check, t.ok),
                None => (" ", t.dim),
            };
            lines.push(t.row(
                vec![
                    Span::styled(format!("{} ", if selected { g.pointer } else { " " }), t.s(t.accent)),
                    Span::styled(format!("{state} "), t.s(color)),
                    Span::styled(pad(&p.name, name_w), t.text()),
                    Span::styled(format!(" {count}"), t.dimmed()),
                ],
                w,
                selected && focused,
            ));
        }
        f.render_widget(Paragraph::new(lines), inner);
    }

    /// The states to show next to `p`'s steps: its newest run here, while the steps match.
    fn run_states<'a>(p: &Pipeline, ctx: &Ctx<'a>) -> Option<&'a [StepState]> {
        Self::latest_here(p, ctx).filter(|r| r.steps == p.steps).map(|r| r.states.as_slice())
    }

    fn draw_steps(&mut self, f: &mut Frame, area: Rect, ctx: &Ctx) {
        let t = ctx.theme;
        let g = &t.g;
        let focused = self.focus == Focus::Steps;
        let Some(p) = self.selected(ctx) else {
            f.render_widget(t.pane("Steps", "", focused), area);
            return;
        };
        let block = t.pane(format!("Steps {} {}", g.sep, p.name), "start at the worktree root", focused);
        let inner = block.inner(area);
        f.render_widget(block, area);
        let w = inner.width as usize;
        if p.steps.is_empty() {
            let line = Line::from(vec![t.key("a"), Span::styled(" add the first step", t.text())]);
            f.render_widget(Paragraph::new(line), inner);
            return;
        }
        self.step_sel = self.step_sel.min(p.steps.len() - 1);
        let h = inner.height as usize;
        keep_visible(&mut self.step_offset, self.step_sel, h);
        let states = Self::run_states(p, ctx);
        let root = crate::helpers::lexical_join(&ctx.snap.workdir, Path::new(""));
        let mut dir = root.clone();
        let mut lines = Vec::new();
        for (i, line) in p.steps.iter().enumerate() {
            let note = cd_target(line).and_then(|target| {
                dir = next_dir(&root, &dir, target);
                if !dir.is_dir() {
                    Some((format!("{} not in this worktree", g.warn), t.err))
                } else if Path::new(target).is_absolute() {
                    Some((format!("{} absolute: won't follow worktrees", g.warn), t.accent))
                } else {
                    None
                }
            });
            if i < self.step_offset || i >= self.step_offset + h {
                continue;
            }
            let (mark, color) = match states.and_then(|s| s.get(i)) {
                Some(StepState::Running) => (g.pointer, t.accent),
                Some(StepState::Done) => (g.check, t.ok),
                Some(StepState::Failed(_) | StepState::Cancelled) => (g.cross, t.err),
                _ => (" ", t.dim),
            };
            let number = format!("{:>2} ", i + 1);
            let room = w.saturating_sub(number.len() + 2);
            let note_w = note.as_ref().map_or(0, |(n, _)| str_width(n) + 2);
            let mut spans = vec![
                Span::styled(format!("{mark} "), t.s(color)),
                Span::styled(number, t.dimmed()),
                Span::styled(truncate(line, room.saturating_sub(note_w).max(room / 2)), if cd_target(line).is_some() { t.s(t.branch) } else { t.text() }),
            ];
            if let Some((text, color)) = note {
                spans.push(Span::styled(format!("  {text}"), t.s(color)));
            }
            lines.push(t.row(spans, w, focused && i == self.step_sel));
        }
        f.render_widget(Paragraph::new(lines), inner);
    }

    fn draw_output(&mut self, f: &mut Frame, area: Rect, ctx: &Ctx) {
        let t = ctx.theme;
        let g = &t.g;
        let focused = self.focus == Focus::Output;
        let Some(run) = self.viewed(ctx) else {
            let block = t.pane("Output", "", focused);
            let inner = block.inner(area);
            f.render_widget(block, area);
            let help = format!(
                "Commands run in a shell, starting at the root of the active worktree ({}). A step that is just `cd <dir>` carries over to the next steps; a bare `cd` goes back to the root. The run stops at the first step that fails.",
                home_tilde(&ctx.snap.workdir),
            );
            let lines: Vec<Line> = wrap_text(&help, inner.width as usize).into_iter().map(|l| Line::from(Span::styled(l, t.dimmed()))).collect();
            f.render_widget(Paragraph::new(lines), inner);
            return;
        };
        let (status, color) = if run.is_running() {
            (format!("{}/{}", run.done_count() + 1, run.steps.len()), t.accent)
        } else if run.failed() {
            (format!("{} failed", g.cross), t.err)
        } else if run.cancelled() {
            (format!("{} cancelled", g.cross), t.err)
        } else {
            (format!("{} done", g.check), t.ok)
        };
        let mut title = vec![
            Span::styled(format!("Output {} {} {} ", g.sep, run.name, g.sep), t.text()),
            Span::styled(status, t.s(color)),
            Span::styled(format!(" {} {}s", g.sep, run.elapsed().as_secs()), t.dimmed()),
        ];
        let runs = ctx.pipeline_runs;
        if runs.len() > 1 {
            let at = runs.iter().position(|r| r.id == run.id).unwrap_or(0) + 1;
            let running = runs.iter().filter(|r| r.is_running()).count();
            title.push(Span::styled(format!(" {} run {at}/{} ({running} running)", g.sep, runs.len()), t.dimmed()));
        }
        let title = Line::from(title);
        let hint = if same_path(&run.root, &ctx.snap.workdir) {
            "y copy".to_string()
        } else {
            format!("in {} {} y copy", relative_to(&run.root, &ctx.snap.workdir), g.sep)
        };
        let block = t.pane(title, &hint, focused);
        let inner = block.inner(area);
        f.render_widget(block, area);
        let (w, h) = (inner.width as usize, inner.height as usize);

        // hold the view still while scrolled up and new lines arrive
        let fresh = run.total_lines.saturating_sub(self.drawn_lines);
        if self.scroll_back > 0 {
            let added: usize = run.output.iter().rev().take(fresh).map(|(_, line)| line.wrap(w, Style::default()).len()).sum();
            self.scroll_back = self.scroll_back.saturating_add(added);
        }
        self.drawn_lines = run.total_lines;

        // only wrap what can be seen: walk backwards until the view is covered
        let wanted = h.saturating_add(self.scroll_back);
        let mut rows: Vec<Line> = Vec::new();
        // the line being written shows only while following, so it can't shift a scrolled view
        if self.scroll_back == 0
            && let Some(partial) = &run.partial
        {
            rows.extend(partial.wrap(w, t.text()).into_iter().rev());
        }
        for (header, line) in run.output.iter().rev() {
            let base = if *header { t.s(t.accent) } else { t.text() };
            rows.extend(line.wrap(w, base).into_iter().rev());
            if rows.len() >= wanted {
                break;
            }
        }
        self.scroll_back = self.scroll_back.min(rows.len().saturating_sub(h));
        let visible: Vec<Line> = rows.into_iter().skip(self.scroll_back).take(h).rev().collect();
        f.render_widget(Paragraph::new(visible), inner);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use super::super::{PipelineEvent, Snapshot, Theme};
    use super::*;

    fn press(screen: &mut PipelinesScreen, runs: &[PipelineRun], code: KeyCode) -> Option<Effect> {
        let ctx = Ctx {
            snap: &Snapshot::default(),
            theme: &Theme::new(true, false),
            preflight: &HashMap::new(),
            tail: &[],
            last_used: &HashMap::new(),
            copy_files: &[],
            pipelines: &[],
            pipeline_runs: runs,
        };
        screen.handle_key(&KeyEvent::from(code), &ctx)
    }

    fn copied(effect: Option<Effect>) -> String {
        match effect {
            Some(Effect::Internal(InternalOp::Copy(text))) => text,
            Some(Effect::Message(m)) => panic!("message instead of a copy: {m}"),
            _ => panic!("nothing was copied"),
        }
    }

    /// A run whose second step is going on.
    fn two_step_run(id: u64, name: &str) -> PipelineRun {
        let root = PathBuf::from("/repo");
        let mut run = PipelineRun::new(id, name.into(), vec![format!("{name} one"), format!("{name} two")], root.clone());
        run.on_event(PipelineEvent::StepStarted { step: 0, dir: root.clone() });
        run.on_event(PipelineEvent::StepFinished { step: 0, state: StepState::Done });
        run.on_event(PipelineEvent::StepStarted { step: 1, dir: root });
        run
    }

    #[test]
    fn y_copies_the_log_and_shift_y_the_last_step_from_every_pane() {
        let runs = [two_step_run(1, "build")];
        let mut screen = PipelinesScreen::default();
        for focus in [Focus::List, Focus::Steps, Focus::Output] {
            assert_eq!(screen.focus, focus);
            assert_eq!(copied(press(&mut screen, &runs, KeyCode::Char('y'))), "$ build one\n$ build two");
            assert_eq!(copied(press(&mut screen, &runs, KeyCode::Char('Y'))), "$ build two");
            press(&mut screen, &runs, KeyCode::Tab);
        }
    }

    #[test]
    fn the_run_on_screen_is_copied_not_the_newest() {
        let runs = [two_step_run(1, "build"), two_step_run(2, "test")];
        let mut screen = PipelinesScreen { focus: Focus::Output, ..Default::default() };
        assert_eq!(copied(press(&mut screen, &runs, KeyCode::Char('Y'))), "$ test two");
        press(&mut screen, &runs, KeyCode::Char(','));
        assert_eq!(copied(press(&mut screen, &runs, KeyCode::Char('Y'))), "$ build two");
    }

    #[test]
    fn copying_without_output_only_shows_a_message() {
        let silent = [PipelineRun::new(1, "build".into(), vec!["one".into()], PathBuf::from("/repo"))];
        let runs: [&[PipelineRun]; 2] = [&[], &silent];
        for runs in runs {
            for key in ['y', 'Y'] {
                let effect = press(&mut PipelinesScreen::default(), runs, KeyCode::Char(key));
                assert!(matches!(effect, Some(Effect::Message(m)) if m.contains("no output to copy")));
            }
        }
    }
}
