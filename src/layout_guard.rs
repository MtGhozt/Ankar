//! Headless paint check for the sidebar, title bar, and settings header.
//!
//! One frame, real `sidebar::draw` and `tab_bar::draw_tab_bar`, fake sessions.
//! Every shape's visual rect must stay inside the panel clip it was painted with
//! (1 px). Text galleys that share a row must not overlap (1 px).

#[cfg(test)]
mod tests {
    use crate::i18n::Language;
    use crate::layout::{LayoutNode, SessionStatus, Tab, Workspace};
    use crate::sidebar::SidebarState;
    use crate::tab_bar::{draw_tab_bar, title_bar_tool_icon_boxes, BarRight, TAB_BAR_H};
    use crate::settings::draw_settings_header;
    use crate::settings::SETTINGS_PANE_MIN_W;
    use crate::update::UpdateState;
    use egui::{Pos2, Rect, Vec2};
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::time::Instant;

    const TOL: f32 = 1.0;
    const SIDEBAR_WIDTHS: [f32; 3] = [200.0, 260.0, 320.0];
    const WINDOW_WIDTHS: [f32; 2] = [900.0, 1280.0];
    const WINDOW_H: f32 = 720.0;

    fn tab(id: u64, name: &str, status: SessionStatus) -> Tab {
        Tab {
            id,
            title: name.into(),
            custom_title: None,
            profile_id: "powershell".into(),
            cwd: Some(PathBuf::from(r"C:\Users\Matias")),
            layout: LayoutNode::Leaf(id + 100),
            sessions: HashMap::new(),
            focused_pane: id + 100,
            command: None,
            program: None,
            args: Vec::new(),
            session_name: name.into(),
            pinned: false,
            project_key: r"C:\Users\Matias".into(),
            status,
            activity: None,
            exit_code: None,
            status_changed_at: Instant::now(),
            detected: None,
            busy_child: false,
            zoomed_pane: None,
        }
    }

    fn workspace() -> Workspace {
        Workspace {
            tabs: vec![
                tab(1, "opencode", SessionStatus::Waiting),
                tab(2, "cursor", SessionStatus::Active),
                tab(3, "shell", SessionStatus::Idle),
            ],
            active_tab: 0,
            showing_home: false,
            next_id: 10,
            profiles: Vec::new(),
            scrollback_lines: 100,
            dirty: false,
            skip_save_until_dirty: true,
            last_autosave: Instant::now(),
        }
    }

    const SETTINGS_HEADER_H: f32 = 96.0;

    /// Paint chrome and the settings header. Returns clipped shapes plus panel rects.
    fn paint(
        sidebar_w: f32,
        window_w: f32,
    ) -> (Vec<egui::epaint::ClippedShape>, Rect, Rect, Rect) {
        let ctx = egui::Context::default();
        crate::ui_theme::apply(&ctx);
        let screen = Vec2::new(window_w, WINDOW_H);
        let bar = Rect::from_min_size(Pos2::ZERO, Vec2::new(window_w, TAB_BAR_H));
        let side = Rect::from_min_size(
            egui::pos2(0.0, TAB_BAR_H),
            Vec2::new(sidebar_w, WINDOW_H - TAB_BAR_H),
        );
        let settings = Rect::from_min_size(
            egui::pos2((window_w - SETTINGS_PANE_MIN_W).max(0.0), TAB_BAR_H),
            Vec2::new(SETTINGS_PANE_MIN_W, SETTINGS_HEADER_H),
        );
        let mut ws = workspace();
        let mut config = crate::config::Config {
            language: Language::En,
            ..Default::default()
        };
        let mut sidebar = SidebarState::default();
        let mut files = crate::files::FileViewer::default();
        let mut logos = crate::logos::LogoAtlas::new(&ctx, Vec::new());
        let mut updates = UpdateState::load();
        let mut show_menu = false;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            ui.scope_builder(
                egui::UiBuilder::new()
                    .id_salt("layout_guard_bar")
                    .max_rect(bar),
                |ui| {
                    ui.set_clip_rect(bar);
                    let _ = draw_tab_bar(
                        ui,
                        &mut ws,
                        &mut sidebar,
                        &mut show_menu,
                        &config,
                        &mut logos,
                        BarRight {
                            changes: None,
                            inbox_open: false,
                            inbox_needs: false,
                            updates: &mut updates,
                        },
                    );
                },
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .id_salt("layout_guard_side")
                    .max_rect(side),
                |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_clip_rect(side);
                    crate::sidebar::draw(
                        ui,
                        &mut ws,
                        &mut config,
                        &mut sidebar,
                        &mut files,
                        &mut logos,
                        false,
                    );
                },
            );
            ui.scope_builder(
                egui::UiBuilder::new()
                    .id_salt("layout_guard_settings")
                    .max_rect(settings),
                |ui| {
                    ui.set_clip_rect(settings);
                    let _ = draw_settings_header(ui, settings.width(), Language::En);
                },
            );
        });
        out.textures_delta.clear();
        (out.shapes, side, bar, settings)
    }

    fn overflow_px(inner: Rect, outer: Rect) -> f32 {
        let left = (outer.min.x - inner.min.x).max(0.0);
        let top = (outer.min.y - inner.min.y).max(0.0);
        let right = (inner.max.x - outer.max.x).max(0.0);
        let bottom = (inner.max.y - outer.max.y).max(0.0);
        left.max(top).max(right).max(bottom)
    }

    fn finite_box(rect: Rect) -> bool {
        rect.is_finite() && rect.width() > 0.0 && rect.height() > 0.0
    }

    fn panel_for(clip: Rect, side: Rect, bar: Rect, settings: Rect) -> Option<(&'static str, Rect)> {
        let c = clip.center();
        if side.contains(c) {
            Some(("sidebar", side))
        } else if bar.contains(c) {
            Some(("title bar", bar))
        } else if settings.contains(c) {
            Some(("settings header", settings))
        } else {
            None
        }
    }

    fn shape_label(shape: &egui::Shape) -> String {
        match shape {
            egui::Shape::Text(text) => {
                let raw = text.galley.text();
                let shown: String = raw.chars().take(24).collect();
                format!("text {shown:?}")
            }
            egui::Shape::Circle(_) => "circle".into(),
            egui::Shape::Rect(_) => "rect".into(),
            egui::Shape::LineSegment { .. } => "line".into(),
            other => format!("{other:?}").chars().take(32).collect(),
        }
    }

    fn walk_shapes(shape: &egui::Shape, each: &mut dyn FnMut(&egui::Shape, Rect)) {
        match shape {
            egui::Shape::Vec(shapes) => {
                for child in shapes {
                    walk_shapes(child, each);
                }
            }
            egui::Shape::Noop => {}
            other => {
                let vis = other.visual_bounding_rect();
                if finite_box(vis) {
                    each(other, vis);
                }
            }
        }
    }

    fn galley_rows(shape: &egui::Shape, out: &mut Vec<(Rect, String)>) {
        match shape {
            egui::Shape::Vec(shapes) => {
                for child in shapes {
                    galley_rows(child, out);
                }
            }
            egui::Shape::Text(text) if text.angle == 0.0 => {
                let rect = text.galley.rect.translate(text.pos.to_vec2());
                if finite_box(rect) {
                    let raw = text.galley.text();
                    let shown: String = raw.chars().take(24).collect();
                    out.push((rect, shown));
                }
            }
            _ => {}
        }
    }

    fn check(sidebar_w: f32, window_w: f32) -> Vec<String> {
        let (shapes, side, bar, settings) = paint(sidebar_w, window_w);
        let mut bad = Vec::new();
        let mut galleys = Vec::new();
        let icon_boxes = title_bar_tool_icon_boxes(bar);
        for clipped in &shapes {
            if let Some((name, panel)) = panel_for(clipped.clip_rect, side, bar, settings) {
                let limit = clipped.clip_rect.intersect(panel);
                walk_shapes(&clipped.shape, &mut |shape, vis| {
                    let over = overflow_px(vis, limit);
                    if over > TOL {
                        bad.push(format!(
                            "{window_w:.0}x{WINDOW_H:.0} sidebar {sidebar_w:.0}: {name} {} sticks out {over:.1}px (shape {vis:?} limit {limit:?})",
                            shape_label(shape)
                        ));
                    }
                    if name == "title bar" {
                        let c = vis.center();
                        for (i, box_rect) in icon_boxes.iter().enumerate() {
                            if box_rect.contains(c) {
                                let icon_over = overflow_px(vis, *box_rect);
                                if icon_over > TOL {
                                    bad.push(format!(
                                        "{window_w:.0}x{WINDOW_H:.0} sidebar {sidebar_w:.0}: title bar icon {i} sticks out {icon_over:.1}px (shape {vis:?} box {box_rect:?})"
                                    ));
                                }
                            }
                        }
                    }
                });
            }
            galley_rows(&clipped.shape, &mut galleys);
        }
        for i in 0..galleys.len() {
            for j in (i + 1)..galleys.len() {
                let (a, a_text) = &galleys[i];
                let (b, b_text) = &galleys[j];
                let hit = a.intersect(*b);
                if hit.width() > TOL && hit.height() > TOL {
                    bad.push(format!(
                        "{window_w:.0}x{WINDOW_H:.0} sidebar {sidebar_w:.0}: galleys {a_text:?} and {b_text:?} overlap {}x{} px",
                        hit.width() as i32,
                        hit.height() as i32
                    ));
                }
            }
        }
        bad
    }

    #[test]
    fn sidebar_and_title_bar_stay_inside_their_panels() {
        let mut bad = Vec::new();
        for &sidebar_w in &SIDEBAR_WIDTHS {
            for &window_w in &WINDOW_WIDTHS {
                bad.extend(check(sidebar_w, window_w));
            }
        }
        assert!(
            bad.is_empty(),
            "layout guard ({}):\n{}",
            bad.len(),
            bad.into_iter().take(24).collect::<Vec<_>>().join("\n")
        );
    }
}
