use std::cell::Cell;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use super::{Action, Ctx, Effect};
use crate::helpers::{centered, str_width, wrap_text};

/// Long-form help: an action's `long_help` with the screen's keymap below it, an error's
/// "why", or just a keymap.
pub struct HelpModal {
    pub title: String,
    pub body: String,
    /// Key list shown below the body, under its own heading.
    keys: Option<String>,
    scroll: usize,
    /// How far `scroll` can go, from the last draw.
    max_scroll: Cell<usize>,
}

impl HelpModal {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        HelpModal { title: title.into(), body: body.into(), keys: None, scroll: 0, max_scroll: Cell::new(0) }
    }

    pub fn for_action(a: &Action) -> Self {
        let body = if a.long_help.is_empty() { a.explain.clone() } else { a.long_help.to_string() };
        HelpModal::new(format!("? {}", a.label), body)
    }

    #[must_use]
    pub fn with_keys(self, keys: String) -> Self {
        HelpModal { keys: Some(keys), ..self }
    }

    pub fn handle_key(&mut self, key: &KeyEvent) -> Option<Effect> {
        let page = 10;
        let scroll = match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('?') | KeyCode::Enter => return Some(Effect::Close),
            KeyCode::Char('j') | KeyCode::Down => self.scroll + 1,
            KeyCode::Char('k') | KeyCode::Up => self.scroll.saturating_sub(1),
            KeyCode::PageDown | KeyCode::Char(' ') => self.scroll + page,
            KeyCode::PageUp => self.scroll.saturating_sub(page),
            _ => return None,
        };
        self.scroll = scroll.min(self.max_scroll.get());
        Some(Effect::Nothing)
    }

    pub fn draw(&self, f: &mut Frame, area: Rect, ctx: &Ctx) {
        let t = ctx.theme;
        let w = area.width.saturating_sub(8).min(96);
        let inner_w = w.saturating_sub(4) as usize;
        let mut lines: Vec<Line> = Vec::new();
        for (i, l) in wrap_columns(&self.body, inner_w).into_iter().enumerate() {
            // first line of an action's help is the command synopsis
            let style = if i == 0 && (l.starts_with("git ") || l.contains("(grove only)")) { t.s(t.accent) } else { t.text() };
            lines.push(Line::from(Span::styled(l, style)));
        }
        if let Some(keys) = &self.keys {
            let heading = format!("{0}{0} Keys ", t.g.dash);
            let rule = t.g.dash.repeat(inner_w.saturating_sub(str_width(&heading)));
            lines.push(Line::raw(""));
            lines.push(Line::from(Span::styled(format!("{heading}{rule}"), t.bold(t.accent))));
            lines.push(Line::raw(""));
            lines.extend(wrap_columns(keys.trim_end(), inner_w).into_iter().map(|l| Line::from(Span::styled(l, t.text()))));
        }
        // keep the key line visible; scroll everything above it
        let room = (area.height as usize).saturating_sub(6).max(1);
        let max = lines.len().saturating_sub(room);
        self.max_scroll.set(max);
        let scroll = self.scroll.min(max);
        let mut lines: Vec<Line> = lines.into_iter().skip(scroll).take(room).collect();
        lines.push(Line::raw(""));
        let mut key_line = vec![t.key_dim("esc"), Span::styled(" close", t.text())];
        if max > 0 {
            key_line.extend([Span::raw("   "), t.key_dim("j/k"), Span::styled(" scroll", t.text())]);
            key_line.push(Span::styled(format!("   {} {scroll}/{max}", t.g.down), t.dimmed()));
        }
        lines.push(Line::from(key_line));
        let rect = centered(area, w, lines.len() as u16 + 2);
        f.render_widget(Clear, rect);
        let block = t.modal(Line::from(self.title.clone()).style(t.s(t.accent)), "", t.accent);
        let inner = block.inner(rect);
        f.render_widget(block, rect);
        f.render_widget(Paragraph::new(lines), inner);
    }
}

/// Like `wrap_text`, but text after an indent or a column gap (two or more spaces) stays in
/// its column, also where it wraps. Without room for the column it wraps as plain text.
fn wrap_columns(text: &str, width: usize) -> Vec<String> {
    text.split('\n')
        .flat_map(|line| {
            let (head, rest) = line.split_at(line.rfind("  ").map_or(0, |gap| gap + 2));
            let column = str_width(head);
            if column == 0 || column > width / 2 {
                return wrap_text(line, width);
            }
            let wrapped = wrap_text(rest, width - column);
            wrapped.into_iter().enumerate().map(|(i, l)| if i == 0 { format!("{head}{l}") } else { format!("{:column$}{l}", "") }).collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping_keeps_the_key_column() {
        let lines = wrap_columns("Global\n  b        quick switch to a branch\n             on Worktrees", 28);
        assert_eq!(lines, ["Global", "  b        quick switch to a", "           branch", "             on Worktrees"]);
    }

    #[test]
    fn plain_text_wraps_at_the_full_width() {
        assert_eq!(wrap_columns("one two three\n\nfour", 9), ["one two", "three", "", "four"]);
    }
}
