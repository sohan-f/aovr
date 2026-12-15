pub mod components;
pub mod render;
pub mod theme;
pub mod views;

pub use render::{Buffer, Renderer};

use theme::Rect;

use crate::{app::App, screens::Screen};

pub fn draw(buf: &mut Buffer, app: &mut App, area: Rect) {
    let banner_h = if area.height >= 22 { 3 } else { 1 };
    let banner_h = banner_h.min(area.height);
    let crumb_h = 1.min(area.height.saturating_sub(banner_h));
    let rest = area.height.saturating_sub(banner_h + crumb_h);
    let foot_h = 3.min(rest);

    let banner = Rect::new(area.x, area.y, area.width, banner_h);
    let crumb = Rect::new(area.x, area.y.saturating_add(banner_h), area.width, crumb_h);
    let body_y = crumb.y.saturating_add(crumb.height);
    let body = Rect::new(area.x, body_y, area.width, rest - foot_h);
    let foot = Rect::new(
        area.x,
        body_y.saturating_add(body.height),
        area.width,
        foot_h,
    );

    components::draw_header_banner(buf, banner, banner_h == 3);

    match app.screen {
        Screen::Targets => views::targets::draw(buf, app, crumb, body, foot),
        Screen::Detail => views::detail::draw(buf, app, crumb, body, foot),
        Screen::About => views::about::draw(buf, app, crumb, body, foot),
    }
}
