use std::collections::{BTreeMap, HashSet};

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use super::{Action, Ctx, Effect, GitOutput, Modal, TextInput, Verdict};
use crate::helpers::{centered, keep_visible, lossy, pad, pad_left, step, str_width, truncate, wrap_text};

/// One line of the folder being browsed: a subfolder or a tracked file.
struct Entry {
    name: String,
    /// Full path from the worktree root; folders end in `/`.
    path: String,
    dir: bool,
}

/// How much of a folder is checked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    All,
    Some,
    None,
}

/// `U` on the dashboard and Log screen: browse the tracked files of the active worktree
/// from its root and check the ones to untrack (`git rm --cached`; they stay on disk).
pub struct UntrackModal {
    /// Every tracked file, `/`-separated, relative to the worktree root, sorted.
    files: Vec<String>,
    /// Tracked files that match `.gitignore` — what `ctrl-g` checks.
    ignored: Vec<String>,
    marked: HashSet<String>,
    /// The folder being shown: `""` for the root, otherwise `a/b/`.
    dir: String,
    entries: Vec<Entry>,
    /// Indices into `entries` that match the filter, in display order.
    shown: Vec<usize>,
    filter: TextInput,
    matcher: Matcher,
    sel: usize,
    offset: usize,
}

fn split_z(bytes: &[u8]) -> Vec<String> {
    let mut out: Vec<String> = bytes.split(|b| *b == 0).filter(|p| !p.is_empty()).map(lossy).collect();
    out.sort();
    out.dedup();
    out
}

impl UntrackModal {
    pub fn new(files: Vec<String>, ignored: Vec<String>) -> Self {
        let mut m = UntrackModal {
            files,
            ignored,
            marked: HashSet::new(),
            dir: String::new(),
            entries: Vec::new(),
            shown: Vec::new(),
            filter: TextInput::new(""),
            matcher: Matcher::new(Config::DEFAULT.match_paths()),
            sel: 0,
            offset: 0,
        };
        m.go(String::new());
        m
    }

    /// Lists the tracked files of the active worktree and opens the dialog.
    pub fn open(ctx: &Ctx) -> Effect {
        let wd = &ctx.snap.workdir;
        let files = match GitOutput::read(wd, &["ls-files", "-z"]) {
            Ok(b) => split_z(&b),
            Err(e) => return Effect::Message(format!("git ls-files failed: {e}")),
        };
        if files.is_empty() {
            return Effect::Message("nothing is tracked yet".into());
        }
        let ignored = GitOutput::read(wd, &["ls-files", "-z", "-ci", "--exclude-standard"]).map(|b| split_z(&b)).unwrap_or_default();
        Effect::open(Modal::Untrack(UntrackModal::new(files, ignored)))
    }

    /// Shows folder `dir` (`""` or ending in `/`).
    fn go(&mut self, dir: String) {
        let mut dirs: BTreeMap<String, ()> = BTreeMap::new();
        let mut files = Vec::new();
        for f in self.files.iter().filter_map(|f| f.strip_prefix(dir.as_str())) {
            match f.split_once('/') {
                Some((d, _)) => {
                    dirs.insert(d.to_string(), ());
                }
                None => files.push(f.to_string()),
            }
        }
        self.entries = dirs
            .into_keys()
            .map(|d| Entry { path: format!("{dir}{d}/"), name: d, dir: true })
            .chain(files.into_iter().map(|f| Entry { path: format!("{dir}{f}"), name: f, dir: false }))
            .collect();
        self.dir = dir;
        self.filter.set("");
        self.refilter();
    }

    fn up(&mut self) {
        if self.dir.is_empty() {
            return;
        }
        let trimmed = self.dir.trim_end_matches('/');
        let parent = match trimmed.rfind('/') {
            Some(i) => trimmed[..=i].to_string(),
            None => String::new(),
        };
        let came_from = self.dir.clone();
        self.go(parent);
        if let Some(i) = self.shown.iter().position(|&i| self.entries[i].path == came_from) {
            self.sel = i;
        }
    }

    fn refilter(&mut self) {
        let query = self.filter.value.trim().to_string();
        if query.is_empty() {
            self.shown = (0..self.entries.len()).collect();
        } else {
            let pattern = Pattern::parse(&query, CaseMatching::Smart, Normalization::Smart);
            let mut buf = Vec::new();
            let mut scored: Vec<(u32, usize)> = Vec::new();
            for (i, e) in self.entries.iter().enumerate() {
                if let Some(score) = pattern.score(Utf32Str::new(&e.name, &mut buf), &mut self.matcher) {
                    scored.push((score, i));
                }
            }
            scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            self.shown = scored.into_iter().map(|(_, i)| i).collect();
        }
        self.sel = 0;
        self.offset = 0;
    }

    fn selected(&self) -> Option<&Entry> {
        self.shown.get(self.sel).map(|&i| &self.entries[i])
    }

    /// Files an entry stands for: itself, or everything below the folder.
    fn files_of<'a>(&'a self, e: &'a Entry) -> impl Iterator<Item = &'a String> + 'a {
        self.files.iter().filter(move |f| if e.dir { f.starts_with(&e.path) } else { **f == e.path })
    }

    fn mark_of(&self, e: &Entry) -> Mark {
        let (mut all, mut some) = (true, false);
        for f in self.files_of(e) {
            let m = self.marked.contains(f);
            all &= m;
            some |= m;
        }
        match (all, some) {
            (true, true) => Mark::All,
            (_, true) => Mark::Some,
            _ => Mark::None,
        }
    }

    fn toggle(&mut self, idx: usize) {
        let e = &self.entries[idx];
        let check = self.mark_of(e) != Mark::All;
        let files: Vec<String> = self.files_of(e).cloned().collect();
        for f in files {
            if check {
                self.marked.insert(f);
            } else {
                self.marked.remove(&f);
            }
        }
    }

    /// Checks every shown entry, or unchecks them when all are checked already.
    fn toggle_shown(&mut self) {
        let check = self.shown.iter().any(|&i| self.mark_of(&self.entries[i]) != Mark::All);
        for &i in &self.shown {
            let files: Vec<String> = self.files_of(&self.entries[i]).cloned().collect();
            for f in files {
                if check {
                    self.marked.insert(f);
                } else {
                    self.marked.remove(&f);
                }
            }
        }
    }

    /// The checked paths, with folders whose files are all checked collapsed into the
    /// folder itself, so the command line stays short.
    fn paths(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut files: Vec<&String> = self.marked.iter().collect();
        files.sort();
        for f in files {
            if out.iter().any(|o| o.ends_with('/') && f.starts_with(o.as_str())) {
                continue;
            }
            // the topmost folder whose files are all checked, if any
            let mut chosen = f.clone();
            for (i, _) in f.match_indices('/') {
                let prefix = &f[..=i];
                if self.files.iter().filter(|x| x.starts_with(prefix)).all(|x| self.marked.contains(x)) {
                    chosen = prefix.to_string();
                    break;
                }
            }
            out.push(chosen);
        }
        out
    }

    fn action(&self, ctx: &Ctx) -> Action {
        ctx.actions().untrack(&self.paths(), self.marked.len())
    }

    fn submit(&self, ctx: &Ctx) -> Effect {
        let action = self.action(ctx);
        if let Verdict::Blocked { reason, .. } = &action.verdict {
            return Effect::Message(reason.clone());
        }
        let via = action.key.label(&ctx.theme.g);
        Effect::close_then(Effect::run(action, via))
    }

    pub fn preview(&self, ctx: &Ctx) -> Option<Action> {
        Some(self.action(ctx))
    }

    pub fn handle_key(&mut self, key: &KeyEvent, ctx: &Ctx) -> Option<Effect> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let len = self.shown.len();
        match key.code {
            KeyCode::Char('s') if ctrl => return Some(self.submit(ctx)),
            KeyCode::Char('a') if ctrl => self.toggle_shown(),
            KeyCode::Char('g') if ctrl => {
                let ignored = self.ignored.clone();
                self.marked.extend(ignored);
            }
            KeyCode::Esc if !self.filter.value.is_empty() => {
                self.filter.set("");
                self.refilter();
            }
            KeyCode::Esc => return Some(Effect::Close),
            KeyCode::Down => self.sel = step(self.sel, 1, len),
            KeyCode::Up => self.sel = step(self.sel, -1, len),
            KeyCode::PageDown => self.sel = step(self.sel, 10, len),
            KeyCode::PageUp => self.sel = step(self.sel, -10, len),
            KeyCode::Char(' ') => {
                if let Some(&i) = self.shown.get(self.sel) {
                    self.toggle(i);
                    self.sel = step(self.sel, 1, len);
                }
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Tab => match self.selected().map(|e| (e.dir, e.path.clone())) {
                Some((true, path)) => self.go(path),
                Some(_) if key.code == KeyCode::Enter => {
                    let i = self.shown[self.sel];
                    self.toggle(i);
                }
                _ => {}
            },
            KeyCode::Left => self.up(),
            KeyCode::Backspace if self.filter.value.is_empty() => self.up(),
            _ => {
                if self.filter.handle(key) {
                    self.refilter();
                }
            }
        }
        None
    }

    pub fn draw(&mut self, f: &mut Frame, area: Rect, ctx: &Ctx) {
        let t = ctx.theme;
        let g = &t.g;
        let w = area.width.saturating_sub(8).min(100);
        let inner_w = w.saturating_sub(4) as usize;
        let action = self.action(ctx);
        let cmd = if self.marked.is_empty() { String::new() } else { action.plan.display(&ctx.snap.workdir) };
        let cmd_lines = wrap_text(&cmd, inner_w);
        // path, filter, rule, rows, blank, command, explain, blank, keys ×2
        let chrome = 9 + cmd_lines.len().max(1);
        let max_rows = (area.height as usize).saturating_sub(chrome + 2).max(3);
        let list_h = self.shown.len().clamp(1, max_rows);
        keep_visible(&mut self.offset, self.sel, list_h);

        let here = if self.dir.is_empty() { "./".to_string() } else { self.dir.clone() };
        let mut filter_line = self.filter.line(t.text(), true);
        filter_line.spans.insert(0, Span::styled(format!("{} ", g.prompt), t.s(t.accent)));
        let mut lines = vec![
            Line::from(vec![
                Span::styled(truncate(&here, inner_w.saturating_sub(24)), t.bold(t.branch)),
                Span::styled(format!("  {} {} checked", g.sep, self.marked.len()), t.dimmed()),
            ]),
            filter_line,
            Line::from(Span::styled("─".repeat(inner_w), t.s(t.border))),
        ];
        let count_w = 12;
        let name_w = inner_w.saturating_sub(str_width(g.box_on) + 1 + count_w);
        if self.shown.is_empty() {
            lines.push(Line::from(Span::styled("no match", t.dimmed())));
        }
        for (row, &i) in self.shown.iter().enumerate().skip(self.offset).take(list_h) {
            let e = &self.entries[i];
            let mark = match self.mark_of(e) {
                Mark::All => g.box_on,
                Mark::None => g.box_off,
                Mark::Some => if g.ascii { "[~]" } else { "◩" },
            };
            let ignored = !e.dir && self.ignored.binary_search(&e.path).is_ok();
            let (name, color, count) = if e.dir {
                let total = self.files_of(e).count();
                let checked = self.files_of(e).filter(|f| self.marked.contains(*f)).count();
                let count = if checked > 0 { format!("{checked}/{total}") } else { total.to_string() };
                (format!("{}/", e.name), t.branch, count)
            } else {
                (e.name.clone(), if ignored { t.dim } else { t.fg }, if ignored { "ignored".into() } else { String::new() })
            };
            lines.push(t.row(
                vec![
                    Span::styled(format!("{mark} "), t.s(t.accent)),
                    Span::styled(pad(&name, name_w), t.s(color)),
                    Span::styled(pad_left(&count, count_w), t.dimmed()),
                ],
                inner_w,
                row == self.sel,
            ));
        }
        if self.shown.len() > list_h {
            lines.push(Line::from(Span::styled(format!("{} {} more", g.more, self.shown.len() - list_h), t.dimmed())));
        }
        lines.push(Line::raw(""));
        if cmd.is_empty() {
            lines.push(Line::from(Span::styled("nothing checked — space checks a file or folder, type to filter", t.dimmed())));
        } else {
            for l in cmd_lines {
                lines.push(Line::from(Span::styled(l, t.s(t.accent))));
            }
            lines.push(Line::from(Span::styled(truncate(&action.explain, inner_w), t.dimmed())));
        }
        lines.push(Line::raw(""));
        lines.push(Line::from(vec![
            t.key("space"),
            Span::styled(" check  ", t.text()),
            t.key(format!("{}/{}", g.enter, "→")),
            Span::styled(" open  ", t.text()),
            t.key("←"),
            Span::styled(" up  ", t.text()),
            t.key("ctrl-a"),
            Span::styled(" all shown  ", t.text()),
        ]));
        let mut keys = vec![
            t.key("ctrl-s"),
            Span::styled(" untrack  ", t.text()),
            t.key_dim("esc"),
            Span::styled(" close", t.text()),
        ];
        if !self.ignored.is_empty() {
            keys.splice(2..2, [t.key("ctrl-g"), Span::styled(format!(" check {} ignored  ", self.ignored.len()), t.text())]);
        }
        lines.push(Line::from(keys));
        let rect = centered(area, w, lines.len() as u16 + 2);
        f.render_widget(Clear, rect);
        let block = t.modal(Line::from("Untrack files").style(t.s(t.accent)), "", t.accent);
        let inner = block.inner(rect);
        f.render_widget(block, rect);
        f.render_widget(Paragraph::new(lines), inner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modal() -> UntrackModal {
        let files = ["Cargo.toml", "src/main.rs", "src/a/x.rs", "src/a/y.rs", "target/out.bin"];
        UntrackModal::new(files.iter().map(|s| s.to_string()).collect(), vec!["target/out.bin".into()])
    }

    #[test]
    fn lists_folders_first_then_files() {
        let m = modal();
        let names: Vec<&str> = m.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["src", "target", "Cargo.toml"]);
    }

    #[test]
    fn toggling_a_folder_checks_everything_below() {
        let mut m = modal();
        m.go("src/".into());
        let a = m.entries.iter().position(|e| e.name == "a").unwrap();
        m.toggle(a);
        assert_eq!(m.marked.len(), 2);
        assert!(m.mark_of(&Entry { name: "src".into(), path: "src/".into(), dir: true }) == Mark::Some);
        // a fully checked folder collapses into one path
        assert_eq!(m.paths(), ["src/a/"]);
        m.marked.insert("src/main.rs".into());
        assert_eq!(m.paths(), ["src/"]);
    }

    #[test]
    fn up_returns_to_the_parent_and_selects_the_folder() {
        let mut m = modal();
        m.go("src/a/".into());
        m.up();
        assert_eq!(m.dir, "src/");
        assert_eq!(m.selected().unwrap().name, "a");
    }
}
