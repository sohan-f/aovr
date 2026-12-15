use super::super::{
    components::*,
    render::{Buffer, Line, Span},
    theme::*,
};
use crate::{app::App, keys, screens::Screen};
use alloc::{format, string::String};

pub fn draw(buf: &mut Buffer, app: &mut App, crumb: Rect, body: Rect, foot: Rect) {
    let indices = app.visible_target_indices();
    let count = indices.len();
    let pos = if count == 0 {
        String::from("empty")
    } else {
        format!("{}/{}", app.selected_target + 1, count)
    };
    #[cfg(feature = "virtual")]
    let right = if app.is_virtual() {
        format!("virtual \u{b7} {pos}")
    } else {
        pos
    };
    #[cfg(not(feature = "virtual"))]
    let right = pos;
    render_breadcrumb(buf, "\u{f04fe}  Targets", &right, crumb);

    let (search_area, list_area) = search_split(body);
    app.search_bar_area = Some(search_area);
    draw_search_bar(buf, app, search_area, "targets+overlays", count);

    if indices.is_empty() {
        let msg = if app.target_search.is_empty() {
            String::from("No targets found.")
        } else {
            format!("No targets match \"/{}\".", app.target_search)
        };
        let inner = body_inner(list_area);
        if inner.height > 1 {
            buf.set_line(
                inner.x,
                inner.y.saturating_add(1),
                &Line::from(vec![
                    Span::styled("  \u{f02fd} ", Style::default().fg(FG_DIM)),
                    Span::styled(msg, Style::default().fg(FG_MID)),
                ]),
                inner.width,
            );
        }
        render_footer(buf, &app.status, keys::EMPTY, foot);
        return;
    }

    debug_assert!(matches!(app.screen, Screen::Targets));

    let narrow = list_area.width < NARROW;
    let inner = body_inner(list_area);
    let view_h = inner.height as usize;
    let selected = app.selected_target;

    // Window starts at the top until the selection passes the viewport.
    let start = if view_h == 0 || selected < view_h {
        0
    } else {
        selected + 1 - view_h
    };

    for (i, &idx) in indices.iter().enumerate() {
        if i < start {
            continue;
        }
        let row = i - start;
        if row >= view_h {
            break;
        }
        let y = inner.y.saturating_add(row as u16);
        let name = &app.target_order[idx];
        let total = app.targets.get(name).map(|t| t.total()).unwrap_or(0);
        let sel = i == selected;
        let bg = if sel { SEL_BG } else { PANEL_BG };

        let row_area = Rect::new(inner.x, y, inner.width, 1);
        buf.fill(row_area, Style::default().bg(bg));

        let mut prefix_style = Style::default().fg(ACCENT).bg(bg);
        if sel {
            prefix_style = prefix_style.bold();
        }
        let prefix = Span::styled(if sel { " \u{f0da} " } else { "   " }, prefix_style);

        let mut label_style = Style::default().fg(if sel { SEL_FG } else { FG }).bg(bg);
        if sel {
            label_style = label_style.bold();
        }
        let label = Span::styled(format!("\u{f17b}  {name}"), label_style);

        let badge_text = if narrow {
            format!("  \u{d7}{total}")
        } else {
            format!("   ({total} overlay{})", if total == 1 { "" } else { "s" })
        };
        let badge = Span::styled(
            badge_text,
            Style::default()
                .fg(if sel { ACCENT_DIM } else { FG_DIM })
                .bg(bg),
        );

        buf.set_line(
            inner.x,
            y,
            &Line::from(vec![prefix, label, badge]),
            inner.width,
        );
    }

    let hints = if narrow {
        keys::TARGETS_NARROW
    } else {
        keys::TARGETS_WIDE
    };
    render_search_footer(buf, app, hints, foot);
}
