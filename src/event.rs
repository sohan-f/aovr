use core::time::Duration;

use crate::{
    app::{App, CHROME_ROWS, SEARCH_BAR_H, SEARCH_GAP_H},
    error::Result,
    screens::Screen,
    term::{Key, TermEvent, Terminal},
};

pub enum Outcome {
    Quit,
    Changed,
    Unchanged,
}

/// (list, about) viewport heights for a terminal with `rows` rows.
fn viewport_heights(rows: u16) -> (u16, u16) {
    (
        rows.saturating_sub(CHROME_ROWS + 2 + 2 + SEARCH_GAP_H + SEARCH_BAR_H),
        rows.saturating_sub(CHROME_ROWS + 2),
    )
}

/// At least one row, so a tiny terminal still moves.
fn half_page(height: u16) -> u16 {
    (height / 2).max(1)
}

pub fn handle(app: &mut App, term: &mut Terminal, timeout: Duration) -> Result<Outcome> {
    let Some(event) = term.next_event(timeout)? else {
        return Ok(Outcome::Unchanged);
    };

    match event {
        TermEvent::Closed => return Ok(Outcome::Quit),
        TermEvent::Unknown => return Ok(Outcome::Unchanged),
        TermEvent::Resize => return Ok(Outcome::Changed),
        _ => {}
    }

    let (_cols, rows) = term.size();
    let (list_h, about_h) = viewport_heights(rows);

    match event {
        TermEvent::MouseDown { x, y } => {
            if app.search_clear_hit(x, y) {
                app.cancel_search();
            } else if app.search_bar_hit(x, y) {
                match app.screen {
                    Screen::Targets | Screen::Detail => app.start_search(),
                    Screen::About => {}
                }
            }
            Ok(Outcome::Changed)
        }
        TermEvent::MouseScroll { down } => {
            if app.searching {
                if !app.search_has_matches() {
                    return Ok(Outcome::Unchanged);
                }
                app.confirm_search();
            }
            match app.screen {
                Screen::Targets => {
                    if down {
                        app.move_target_down();
                    } else {
                        app.move_target_up();
                    }
                }
                Screen::Detail => {
                    if down {
                        app.move_overlay_down();
                    } else {
                        app.move_overlay_up();
                    }
                    app.clamp_detail_scroll(list_h);
                }
                Screen::About => {
                    if down {
                        let max = crate::ui::views::about::content_len(app.is_virtual())
                            .saturating_sub(about_h);
                        app.scroll_about_down(max);
                    } else {
                        app.scroll_about_up();
                    }
                }
            }
            Ok(Outcome::Changed)
        }
        TermEvent::Key(key) => handle_key(app, key, list_h, about_h),
        TermEvent::Resize | TermEvent::Closed | TermEvent::Unknown => Ok(Outcome::Unchanged),
    }
}

fn handle_key(app: &mut App, key: Key, list_h: u16, about_h: u16) -> Result<Outcome> {
    if app.searching {
        match app.screen {
            Screen::Targets | Screen::Detail => {
                let detail = app.screen == Screen::Detail;
                match key {
                    Key::Esc => app.cancel_search(),
                    Key::Enter => {
                        app.confirm_search();
                        if detail {
                            app.clamp_detail_scroll(list_h);
                        }
                    }
                    Key::Backspace | Key::Delete => {
                        app.pop_search_char();
                        if detail {
                            app.clamp_detail_scroll(list_h);
                        }
                    }
                    Key::Ctrl('u') => {
                        app.clear_search_line();
                        if detail {
                            app.clamp_detail_scroll(list_h);
                        }
                    }
                    Key::Ctrl('c') => app.cancel_search(),
                    Key::Char(c) => {
                        app.push_search_char(c);
                        if detail {
                            app.clamp_detail_scroll(list_h);
                        }
                    }
                    _ => {}
                }
            }
            Screen::About => app.searching = false,
        }
        return Ok(Outcome::Changed);
    }

    match app.screen {
        Screen::Targets => match key {
            Key::Char('q') => return Ok(Outcome::Quit),
            Key::Char('a') => app.enter_about(),
            Key::Char('r') => app.reload(),

            Key::Char('/') => app.start_search(),
            Key::Esc if !app.target_search.is_empty() => app.cancel_search(),

            Key::Up | Key::Char('k') => app.move_target_up(),
            Key::Down | Key::Char('j') => app.move_target_down(),
            Key::Home | Key::Char('g') => app.select_target_first(),
            Key::End | Key::Char('G') => app.select_target_last(),

            Key::PageUp => app.page_target_up(list_h),
            Key::PageDown => app.page_target_down(list_h),
            Key::Ctrl('u') => app.page_target_up(half_page(list_h)),
            Key::Ctrl('d') => app.page_target_down(half_page(list_h)),

            Key::Enter | Key::Char(' ') | Key::Char('l') | Key::Right => app.enter_detail(),
            _ => {}
        },

        Screen::Detail => match key {
            Key::Char('q') => return Ok(Outcome::Quit),
            Key::Char('a') => app.enter_about(),
            Key::Char('/') => app.start_search(),
            Key::Esc | Key::Left | Key::Char('h') => {
                if key == Key::Esc && !app.overlay_search.is_empty() {
                    // Esc with a query only clears it; without one it goes back.
                    app.cancel_search();
                } else {
                    app.overlay_search.clear();
                    app.clear_status();
                    app.screen = Screen::Targets;
                }
            }

            Key::Up | Key::Char('k') => {
                app.move_overlay_up();
                app.clamp_detail_scroll(list_h);
            }
            Key::Down | Key::Char('j') => {
                app.move_overlay_down();
                app.clamp_detail_scroll(list_h);
            }
            Key::Home | Key::Char('g') => {
                app.select_overlay_first();
                app.clamp_detail_scroll(list_h);
            }
            Key::End | Key::Char('G') => {
                app.select_overlay_last();
                app.clamp_detail_scroll(list_h);
            }

            Key::PageUp => {
                app.page_overlay_up(list_h);
                app.clamp_detail_scroll(list_h);
            }
            Key::PageDown => {
                app.page_overlay_down(list_h);
                app.clamp_detail_scroll(list_h);
            }
            Key::Ctrl('u') => {
                app.page_overlay_up(half_page(list_h));
                app.clamp_detail_scroll(list_h);
            }
            Key::Ctrl('d') => {
                app.page_overlay_down(half_page(list_h));
                app.clamp_detail_scroll(list_h);
            }

            Key::Char(' ') => {
                app.apply_selected_overlay()?;
            }
            Key::Enter | Key::Char('l') | Key::Right => {
                app.apply_selected_overlay()?;
                app.screen = Screen::Targets;
            }
            _ => {}
        },

        Screen::About => {
            let max_scroll =
                crate::ui::views::about::content_len(app.is_virtual()).saturating_sub(about_h);
            let page = about_h;

            match key {
                Key::Char('q') => return Ok(Outcome::Quit),
                // Leaf screen: every "forward/back" key dismisses it.
                Key::Char('a')
                | Key::Esc
                | Key::Enter
                | Key::Char('h')
                | Key::Char('l')
                | Key::Left
                | Key::Right => app.back_from_about(),

                Key::Up | Key::Char('k') => app.scroll_about_up(),
                Key::Down | Key::Char('j') => app.scroll_about_down(max_scroll),
                Key::Home | Key::Char('g') => app.scroll_about_to_top(),
                Key::End | Key::Char('G') => app.scroll_about_to_bottom(max_scroll),

                Key::PageUp => app.scroll_about_page_up(page),
                Key::PageDown => app.scroll_about_page_down(page, max_scroll),
                Key::Ctrl('u') => app.scroll_about_page_up(half_page(page)),
                Key::Ctrl('d') => app.scroll_about_page_down(half_page(page), max_scroll),
                _ => {}
            }
        }
    }

    Ok(Outcome::Changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_heights_match_chrome() {
        let (list_h, about_h) = viewport_heights(24);
        assert_eq!(about_h, 24 - (CHROME_ROWS + 2));
        assert_eq!(
            list_h,
            24 - (CHROME_ROWS + 2 + 2 + SEARCH_GAP_H + SEARCH_BAR_H)
        );
        assert_eq!(viewport_heights(0), (0, 0));
        assert_eq!(half_page(0), 1);
    }
}
