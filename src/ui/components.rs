use super::{
    render::{Buffer, Line, Span},
    theme::*,
};
use crate::{
    app::{App, SEARCH_BAR_H, SEARCH_GAP_H},
    keys::Hint,
};
use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn draw_header_banner(buf: &mut Buffer, area: Rect, full: bool) {
    if full {
        let logo_line = Line::from(vec![
            Span::raw("  "),
            Span::styled("\u{f50f} ", Style::default().fg(ACCENT_HI).bold()),
            Span::styled("A O V R", Style::default().fg(ACCENT_HI).bold()),
        ]);
        let sub_line = Line::from(vec![
            Span::raw("      "),
            Span::styled(
                format!("Toggle Overlays  \u{b7}  v{VERSION}"),
                Style::default().fg(FG_DIM),
            ),
        ]);
        if area.height > 1 {
            buf.set_line(area.x, area.y.saturating_add(1), &logo_line, area.width);
        }
        if area.height > 2 {
            buf.set_line(area.x, area.y.saturating_add(2), &sub_line, area.width);
        }
    } else {
        let compact_line = Line::from(vec![
            Span::styled(" \u{e70e} ", Style::default().fg(ACCENT)),
            Span::styled("AOVR", Style::default().fg(ACCENT).bold()),
            Span::styled("  \u{2502}  Toggle Overlays", Style::default().fg(FG_DIM)),
        ]);
        buf.set_line(area.x, area.y, &compact_line, area.width);
    }
}

pub fn render_breadcrumb(buf: &mut Buffer, left: &str, right: &str, area: Rect) {
    let gutter = Span::styled(" \u{258e} ", Style::default().fg(ACCENT));
    let left_line = Line::from(vec![
        gutter,
        Span::styled(left.to_string(), Style::default().fg(FG).bold()),
    ]);

    let right_line = Line::from(vec![
        Span::styled(" \u{f01d9} ", Style::default().fg(FG_DIM)),
        Span::styled(right.to_string(), Style::default().fg(ACCENT_DIM).bold()),
        Span::raw("  "),
    ]);

    let left_w = left_line.width();
    let right_w = right_line.width();
    let need_w = left_w.saturating_add(right_w).saturating_add(2);

    if area.width >= need_w {
        buf.set_line(area.x, area.y, &left_line, area.width);
        let right_x = area.x.saturating_add(area.width).saturating_sub(right_w);
        buf.set_line(right_x, area.y, &right_line, right_w);
    } else {
        buf.set_line(area.x, area.y, &left_line, area.width);
    }
}

pub fn render_footer(buf: &mut Buffer, status: &str, hints: &[Hint], area: Rect) {
    if area.height == 0 {
        return;
    }
    let rule = Line::from(vec![Span::styled(
        "\u{2500}".repeat(area.width as usize),
        Style::default().fg(RULE_FG),
    )]);
    buf.set_line(area.x, area.y, &rule, area.width);
    if area.height < 2 {
        return;
    }

    let mut spans: Vec<Span> = vec![Span::raw("  ")];
    let mut used: u16 = 2;

    if !status.is_empty() {
        let max_status_w = ((area.width as usize) * 40 / 100).max(12);
        let msg = truncate_str(status, max_status_w);
        let msg_len = msg.chars().count() as u16;

        spans.push(Span::styled(msg, Style::default().fg(FG_MID)));
        spans.push(Span::styled("   \u{2502}   ", Style::default().fg(RULE_FG)));

        used += 2 + msg_len + 7;
    }

    for hint in hints {
        let item_w = (hint.key.chars().count() + 1 + hint.desc.chars().count() + 3) as u16;
        if used + item_w > area.width {
            break;
        }
        spans.push(Span::styled(
            hint.key.to_string(),
            Style::default().fg(ACCENT_DIM).bold(),
        ));
        spans.push(Span::styled(
            format!(" {}   ", hint.desc),
            Style::default().fg(FG_DIM),
        ));
        used += item_w;
    }

    buf.set_line(
        area.x,
        area.y.saturating_add(1),
        &Line::from(spans),
        area.width,
    );
}

pub fn render_search_footer(buf: &mut Buffer, app: &App, hints: &[Hint], area: Rect) {
    if app.searching {
        render_footer(buf, &app.status, crate::keys::SEARCHING, area);
    } else {
        render_footer(buf, &app.status, hints, area);
    }
}

/// (search bar, list) areas: gap row, 3-row bar, remaining rows.
pub fn search_split(body: Rect) -> (Rect, Rect) {
    let search_h = SEARCH_BAR_H.min(body.height.saturating_sub(SEARCH_GAP_H));
    let search = Rect::new(
        body.x,
        body.y.saturating_add(SEARCH_GAP_H),
        body.width,
        search_h,
    );
    let list_y = search.y.saturating_add(search.height);
    let list_h = body.y.saturating_add(body.height).saturating_sub(list_y);
    let list = Rect::new(body.x, list_y, body.width, list_h);
    (search, list)
}

pub fn draw_search_bar(buf: &mut Buffer, app: &mut App, area: Rect, scope: &str, matches: usize) {
    let query = app.active_search_query().to_string();
    let focused = app.searching;
    let border_color: Color = if focused { ACCENT } else { RULE_FG };
    let border = Style::default().fg(border_color);

    if area.height == 0 || area.width == 0 {
        app.search_clear_area = None;
        return;
    }

    let title = if query.is_empty() {
        format!(" Search \u{b7} {scope} ")
    } else {
        format!(
            " Search \u{b7} {scope} \u{b7} {matches} match{} ",
            if matches == 1 { "" } else { "es" }
        )
    };
    let title_style = Style::default().fg(if focused { ACCENT_HI } else { FG_DIM });
    let inner_w = area.width.saturating_sub(2) as usize;
    let title_w = Line::from(title.as_str()).width() as usize;
    let dashes = "\u{2500}".repeat(inner_w.saturating_sub(title_w));
    buf.set_line(
        area.x,
        area.y,
        &Line::from(vec![
            Span::styled("\u{256d}", border),
            Span::styled(title, title_style),
            Span::styled(dashes, border),
            Span::styled("\u{256e}", border),
        ]),
        area.width,
    );

    if area.height > 1 {
        let inner_x = area.x.saturating_add(2);
        let inner_w = area.width.saturating_sub(4);
        let clear_w = inner_w.min(3);
        let input_w = inner_w.saturating_sub(clear_w);
        let clear_area = Rect::new(
            inner_x.saturating_add(input_w),
            area.y.saturating_add(1),
            clear_w,
            1,
        );

        buf.set_line(area.x, area.y.saturating_add(1), &Line::from("\u{2502}"), 1);
        if area.width > 1 {
            let right_x = area.x.saturating_add(area.width).saturating_sub(1);
            buf.set_line(
                right_x,
                area.y.saturating_add(1),
                &Line::from("\u{2502}"),
                1,
            );
        }

        let input = if focused {
            Line::from(vec![
                Span::styled(" / ", Style::default().fg(ACCENT)),
                Span::styled(query.clone(), Style::default().fg(FG).bold()),
                Span::styled("\u{258c}", Style::default().fg(ACCENT_HI)),
            ])
        } else if query.is_empty() {
            Line::from(vec![Span::styled(
                " /  Filter\u{2026}  (press / or click)",
                Style::default().fg(FG_DIM),
            )])
        } else {
            Line::from(vec![
                Span::styled(" / ", Style::default().fg(ACCENT)),
                Span::styled(query.clone(), Style::default().fg(FG)),
            ])
        };
        buf.set_line(inner_x, area.y.saturating_add(1), &input, input_w);

        if query.is_empty() {
            app.search_clear_area = None;
        } else {
            app.search_clear_area = Some(clear_area);
            let clear_x = clear_area.x.saturating_add(clear_w.saturating_sub(1) / 2);
            buf.set_line(
                clear_x,
                area.y.saturating_add(1),
                &Line::from(vec![Span::styled("\u{d7}", Style::default().fg(FG_DIM))]),
                1,
            );
        }
    } else {
        app.search_clear_area = None;
    }

    if area.height > 2 {
        let dashes = "\u{2500}".repeat(area.width.saturating_sub(2) as usize);
        buf.set_line(
            area.x,
            area.y.saturating_add(2),
            &Line::from(vec![
                Span::styled("\u{2570}", border),
                Span::styled(dashes, border),
                Span::styled("\u{256f}", border),
            ]),
            area.width,
        );
    }
}

pub fn body_inner(area: Rect) -> Rect {
    Rect::new(
        area.x.saturating_add(2),
        area.y.saturating_add(1),
        area.width.saturating_sub(4),
        area.height.saturating_sub(2),
    )
}

pub fn section_head(icon: &str, label: &str, color: Color) -> Line {
    Line::from(vec![
        Span::raw("  "),
        Span::styled(
            format!("{icon}  {label}"),
            Style::default().fg(color).bold(),
        ),
    ])
}

pub fn section_divider() -> Line {
    Line::from("")
}

pub fn overlay_line(name: &str, selected: bool, enabled: bool) -> Line {
    let (icon, icon_color) = if enabled {
        ("\u{f05e0}", C_OK)
    } else {
        ("\u{f00ad}", C_WARN)
    };

    if selected {
        Line::from(vec![
            Span::styled(" \u{f0da} ", Style::default().fg(ACCENT).bg(SEL_BG).bold()),
            Span::styled(
                format!("{icon} "),
                Style::default().fg(ACCENT_HI).bg(SEL_BG),
            ),
            Span::styled(
                format!("  {name}"),
                Style::default().fg(SEL_FG).bg(SEL_BG).bold(),
            ),
        ])
    } else {
        Line::from(vec![
            Span::raw("   "),
            Span::styled(format!("{icon} "), Style::default().fg(icon_color)),
            Span::styled(format!("  {name}"), Style::default().fg(FG_MID)),
        ])
    }
}

pub fn key_ref_row(key: &str, desc: &str, narrow: bool) -> Line {
    let col_w = if narrow { 14 } else { 18 };
    let key_padded = format!("{key:<col_w$}");
    Line::from(vec![
        Span::raw("   "),
        Span::styled(key_padded, Style::default().fg(ACCENT_DIM).bold()),
        Span::raw("   "),
        Span::styled(desc.to_string(), Style::default().fg(FG_MID)),
    ])
}

pub fn truncate_str(s: &str, max_chars: usize) -> String {
    let char_count = s.chars().count();
    if char_count <= max_chars {
        return s.to_string();
    }
    if max_chars <= 1 {
        return "\u{2026}".chars().take(max_chars).collect();
    }
    let mut out: String = s.chars().take(max_chars - 1).collect();
    out.push('\u{2026}');
    out
}
