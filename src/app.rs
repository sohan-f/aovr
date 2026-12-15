use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use core::time::Duration;

use crate::{
    error::Result,
    parsers::{TargetOverlays, Targets},
    screens::Screen,
    shell,
    sys::Monotonic,
    ui::theme::Rect,
};

pub const CHROME_ROWS: u16 = 5;
pub const SEARCH_BAR_H: u16 = 3;
pub const SEARCH_GAP_H: u16 = 1;

#[derive(Clone, Debug)]
pub struct OverlayRow {
    pub name: String,
    pub enabled: bool,
}

/// Smart-case query compiled once per filter pass.
enum SearchNeedle<'a> {
    Empty,
    Sensitive(&'a str),
    Insensitive(String),
}

impl<'a> SearchNeedle<'a> {
    fn new(query: &'a str) -> Self {
        if query.is_empty() {
            Self::Empty
        } else if query.chars().any(|c| c.is_uppercase()) {
            Self::Sensitive(query)
        } else {
            Self::Insensitive(query.to_lowercase())
        }
    }

    fn matches(&self, haystack: &str) -> bool {
        match self {
            Self::Empty => true,
            Self::Sensitive(needle) => haystack.contains(needle),
            Self::Insensitive(needle) => {
                // Package names are ASCII, so this path needs no allocation;
                // anything else keeps the original Unicode lowercasing.
                if haystack.is_ascii() && needle.is_ascii() && !needle.is_empty() {
                    haystack
                        .as_bytes()
                        .windows(needle.len())
                        .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
                } else {
                    haystack.to_lowercase().contains(needle.as_str())
                }
            }
        }
    }
}

pub struct App {
    pub screen: Screen,
    pub backend: shell::Backend,
    pub targets: Targets,
    pub target_order: Vec<String>,
    pub selected_target: usize,
    pub selected_overlay: usize,
    pub about_prev: Screen,
    pub status: String,
    /// Shown until replaced instead of expiring after a few seconds.
    pub status_persistent: bool,
    pub status_expires_at: Option<Monotonic>,
    pub detail_scroll: u16,
    pub about_scroll: u16,
    pub target_search: String,
    pub overlay_search: String,
    pub searching: bool,
    pub search_bar_area: Option<Rect>,
    pub search_clear_area: Option<Rect>,
}

impl App {
    pub fn empty() -> Self {
        Self {
            screen: Screen::Targets,
            backend: shell::Backend::default(),
            targets: Targets::default(),
            target_order: Vec::new(),
            selected_target: 0,
            selected_overlay: 0,
            about_prev: Screen::Targets,
            status: String::new(),
            status_persistent: false,
            detail_scroll: 0,
            status_expires_at: None,
            about_scroll: 0,
            target_search: String::new(),
            overlay_search: String::new(),
            searching: false,
            search_bar_area: None,
            search_clear_area: None,
        }
    }

    pub fn set_status(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_persistent = false;
        self.status_expires_at = None;
    }

    pub fn set_persistent_status(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_persistent = true;
        self.status_expires_at = None;
    }

    pub fn clear_status(&mut self) {
        self.status.clear();
        self.status_persistent = false;
        self.status_expires_at = None;
    }

    pub fn reload(&mut self) {
        match self.backend.list() {
            Ok(targets) => {
                self.targets = targets;
                self.refresh_order();
                let count = self.target_order.len();
                self.set_status(format!(
                    "✓ Loaded {count} target{}",
                    if count == 1 { "" } else { "s" }
                ));
            }
            Err(err) => self.set_persistent_status(format!("Load failed: {err}")),
        }
    }

    /// On failure the chosen backend is kept so `r` retries the same source.
    pub fn load() -> Self {
        let mut backend = shell::Backend::from_env();
        match backend.list() {
            Ok(targets) => Self::with_backend(targets, backend),
            Err(err) => {
                let mut app = Self::with_backend(Targets::default(), backend);
                app.set_persistent_status(format!("Load failed: {err}"));
                app
            }
        }
    }

    #[cfg(all(test, feature = "virtual"))]
    pub fn with_targets(targets: Targets) -> Self {
        Self::with_backend(targets.clone(), shell::Backend::virtual_targets(targets))
    }

    fn with_backend(targets: Targets, backend: shell::Backend) -> Self {
        let mut app = Self::empty();
        app.targets = targets;
        app.backend = backend;
        app.refresh_order();
        app
    }

    pub fn is_virtual(&self) -> bool {
        self.backend.is_virtual()
    }

    pub fn refresh_order(&mut self) {
        self.target_order = self.targets.keys().cloned().collect();
        self.target_order.sort();

        self.selected_target = self
            .selected_target
            .min(self.visible_target_count().saturating_sub(1));

        let max_overlay = self.visible_overlay_count().saturating_sub(1);
        self.selected_overlay = self.selected_overlay.min(max_overlay);
    }

    fn target_has_match(target: &TargetOverlays, needle: &SearchNeedle) -> bool {
        target
            .enabled
            .iter()
            .chain(target.disabled.iter())
            .chain(target.broken.iter())
            .any(|name| needle.matches(name))
    }

    fn target_visible(&self, name: &str, needle: &SearchNeedle) -> bool {
        needle.matches(name)
            || self
                .targets
                .get(name)
                .is_some_and(|t| Self::target_has_match(t, needle))
    }

    pub fn visible_target_indices(&self) -> Vec<usize> {
        let needle = SearchNeedle::new(&self.target_search);
        self.target_order
            .iter()
            .enumerate()
            .filter(|(_, name)| self.target_visible(name, &needle))
            .map(|(i, _)| i)
            .collect()
    }

    /// Number of visible targets, without allocating the index list.
    pub fn visible_target_count(&self) -> usize {
        let needle = SearchNeedle::new(&self.target_search);
        self.target_order
            .iter()
            .filter(|name| self.target_visible(name, &needle))
            .count()
    }

    pub fn visible_overlays(&self) -> Vec<OverlayRow> {
        let needle = SearchNeedle::new(&self.overlay_search);
        self.actionable_overlays()
            .into_iter()
            .filter(|row| needle.matches(&row.name))
            .collect()
    }

    /// Number of visible actionable overlays, without cloning their names.
    pub fn visible_overlay_count(&self) -> usize {
        let Some(target) = self.current_target() else {
            return 0;
        };
        let needle = SearchNeedle::new(&self.overlay_search);
        target
            .enabled
            .iter()
            .chain(target.disabled.iter())
            .filter(|name| needle.matches(name))
            .count()
    }

    /// Visit each visible actionable overlay by reference, enabled first.
    fn for_each_visible_overlay(&self, mut visit: impl FnMut(&str, bool)) {
        let Some(target) = self.current_target() else {
            return;
        };
        let needle = SearchNeedle::new(&self.overlay_search);
        for name in &target.enabled {
            if needle.matches(name) {
                visit(name, true);
            }
        }
        for name in &target.disabled {
            if needle.matches(name) {
                visit(name, false);
            }
        }
    }

    pub fn visible_broken(&self) -> Vec<String> {
        let needle = SearchNeedle::new(&self.overlay_search);
        self.broken_overlays()
            .into_iter()
            .filter(|name| needle.matches(name))
            .collect()
    }

    pub fn search_bar_hit(&self, x: u16, y: u16) -> bool {
        self.search_bar_area.is_some_and(|area| area.contains(x, y))
    }

    pub fn search_clear_hit(&self, x: u16, y: u16) -> bool {
        self.search_clear_area
            .is_some_and(|area| area.contains(x, y))
    }

    pub fn active_search_query(&self) -> &str {
        match self.screen {
            Screen::Detail => &self.overlay_search,
            _ => &self.target_search,
        }
    }

    fn active_search_query_mut(&mut self) -> &mut String {
        match self.screen {
            Screen::Detail => &mut self.overlay_search,
            _ => &mut self.target_search,
        }
    }

    pub fn start_search(&mut self) {
        self.searching = true;
    }

    pub fn search_has_matches(&self) -> bool {
        match self.screen {
            Screen::Detail => {
                if self.visible_overlay_count() > 0 {
                    return true;
                }
                let needle = SearchNeedle::new(&self.overlay_search);
                self.current_target()
                    .is_some_and(|t| t.broken.iter().any(|name| needle.matches(name)))
            }
            _ => {
                let needle = SearchNeedle::new(&self.target_search);
                self.target_order
                    .iter()
                    .any(|name| self.target_visible(name, &needle))
            }
        }
    }

    pub fn push_search_char(&mut self, c: char) {
        self.active_search_query_mut().push(c);
        self.reset_search_selection();
    }

    pub fn pop_search_char(&mut self) {
        self.active_search_query_mut().pop();
        self.reset_search_selection();
    }

    pub fn clear_search_line(&mut self) {
        self.active_search_query_mut().clear();
        self.reset_search_selection();
    }

    pub fn confirm_search(&mut self) {
        self.searching = false;
        self.reset_search_selection();
    }

    pub fn cancel_search(&mut self) {
        self.active_search_query_mut().clear();
        self.searching = false;
        self.reset_search_selection();
    }

    fn reset_search_selection(&mut self) {
        match self.screen {
            Screen::Detail => {
                self.selected_overlay = 0;
            }
            _ => {
                self.selected_target = 0;
                self.after_target_jump();
            }
        }
    }

    pub fn current_target_name(&self) -> Option<&str> {
        let needle = SearchNeedle::new(&self.target_search);
        let mut seen = 0;
        for name in &self.target_order {
            if self.target_visible(name, &needle) {
                if seen == self.selected_target {
                    return Some(name.as_str());
                }
                seen += 1;
            }
        }
        None
    }

    pub fn current_target(&self) -> Option<&TargetOverlays> {
        self.current_target_name()
            .and_then(|name| self.targets.get(name))
    }

    pub fn actionable_overlays(&self) -> Vec<OverlayRow> {
        let Some(target) = self.current_target() else {
            return Vec::new();
        };

        let mut rows = Vec::with_capacity(target.enabled.len() + target.disabled.len());
        for name in &target.enabled {
            rows.push(OverlayRow {
                name: name.clone(),
                enabled: true,
            });
        }
        for name in &target.disabled {
            rows.push(OverlayRow {
                name: name.clone(),
                enabled: false,
            });
        }
        rows
    }

    pub fn broken_overlays(&self) -> Vec<String> {
        self.current_target()
            .map(|t| t.broken.clone())
            .unwrap_or_default()
    }

    pub fn enter_detail(&mut self) {
        let query = self.target_search.clone();
        let overlay_match = if query.is_empty() {
            false
        } else {
            let needle = SearchNeedle::new(&query);
            self.current_target()
                .is_some_and(|t| Self::target_has_match(t, &needle))
        };
        self.overlay_search = if overlay_match { query } else { String::new() };
        let max = self.visible_overlay_count().saturating_sub(1);
        if self.selected_overlay > max {
            self.selected_overlay = 0;
        }
        self.detail_scroll = 0;
        self.clear_status();
        self.screen = Screen::Detail;
    }

    pub fn back_from_about(&mut self) {
        self.screen = self.about_prev;
    }

    pub fn move_target_up(&mut self) {
        self.page_target_up(1);
    }

    pub fn move_target_down(&mut self) {
        self.page_target_down(1);
    }

    pub fn page_target_up(&mut self, page: u16) {
        self.selected_target = self.selected_target.saturating_sub(page as usize);
        self.after_target_jump();
    }

    pub fn page_target_down(&mut self, page: u16) {
        let len = self.visible_target_count();
        if len > 0 {
            self.selected_target = (self.selected_target + page as usize).min(len - 1);
        }
        self.after_target_jump();
    }

    pub fn select_target_first(&mut self) {
        self.selected_target = 0;
        self.after_target_jump();
    }

    pub fn select_target_last(&mut self) {
        self.selected_target = self.visible_target_count().saturating_sub(1);
        self.after_target_jump();
    }

    /// The overlay cursor and detail scroll belong to the previous target.
    fn after_target_jump(&mut self) {
        self.selected_overlay = 0;
        self.detail_scroll = 0;
    }

    pub fn move_overlay_up(&mut self) {
        self.page_overlay_up(1);
    }

    pub fn move_overlay_down(&mut self) {
        self.page_overlay_down(1);
    }

    pub fn page_overlay_up(&mut self, page: u16) {
        self.selected_overlay = self.selected_overlay.saturating_sub(page as usize);
    }

    pub fn page_overlay_down(&mut self, page: u16) {
        let max = self.visible_overlay_count().saturating_sub(1);
        self.selected_overlay = (self.selected_overlay + page as usize).min(max);
    }

    pub fn select_overlay_first(&mut self) {
        self.selected_overlay = 0;
    }

    pub fn select_overlay_last(&mut self) {
        self.selected_overlay = self.visible_overlay_count().saturating_sub(1);
    }

    pub fn apply_selected_overlay(&mut self) -> Result<()> {
        let target_name = match self.current_target_name() {
            Some(n) => n.to_string(),
            None => return Ok(()),
        };

        let wanted = self.selected_overlay;
        let mut index = 0;
        let mut selected: Option<OverlayRow> = None;
        self.for_each_visible_overlay(|name, enabled| {
            if index == wanted {
                selected = Some(OverlayRow {
                    name: name.to_string(),
                    enabled,
                });
            }
            index += 1;
        });
        let Some(row) = selected else {
            self.set_status("No overlay selected.");
            return Ok(());
        };

        let new_enabled = !row.enabled;
        let overlay_name = row.name;

        // Surface shell errors in the status bar instead of crashing.
        if let Err(e) = self.backend.set_overlay(new_enabled, &overlay_name) {
            self.set_status(format!("Error: {e}"));
            return Ok(());
        }

        self.set_status(if new_enabled {
            format!("✓ Enabled {overlay_name}")
        } else {
            format!("○ Disabled {overlay_name}")
        });

        if let Err(e) = self.reload_keep_focus(Some(target_name), Some(overlay_name)) {
            self.set_persistent_status(format!("Reload failed: {e}"));
        }

        Ok(())
    }

    pub fn reload_keep_focus(
        &mut self,
        keep_target: Option<String>,
        keep_overlay: Option<String>,
    ) -> Result<()> {
        self.targets = self.backend.list()?;
        self.refresh_order();

        if let Some(name) = keep_target.as_ref() {
            let needle = SearchNeedle::new(&self.target_search);
            let mut pos = 0;
            for candidate in &self.target_order {
                if self.target_visible(candidate, &needle) {
                    if candidate == name {
                        self.selected_target = pos;
                        break;
                    }
                    pos += 1;
                }
            }
        }

        if let Some(ref overlay_name) = keep_overlay {
            let mut position: Option<usize> = None;
            let mut index = 0;
            self.for_each_visible_overlay(|name, _enabled| {
                if position.is_none() && name == overlay_name.as_str() {
                    position = Some(index);
                }
                index += 1;
            });
            if let Some(idx) = position {
                self.selected_overlay = idx;
            }
        }

        Ok(())
    }

    pub fn selected_overlay_line(&self) -> u16 {
        let enabled_count = self.current_target().map_or(0, |target| {
            let needle = SearchNeedle::new(&self.overlay_search);
            target
                .enabled
                .iter()
                .filter(|name| needle.matches(name))
                .count()
        });

        if self.selected_overlay < enabled_count {
            1u16 + self.selected_overlay as u16
        } else {
            let offset: u16 = if enabled_count > 0 {
                1 + enabled_count as u16 + 1 + 1
            } else {
                1
            };
            let row_index = (self.selected_overlay - enabled_count) as u16;
            offset + row_index
        }
    }

    pub fn clamp_detail_scroll(&mut self, viewport_height: u16) {
        if viewport_height == 0 {
            return;
        }
        let line = self.selected_overlay_line();
        if line >= self.detail_scroll.saturating_add(viewport_height) {
            self.detail_scroll = line + 1 - viewport_height;
        }
        if line < self.detail_scroll {
            self.detail_scroll = line;
        }
    }

    /// Returns true when an expired status was cleared (redraw).
    pub fn tick(&mut self) -> bool {
        if self.status.is_empty() || self.status_persistent {
            self.status_expires_at = None;
            return false;
        }
        match self.status_expires_at {
            Some(expires_at) => {
                if Monotonic::now() >= expires_at {
                    self.status.clear();
                    self.status_expires_at = None;
                    true
                } else {
                    false
                }
            }
            None => {
                self.status_expires_at = Some(Monotonic::now() + Duration::from_secs(3));
                false
            }
        }
    }

    /// Block budget until the status deadline; ~forever when none is pending.
    pub fn poll_timeout(&self) -> Duration {
        if self.status.is_empty() || self.status_persistent {
            return Duration::from_secs(3600);
        }
        match self.status_expires_at {
            Some(expires_at) => expires_at.saturating_duration_since(Monotonic::now()),
            None => Duration::ZERO,
        }
    }

    pub fn enter_about(&mut self) {
        self.about_scroll = 0;
        self.screen = Screen::About;
    }

    pub fn scroll_about_up(&mut self) {
        self.about_scroll = self.about_scroll.saturating_sub(1);
    }

    pub fn scroll_about_to_top(&mut self) {
        self.about_scroll = 0;
    }

    pub fn scroll_about_to_bottom(&mut self, max_scroll: u16) {
        self.about_scroll = max_scroll;
    }

    pub fn scroll_about_down(&mut self, max_scroll: u16) {
        if self.about_scroll < max_scroll {
            self.about_scroll = self.about_scroll.saturating_add(1);
        }
    }

    pub fn scroll_about_page_up(&mut self, amount: u16) {
        self.about_scroll = self.about_scroll.saturating_sub(amount);
    }

    pub fn scroll_about_page_down(&mut self, amount: u16, max_scroll: u16) {
        self.about_scroll = (self.about_scroll + amount).min(max_scroll);
    }
}

#[cfg(all(test, feature = "virtual"))]
mod tests {
    use super::*;

    fn fixture_targets() -> Targets {
        let enabled = TargetOverlays {
            enabled: vec!["a.enabled1".into(), "a.enabled2".into()],
            disabled: vec!["a.disabled1".into(), "a.disabled2".into()],
            broken: vec!["a.broken1".into()],
        };

        let second = TargetOverlays {
            disabled: vec!["b.disabled1".into()],
            ..TargetOverlays::default()
        };

        Targets::from([
            ("com.acme.a".to_string(), enabled),
            ("com.acme.b".to_string(), second),
        ])
    }

    #[test]
    fn refresh_order_sorts_and_clamps_selection() {
        let mut app = App::with_targets(fixture_targets());
        assert_eq!(app.target_order, ["com.acme.a", "com.acme.b"]);

        app.selected_target = 99;
        app.selected_overlay = 99;
        app.refresh_order();
        assert_eq!(app.selected_target, 1);
        assert_eq!(app.selected_overlay, 0);
    }

    #[test]
    fn actionable_overlays_excludes_broken() {
        let app = App::with_targets(fixture_targets());
        let rows = app.actionable_overlays();
        assert_eq!(rows.len(), 4, "broken overlays must not be toggleable");
        assert!(app.broken_overlays() == ["a.broken1"]);
    }

    #[test]
    fn selected_overlay_line_matches_rendered_layout() {
        let app = App::with_targets(fixture_targets());

        assert_eq!(app.selected_overlay, 0);
        assert_eq!(
            app.selected_overlay_line(),
            1,
            "first row sits below the section header"
        );

        let mut app = App::with_targets(fixture_targets());
        app.selected_overlay = 2;
        assert_eq!(
            app.selected_overlay_line(),
            5,
            "header + 2 enabled rows + blank + disabled header"
        );
    }

    #[test]
    fn clamp_detail_scroll_follows_selection() {
        let mut app = App::with_targets(fixture_targets());
        app.selected_overlay = 2;

        app.clamp_detail_scroll(3);
        assert_eq!(app.detail_scroll, 3, "line 5 is last visible (5 + 1 - 3)");

        app.clamp_detail_scroll(10);
        assert_eq!(app.detail_scroll, 3, "line 5 already visible");

        app.selected_overlay = 0;
        app.clamp_detail_scroll(10);
        assert_eq!(app.detail_scroll, 1, "scrolls back to the selected line");
    }

    #[test]
    fn load_failure_status_persists() {
        let mut app = App::empty();
        app.set_persistent_status("Load failed: boom");
        app.tick();
        app.tick();
        assert_eq!(app.status, "Load failed: boom");

        app.set_status("transient");
        app.tick();
        assert_eq!(app.status, "transient");
        app.status_expires_at = Some(Monotonic::now() - Duration::from_secs(1));
        app.tick();
        assert!(app.status.is_empty());
    }

    #[test]
    fn target_jumps_clamp_and_reset_overlay_cursor() {
        let mut app = App::with_targets(fixture_targets());
        app.selected_overlay = 1;

        app.select_target_last();
        assert_eq!(app.selected_target, 1);
        assert_eq!(app.selected_overlay, 0, "overlay cursor must reset");

        app.select_target_first();
        app.page_target_down(50);
        assert_eq!(app.selected_target, 1, "oversized page clamps to the end");

        app.page_target_up(50);
        assert_eq!(app.selected_target, 0, "page-up saturates at the top");

        let mut empty = App::empty();
        empty.select_target_last();
        empty.page_target_down(5);
        assert_eq!(empty.selected_target, 0, "empty list stays at 0");
    }

    #[test]
    fn overlay_jumps_clamp_to_actionable_rows() {
        let mut app = App::with_targets(fixture_targets());

        app.select_overlay_last();
        assert_eq!(app.selected_overlay, 3, "4 actionable rows, 0-based");

        app.page_overlay_down(50);
        assert_eq!(app.selected_overlay, 3, "never past the last row");

        app.page_overlay_up(50);
        assert_eq!(app.selected_overlay, 0);

        app.selected_overlay = 99;
        app.move_overlay_down();
        assert_eq!(app.selected_overlay, 3, "stale cursor is reeled back in");
    }

    #[test]
    fn target_search_filters_case_insensitively() {
        let mut app = App::with_targets(fixture_targets());
        assert_eq!(app.visible_target_indices().len(), 2);

        app.target_search = "acme.b".into();
        let visible = app.visible_target_indices();
        assert_eq!(visible.len(), 1);
        assert_eq!(app.target_order[visible[0]], "com.acme.b");

        app.target_search = "nomatch".into();
        assert!(app.visible_target_indices().is_empty());
        assert!(app.current_target_name().is_none());
    }

    #[test]
    fn uppercase_query_matches_case_sensitively() {
        let mut app = App::with_targets(fixture_targets());

        app.target_search = "ACME.B".into();
        assert!(
            app.visible_target_indices().is_empty(),
            "uppercase query must not match lowercase names"
        );

        app.target_search = "ACME".into();
        assert!(app.visible_target_indices().is_empty());

        app.overlay_search = "A.ENABLED1".into();
        assert!(
            app.visible_overlays().is_empty(),
            "uppercase query must not match lowercase overlays"
        );
    }

    #[test]
    fn target_search_matches_overlay_names() {
        let mut app = App::with_targets(fixture_targets());

        app.target_search = "enabled1".into();
        let visible = app.visible_target_indices();
        assert_eq!(visible.len(), 1);
        assert_eq!(
            app.target_order[visible[0]], "com.acme.a",
            "target matches via its overlay name"
        );

        app.target_search = "b.disabled1".into();
        let visible = app.visible_target_indices();
        assert_eq!(visible.len(), 1);
        assert_eq!(app.target_order[visible[0]], "com.acme.b");
    }

    #[test]
    fn enter_detail_carries_overlay_query_only_on_overlay_match() {
        let mut app = App::with_targets(fixture_targets());

        app.target_search = "enabled1".into();
        app.enter_detail();
        assert_eq!(app.overlay_search, "enabled1");
        assert_eq!(app.visible_overlays().len(), 1);

        let mut app = App::with_targets(fixture_targets());
        app.target_search = "com.acme.a".into();
        app.enter_detail();
        assert!(
            app.overlay_search.is_empty(),
            "target-name query must not hide toggleable overlays"
        );
        assert_eq!(app.visible_overlays().len(), 4);
    }

    #[test]
    fn search_bar_hit_tests_last_drawn_area() {
        use crate::ui::theme::Rect;

        let mut app = App::with_targets(fixture_targets());
        assert!(!app.search_bar_hit(5, 4), "no area drawn yet");

        app.search_bar_area = Some(Rect::new(0, 4, 80, 1));
        assert!(app.search_bar_hit(5, 4));
        assert!(app.search_bar_hit(79, 4));
        assert!(!app.search_bar_hit(80, 4));
        assert!(!app.search_bar_hit(5, 5));
    }

    #[test]
    fn target_search_resets_and_clamps_selection() {
        let mut app = App::with_targets(fixture_targets());
        app.selected_target = 1;

        app.target_search = "com.acme.a".into();
        app.refresh_order();
        assert_eq!(app.selected_target, 0, "clamped into the filtered list");
        assert_eq!(app.current_target_name(), Some("com.acme.a"));

        app.push_search_char('x');
        assert_eq!(app.selected_target, 0);
        assert!(app.visible_target_indices().is_empty());

        app.cancel_search();
        assert!(app.target_search.is_empty());
        assert!(!app.searching);
        assert_eq!(app.visible_target_indices().len(), 2);
    }

    #[test]
    fn search_input_editing() {
        let mut app = App::with_targets(fixture_targets());
        app.start_search();
        assert!(app.searching);

        app.push_search_char('a');
        app.push_search_char('b');
        assert_eq!(app.active_search_query(), "ab");

        app.pop_search_char();
        assert_eq!(app.active_search_query(), "a");

        app.clear_search_line();
        assert!(app.active_search_query().is_empty());

        app.push_search_char('z');
        app.confirm_search();
        assert!(!app.searching);
        assert_eq!(app.active_search_query(), "z");
    }

    #[test]
    fn overlay_search_filters_toggleable_rows() {
        let mut app = App::with_targets(fixture_targets());
        assert_eq!(app.visible_overlays().len(), 4);

        app.overlay_search = "enabled1".into();
        let visible = app.visible_overlays();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].name, "a.enabled1");

        app.overlay_search = "disabled".into();
        assert_eq!(app.visible_overlays().len(), 2);
        assert_eq!(
            app.visible_broken().len(),
            0,
            "broken never matches 'disabled'"
        );

        app.overlay_search = "broken".into();
        assert!(app.visible_overlays().is_empty());
        assert_eq!(app.visible_broken(), ["a.broken1"]);
    }

    #[test]
    fn wheel_confirms_only_when_matches_exist() {
        let mut app = App::with_targets(fixture_targets());
        app.start_search();
        assert!(app.search_has_matches(), "empty query matches everything");

        app.target_search = "zzz".into();
        assert!(!app.search_has_matches());

        app.screen = Screen::Detail;
        app.target_search.clear();
        app.overlay_search = "broken".into();
        assert!(
            app.search_has_matches(),
            "a broken-only hit still counts as a match"
        );

        app.overlay_search = "zzz".into();
        assert!(!app.search_has_matches());
    }

    #[test]
    fn about_scroll_jumps_to_bottom() {
        let mut app = App::empty();
        app.scroll_about_down(20);
        assert_eq!(app.about_scroll, 1, "single step moves one line");
        app.scroll_about_to_bottom(20);
        assert_eq!(app.about_scroll, 20, "G/End jumps straight to the bottom");
        app.scroll_about_to_top();
        assert_eq!(app.about_scroll, 0);
    }

    #[test]
    fn overlay_search_clamps_cursor() {
        let mut app = App::with_targets(fixture_targets());
        app.selected_overlay = 3;

        app.overlay_search = "a.enabled1".into();
        app.refresh_order();
        assert_eq!(app.selected_overlay, 0, "clamped into the filtered rows");
    }
}
