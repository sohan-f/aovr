use super::super::{
    components::*,
    render::{Buffer, Line, Span},
    theme::*,
};
use crate::{
    app::{App, OverlayRow},
    keys,
};
use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

struct SectionRange {
    header: Line,
    start_line: usize,
    end_line: usize,
}

fn draw_lines(buf: &mut Buffer, area: Rect, lines: &[Line], scroll: usize) {
    for row in 0..area.height {
        let line_idx = scroll + row as usize;
        if line_idx >= lines.len() {
            break;
        }
        buf.set_line(
            area.x,
            area.y.saturating_add(row),
            &lines[line_idx],
            area.width,
        );
    }
}

pub fn draw(buf: &mut Buffer, app: &mut App, crumb: Rect, body: Rect, foot: Rect) {
    let Some(target_name) = app.current_target_name().map(str::to_string) else {
        let inner = body_inner(body);
        if inner.height > 1 {
            buf.set_line(
                inner.x,
                inner.y.saturating_add(1),
                &Line::from(vec![
                    Span::styled("  \u{f02fd} ", Style::default().fg(FG_DIM)),
                    Span::styled("No targets loaded.", Style::default().fg(FG_MID)),
                ]),
                inner.width,
            );
        }
        return;
    };

    #[cfg(feature = "virtual")]
    let right = if app.is_virtual() {
        "virtual \u{b7} overlays"
    } else {
        "overlays"
    };
    #[cfg(not(feature = "virtual"))]
    let right = "overlays";
    render_breadcrumb(buf, &format!("\u{f004d}  {target_name}"), right, crumb);

    let actionable = app.visible_overlays();
    let broken = app.visible_broken();

    let (search_area, list_area) = search_split(body);
    app.search_bar_area = Some(search_area);
    draw_search_bar(buf, app, search_area, "overlays", actionable.len());

    let mut enabled_rows: Vec<(usize, &OverlayRow)> = Vec::new();
    let mut disabled_rows: Vec<(usize, &OverlayRow)> = Vec::new();
    for pair in actionable.iter().enumerate() {
        if pair.1.enabled {
            enabled_rows.push(pair);
        } else {
            disabled_rows.push(pair);
        }
    }

    let mut lines: Vec<Line> = Vec::with_capacity(actionable.len() + broken.len() + 6);
    let mut selected_line_idx: Option<usize> = None;
    let mut sections: Vec<SectionRange> = Vec::with_capacity(3);

    let mut append_section = |icon: &'static str,
                              title: &'static str,
                              color: Color,
                              rows: &[(usize, &OverlayRow)],
                              is_enabled: bool| {
        if rows.is_empty() {
            return;
        }
        if !lines.is_empty() {
            lines.push(section_divider());
        }
        let start = lines.len();
        let head = section_head(icon, title, color);
        lines.push(head.clone());
        lines.push(section_divider());
        for (idx, row) in rows {
            if *idx == app.selected_overlay {
                selected_line_idx = Some(lines.len());
            }
            lines.push(overlay_line(
                &row.name,
                *idx == app.selected_overlay,
                is_enabled,
            ));
        }
        sections.push(SectionRange {
            header: head,
            start_line: start,
            end_line: lines.len(),
        });
    };

    append_section("\u{f0132}", "Enabled", C_OK, &enabled_rows, true);
    append_section("\u{f00ad}", "Disabled", C_WARN, &disabled_rows, false);

    if !broken.is_empty() {
        if !lines.is_empty() {
            lines.push(section_divider());
        }
        let start = lines.len();
        let head = section_head("\u{f0026}", "Broken", C_ERR);
        lines.push(head.clone());
        lines.push(section_divider());
        for name in &broken {
            lines.push(Line::from(vec![
                Span::raw("   "),
                Span::styled("\u{f0026} ", Style::default().fg(C_ERR)),
                Span::styled(format!("  {name}"), Style::default().fg(C_ERR).dim()),
            ]));
        }
        sections.push(SectionRange {
            header: head,
            start_line: start,
            end_line: lines.len(),
        });
    }

    if actionable.is_empty() && broken.is_empty() {
        let msg = if app.overlay_search.is_empty() {
            String::from("No overlays for this target.")
        } else {
            format!("No overlays match \"/{}\".", app.overlay_search)
        };
        lines.push(Line::from(vec![
            Span::styled("  \u{f02fd} ", Style::default().fg(FG_DIM)),
            Span::styled(msg, Style::default().fg(FG_MID)),
        ]));
    }

    let inner = body_inner(list_area);
    let view_h = inner.height as usize;

    let mut scroll = app.detail_scroll as usize;

    if let Some(target_line) = selected_line_idx
        && view_h > 0
    {
        if target_line < scroll {
            scroll = target_line;
        } else if target_line >= scroll + view_h {
            scroll = target_line.saturating_sub(view_h - 1);
        }
    }

    let sticky_sec = sections
        .iter()
        .find(|s| scroll > s.start_line && scroll < s.end_line);

    if let Some(sec) = sticky_sec {
        let sticky_view_h = view_h.saturating_sub(1);
        if let Some(target_line) = selected_line_idx
            && sticky_view_h > 0
        {
            if target_line < scroll {
                scroll = target_line;
            } else if target_line >= scroll + sticky_view_h {
                scroll = target_line.saturating_sub(sticky_view_h - 1);
            }
        }

        let final_sticky = sections
            .iter()
            .find(|s| scroll > s.start_line && scroll < s.end_line)
            .unwrap_or(sec);

        if inner.height > 0 {
            buf.set_line(inner.x, inner.y, &final_sticky.header, inner.width);
        }
        if inner.height > 1 {
            let scroll_area = Rect::new(
                inner.x,
                inner.y.saturating_add(1),
                inner.width,
                inner.height.saturating_sub(1),
            );
            draw_lines(buf, scroll_area, &lines, scroll);
        }
    } else {
        draw_lines(buf, inner, &lines, scroll);
    }

    let narrow = list_area.width < NARROW;
    let hints = if narrow {
        keys::DETAIL_NARROW
    } else {
        keys::DETAIL_WIDE
    };
    render_search_footer(buf, app, hints, foot);
}
