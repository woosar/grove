use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use std::cell::Cell;

use super::{Action, Ctx, Effect};
use crate::helpers::{centered, wrap_text};

/// "Are you sure?" for actions that ask first. Destructive ones are red and need
/// an uppercase `Y`. A question taller than the screen scrolls with j/k.
pub struct ConfirmModal {
    pub action: Action,
    pub via: String,
    pub parent: Option<i64>,
    scroll: usize,
    /// How far `scroll` can go, from the last draw.
    max_scroll: Cell<usize>,
}

impl ConfirmModal {
    pub fn new(action: Action, via: String, parent: Option<i64>) -> Self {
        ConfirmModal { action, via, parent, scroll: 0, max_scroll: Cell::new(0) }
    }

    pub fn handle_key(&mut self, key: &KeyEvent) -> Option<Effect> {
        let max = self.max_scroll.get();
        let page = 10;
        let scroll = match key.code {
            KeyCode::Down | KeyCode::Char('j') => Some(self.scroll + 1),
            KeyCode::Up | KeyCode::Char('k') => Some(self.scroll.saturating_sub(1)),
            KeyCode::PageDown => Some(self.scroll + page),
            KeyCode::PageUp => Some(self.scroll.saturating_sub(page)),
            _ => None,
        };
        if let Some(s) = scroll {
            self.scroll = s.min(max);
            return Some(Effect::Nothing);
        }
        let confirmed = match key.code {
            KeyCode::Char('Y') => true,
            KeyCode::Char('y') | KeyCode::Enter => !self.action.destructive,
            KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('q') => return Some(Effect::Close),
            _ => false,
        };
        confirmed.then(|| {
            Effect::close_then(Effect::RunConfirmed { action: self.action.clone(), via: self.via.clone(), parent: self.parent })
        })
    }

    pub fn draw(&self, f: &mut Frame, area: Rect, ctx: &Ctx) {
        let t = ctx.theme;
        let red = self.action.destructive;
        let edge = if red { t.err } else { t.accent };
        let w = area.width.saturating_sub(8).min(90);
        let inner_w = w.saturating_sub(4) as usize;
        let question = self.action.confirm.clone().unwrap_or_else(|| format!("Run {}?", self.action.label));
        let mut lines: Vec<Line> = Vec::new();
        for para in question.split('\n') {
            // indented lines below the question list what's affected; keep their indent
            let body = para.trim_start();
            let indent = &para[..para.len() - body.len()];
            let style = if indent.is_empty() { t.bold(t.fg) } else { t.text() };
            for l in wrap_text(body, inner_w.saturating_sub(indent.len())) {
                lines.push(Line::from(Span::styled(format!("{indent}{l}"), style)));
            }
        }
        lines.push(Line::raw(""));
        for l in wrap_text(&self.action.plan.display(&ctx.snap.workdir), inner_w) {
            lines.push(Line::from(Span::styled(l, t.s(edge))));
        }
        for l in wrap_text(&self.action.explain, inner_w) {
            lines.push(Line::from(Span::styled(l, t.dimmed())));
        }
        // keep the key line visible; scroll everything above it
        let room = (area.height.saturating_sub(2) as usize).saturating_sub(2).max(1);
        let max = lines.len().saturating_sub(room);
        self.max_scroll.set(max);
        let scroll = self.scroll.min(max);
        let mut lines: Vec<Line> = lines.into_iter().skip(scroll).take(room).collect();
        let more = if max > 0 { format!("   {} {}/{}  j/k scroll", t.g.down, scroll, max) } else { String::new() };
        lines.push(Line::raw(""));
        let yes = if red { t.key_red("Y") } else { t.key("y") };
        lines.push(Line::from(vec![
            yes,
            Span::styled(if red { " yes, do it (shift-y)   " } else { " run   " }, t.text()),
            t.key_dim("esc"),
            Span::styled(" cancel", t.text()),
            Span::styled(more, t.dimmed()),
        ]));
        let rect = centered(area, w, lines.len() as u16 + 2);
        f.render_widget(Clear, rect);
        let title = if red { format!("{} not recoverable", t.g.warn) } else { "confirm".to_string() };
        let block = t.modal(Line::from(title).style(t.s(edge)), "", edge);
        let inner = block.inner(rect);
        f.render_widget(block, rect);
        f.render_widget(Paragraph::new(lines), inner);
    }
}
