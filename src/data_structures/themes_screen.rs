use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::{Ctx, Effect, InternalOp, Palette, Theme, Variant};
use crate::helpers::{keep_visible, nav, pad, pad_left};

/// Screen 7: every color scheme, with a live preview of the highlighted one.
/// `⏎` applies it and remembers it for the next start.
#[derive(Default)]
pub struct ThemesScreen {
    sel: usize,
    offset: usize,
    /// Whether `sel` was moved to the active scheme yet (first draw or key).
    synced: bool,
}

impl ThemesScreen {
    fn sync(&mut self, current: &Palette) {
        if !self.synced {
            self.sel = Palette::ALL.iter().position(|p| p == current).unwrap_or(0);
            self.synced = true;
        }
    }

    pub fn hints(&self) -> Vec<(&'static str, &'static str)> {
        vec![("j/k", "move"), ("⏎", "apply"), ("g/G", "first/last")]
    }

    pub fn handle_key(&mut self, key: &KeyEvent, ctx: &Ctx) -> Option<Effect> {
        self.sync(ctx.theme.palette);
        if let Some(s) = nav(key, self.sel, Palette::ALL.len()) {
            self.sel = s;
            return Some(Effect::Nothing);
        }
        match key.code {
            KeyCode::Enter => Some(Effect::Internal(InternalOp::SetTheme(Palette::ALL[self.sel].id()))),
            _ => None,
        }
    }

    pub fn draw(&mut self, f: &mut Frame, area: Rect, ctx: &Ctx) {
        self.sync(ctx.theme.palette);
        let t = ctx.theme;
        let [list_area, preview_area] = Layout::horizontal([Constraint::Length(44), Constraint::Min(30)]).areas(area);
        self.draw_list(f, list_area, t);
        let preview = t.with_palette(&Palette::ALL[self.sel]);
        Self::draw_preview(f, preview_area, &preview);
    }

    fn draw_list(&mut self, f: &mut Frame, area: Rect, t: &Theme) {
        let g = &t.g;
        let block = t.pane(format!("Themes {} {}", g.sep, Palette::ALL.len()), &format!("now: {}", t.palette.id()), true);
        let inner = block.inner(area);
        f.render_widget(block, area);
        let w = inner.width as usize;

        let mut lines: Vec<Line> = Vec::new();
        let mut sel_line = 0;
        let mut group = None;
        for (i, p) in Palette::ALL.iter().enumerate() {
            if group != Some(p.variant) {
                if group.is_some() {
                    lines.push(Line::raw(""));
                }
                let label = if p.variant == Variant::Dark { "Dark" } else { "Light" };
                lines.push(Line::from(Span::styled(label, t.dimmed())));
                group = Some(p.variant);
            }
            let selected = i == self.sel;
            if selected {
                sel_line = lines.len();
            }
            let active = p == t.palette;
            let mark = if active { g.check } else if selected { g.pointer } else { " " };
            let mut spans = vec![
                Span::styled(format!("{mark} "), t.s(if active { t.ok } else { t.accent })),
                Span::styled(pad(p.name, w.saturating_sub(16)), if active { t.bold(t.fg) } else { t.text() }),
            ];
            spans.extend(swatches(p, t.truecolor, g.ascii));
            lines.push(t.row(spans, w, selected));
        }
        let h = inner.height as usize;
        keep_visible(&mut self.offset, sel_line, h);
        let lines: Vec<Line> = lines.into_iter().skip(self.offset).take(h).collect();
        f.render_widget(Paragraph::new(lines), inner);
    }

    /// A small mock of grove drawn entirely in `p`'s colors.
    fn draw_preview(f: &mut Frame, area: Rect, p: &Theme) {
        let g = &p.g;
        let block = p.pane(format!("Preview {} {}", g.sep, p.palette.id()), "⏎ applies", false);
        let inner = block.inner(area);
        f.render_widget(block, area);
        let w = inner.width as usize;
        let tab = |n: &str, on: bool| {
            Span::styled(format!(" {n} "), if on { Style::new().bg(p.sel).fg(p.accent) } else { p.dimmed() })
        };
        let name_w = 18.min(w / 3);
        let branch = |mark: &str, name: &str, up: &str, ab: (&str, ratatui::style::Color), subject: &str, age: &str, color, selected| {
            p.row(
                vec![
                    Span::styled(format!("{mark} "), p.s(p.accent)),
                    Span::styled(pad(name, name_w), p.s(color)),
                    Span::styled(pad(up, 16), p.dimmed()),
                    Span::styled(pad(ab.0, 8), p.s(ab.1)),
                    Span::styled(pad(subject, w.saturating_sub(name_w + 16 + 8 + 8)), p.text()),
                    Span::styled(pad_left(age, 4), p.dimmed()),
                ],
                w,
                selected,
            )
        };
        let lane = |i: usize, s: &str| Span::styled(s.to_string(), p.s(p.lane(i)));
        let mut lines = vec![
            Line::from(vec![tab("1 Dashboard", false), tab("2 Log", false), tab("3 Branches", true), tab("4", false), tab("7 Themes", false)]),
            Line::raw(""),
            Line::from(vec![
                Span::styled(pad("  name", name_w + 2), p.dimmed()),
                Span::styled(pad("upstream", 16), p.dimmed()),
                Span::styled(pad(&format!("{}{}", g.up, g.down), 8), p.dimmed()),
                Span::styled("last commit", p.dimmed()),
            ]),
            Line::from(Span::styled("─".repeat(w), p.s(p.border))),
            branch(g.star, "main", "origin/main", (&format!("{}0 {}0", g.up, g.down), p.dim), "Merge pull request #42", "2h", p.accent, false),
            branch(g.pointer, "feat/themes", "origin/feat/themes", (&format!("{}3 {}0", g.up, g.down), p.ok), "Add theme tab", "5m", p.branch, true),
            branch(" ", "fix/undo", "gone (deleted)", ("", p.dim), "Recreate every branch", "1d", p.fg, false),
            branch(" ", "origin/old", "—", ("", p.dim), "Old experiment", "3w", p.dim, false),
            Line::raw(""),
            Line::from(vec![lane(0, "● "), Span::styled("a1b2c3d ", p.dimmed()), p.chip("HEAD", p.accent), Span::raw(" "), Span::styled("Add theme tab", p.text())]),
            Line::from(vec![lane(0, "│ "), lane(1, "● "), Span::styled("e4f5a6b ", p.dimmed()), p.chip("v1.2", p.tag), Span::raw(" "), Span::styled("Tag release", p.text())]),
            Line::from(vec![lane(0, "● "), lane(1, "│ "), lane(2, "● "), Span::styled("Merge branch", p.text())]),
            Line::from(vec![lane(3, "● "), lane(4, "● "), Span::styled("Older work", p.dimmed())]),
            Line::raw(""),
            Line::from(vec![
                Span::styled(format!("{} pushed 3 commits   ", g.check), p.s(p.ok)),
                Span::styled(format!("{} rejected: non-fast-forward", g.cross), p.s(p.err)),
            ]),
            Line::raw(""),
            Line::from(vec![
                p.key(g.enter),
                Span::styled(" run  ", p.text()),
                p.key_red("Y"),
                Span::styled(" confirm  ", p.text()),
                p.key_dim("esc"),
                Span::styled(" close", p.text()),
            ]),
        ];
        let modal_w = w.min(48);
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(pad(" A dialog on a raised background", modal_w), Style::new().bg(p.bg_raised).fg(p.fg))));
        lines.push(Line::from(Span::styled(pad(" with a dimmed screen behind it", modal_w), Style::new().bg(p.bg_raised).fg(p.dim))));
        lines.push(Line::from(Span::styled(pad("", modal_w), Style::new().bg(p.shade))));
        f.render_widget(Paragraph::new(lines), inner);
    }
}

/// Colored blocks for the scheme's accent colors, on its own background.
fn swatches(p: &Palette, truecolor: bool, ascii: bool) -> Vec<Span<'static>> {
    let cell = if ascii { "#" } else { "█" };
    let bg = crate::helpers::color(p.bg, truecolor);
    let mut out = vec![Span::styled(" ", Style::new().bg(bg))];
    for c in [p.accent, p.branch, p.tag, p.ok, p.err, p.fg] {
        out.push(Span::styled(cell.repeat(2), Style::new().fg(crate::helpers::color(c, truecolor)).bg(bg)));
    }
    out.push(Span::styled(" ", Style::new().bg(bg)));
    out
}
