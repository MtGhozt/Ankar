//! Headless paint check for the sidebar, title bar, settings header, and settings pages.
//!
//! One frame, real `sidebar::draw` and `tab_bar::draw_tab_bar`, fake sessions.
//! Title bar and settings shapes stay inside the clip they were painted with (1 px).
//! Sidebar widgets and text galleys are measured against the sidebar panel rect,
//! not that clip (a clip hides anything drawn past the column). Galleys that share
//! a row must not overlap (1 px).

#[cfg(test)]
mod tests {
    use crate::i18n::Language;
    use crate::layout::{LayoutNode, SessionStatus, Tab, Workspace};
    use crate::sidebar::SidebarState;
    use crate::tab_bar::{draw_tab_bar, title_bar_tool_icon_boxes, BarRight, TAB_BAR_H};
    use crate::settings::{draw_settings_header, settings_content_panel, SettingsModal, SETTINGS_PANE_MIN_W};
    use crate::shell::ShellProfile;
    use crate::update::UpdateState;
    use egui::{Pos2, Rect, Vec2};
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::time::Instant;

    const TOL: f32 = 1.0;
    const SIDEBAR_WIDTHS: [f32; 3] = [200.0, 260.0, 320.0];
    const WINDOW_WIDTHS: [f32; 2] = [900.0, 1280.0];
    const SETTINGS_WINDOW_WIDTHS: [f32; 3] = [900.0, 1280.0, 1920.0];
    const SETTINGS_SECTIONS: [&str; 7] = [
        "general",
        "terminal",
        "sessions",
        "notifications",
        "keyboard",
        "files",
        "updates",
    ];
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
            needs_you: false,
            blocked_kind: crate::terminal::BlockedKind::Other,
            unseen: false,
            last_turn: None,
            activity: None,
            exit_code: None,
            status_changed_at: Instant::now(),
            prev_status: status,
            agent: None,
            resumed_session_id: None,
            session_title: None,
            detected: None,
            busy_child: false,
            zoomed_pane: None,
            pending_panes: std::collections::HashMap::new(),
            pane_launch: std::collections::HashMap::new(),
        }
    }

    fn workspace() -> Workspace {
        let (spawn_tx, spawn_rx) = std::sync::mpsc::channel();
        let mut t3 = tab(3, "shell", SessionStatus::Idle);
        t3.project_key = r"C:\Work\PlataformaJuegos".into();
        t3.cwd = Some(PathBuf::from(r"C:\Work\PlataformaJuegos"));
        Workspace {
            tabs: vec![
                tab(1, "opencode", SessionStatus::Waiting),
                tab(2, "cursor", SessionStatus::Active),
                t3,
            ],
            active_tab: 0,
            showing_home: false,
            next_id: 10,
            profiles: Vec::new(),
            pending_profiles: None,
            term_spawn: crate::config::TermSpawnOpts::from(&crate::config::Config::default()),
            dirty: false,
            skip_save_until_dirty: true,
            last_autosave: Instant::now(),
            new_tab_placement: crate::config::NewTabPlacement::AfterCurrent,
            spawn_tx,
            spawn_rx,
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
        let mut usage = crate::usage_limits::UsageLimits::new(std::sync::Arc::new(std::sync::Mutex::new(crate::stats::AnkarStatsStore::default())));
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
                        &mut show_menu,
                        &config,
                        &mut logos,
                        sidebar.show,
                        BarRight {
                            changes: None,
                            inbox_open: false,
                            inbox_unread: false,
                            inbox_needs: false,
                            updates: &mut updates,
                            usage: &mut usage,
                            running_usage: &[],
                            active_voice_agent: None,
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
                // Sidebar clips are often the widget itself, so they hide overflow.
                // Title bar and settings still use the clip they were painted with.
                let limit = if name == "sidebar" {
                    panel
                } else {
                    clipped.clip_rect.intersect(panel)
                };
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

    fn long_tab(id: u64, name: &str, project: &str, status: SessionStatus) -> Tab {
        let mut tab = tab(id, name, status);
        tab.project_key = project.into();
        tab.cwd = Some(PathBuf::from(project));
        tab
    }

    /// 3 project groups, 6 long titles, default 8 launchers, archived rows open.
    fn busy_sidebar() -> (Workspace, SidebarState) {
        let mut ws = workspace();
        ws.tabs = vec![
            long_tab(
                1,
                "opencode-session-with-a-very-long-title",
                r"C:\src\alpha-project",
                SessionStatus::Waiting,
            ),
            long_tab(
                2,
                "cursor-agent-editing-the-sidebar-layout",
                r"C:\src\alpha-project",
                SessionStatus::Active,
            ),
            long_tab(
                3,
                "shell-build-release-and-clippy-gate",
                r"C:\src\beta-project",
                SessionStatus::Idle,
            ),
            long_tab(
                4,
                "codex-review-the-feature-inventory",
                r"C:\src\beta-project",
                SessionStatus::Waiting,
            ),
            long_tab(
                5,
                "claude-refactor-layout-guard-measurement",
                r"C:\src\gamma-project",
                SessionStatus::Active,
            ),
            long_tab(
                6,
                "grok-inventory-origin-main-sidebar",
                r"C:\src\gamma-project",
                SessionStatus::Idle,
            ),
        ];
        ws.active_tab = 0;
        let mut sidebar = SidebarState::default();
        ws.tabs[0].pinned = true;
        sidebar.expanded_projects.push("alpha-project".into());
        sidebar.show_archived = true;
        sidebar.archived.push(crate::persist::ArchivedSession {
            name: "archived-opencode-session-long-name".into(),
            profile_id: "powershell".into(),
            cwd: Some(PathBuf::from(r"C:\src\alpha-project")),
            command: None,
            program: None,
            args: Vec::new(),
        });
        sidebar.archived.push(crate::persist::ArchivedSession {
            name: "archived-shell-from-last-week".into(),
            profile_id: "powershell".into(),
            cwd: Some(PathBuf::from(r"C:\src\beta-project")),
            command: None,
            program: None,
            args: Vec::new(),
        });
        (ws, sidebar)
    }

    /// Paint only the sidebar. Returns shapes, the panel rect, and accesskit nodes.
    fn paint_sidebar(sidebar_w: f32) -> (Vec<egui::epaint::ClippedShape>, Rect, Option<egui::accesskit::TreeUpdate>) {
        let ctx = egui::Context::default();
        crate::ui_theme::apply(&ctx);
        ctx.enable_accesskit();
        let window_w = 1280.0;
        let screen = Vec2::new(window_w, WINDOW_H);
        let side = Rect::from_min_size(
            egui::pos2(0.0, TAB_BAR_H),
            Vec2::new(sidebar_w, WINDOW_H - TAB_BAR_H),
        );
        let (mut ws, mut sidebar) = busy_sidebar();
        let mut config = crate::config::Config {
            language: Language::En,
            ..Default::default()
        };
        let mut files = crate::files::FileViewer::default();
        let mut logos = crate::logos::LogoAtlas::new(&ctx, Vec::new());
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            ui.scope_builder(
                egui::UiBuilder::new()
                    .id_salt("layout_guard_side_panel")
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
        });
        out.textures_delta.clear();
        (out.shapes, side, out.platform_output.accesskit_update.take())
    }

    fn sidebar_item(rect: Rect, side: Rect) -> bool {
        if !finite_box(rect) {
            return false;
        }
        // The root window and the main pane are wider than the column.
        if rect.width() > side.width() + 48.0 && rect.right() > side.right() + 48.0 {
            return false;
        }
        let c = rect.center();
        c.y >= side.top() - TOL
            && c.y <= side.bottom() + 48.0
            && c.x >= side.left() - 8.0
            && c.x <= side.right() + 160.0
    }

    fn galley_box(text: &egui::epaint::TextShape) -> Rect {
        text.galley.rect.translate(text.pos.to_vec2())
    }

    fn each_galley(shape: &egui::Shape, out: &mut Vec<(Rect, String)>) {
        match shape {
            egui::Shape::Vec(shapes) => {
                for child in shapes {
                    each_galley(child, out);
                }
            }
            egui::Shape::Text(text) if text.angle == 0.0 => {
                let rect = galley_box(text);
                if finite_box(rect) {
                    let raw = text.galley.text();
                    let shown: String = raw.chars().take(32).collect();
                    out.push((rect, shown));
                }
            }
            _ => {}
        }
    }

    fn sidebar_panel_overflow(sidebar_w: f32) -> Vec<String> {
        let (shapes, side, tree) = paint_sidebar(sidebar_w);
        let mut bad = Vec::new();
        // The column is the panel (flush to the window). The clip is the same rect,
        // so this pass compares widgets to the panel, not to a clip that hides overflow.
        let panel = side;
        if let Some(tree) = tree {
            for (_id, node) in &tree.nodes {
                if node.role() == egui::accesskit::Role::Window {
                    continue;
                }
                let Some(bounds) = node.bounds() else {
                    continue;
                };
                let rect = Rect::from_min_max(
                    egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
                    egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
                );
                if !sidebar_item(rect, side) || full_bleed(rect, side) {
                    continue;
                }
                let over = overflow_px(rect, panel);
                if over > TOL {
                    let label = node.label().unwrap_or("");
                    bad.push(format!(
                        "sidebar {sidebar_w:.0}: widget {label:?} sticks out {over:.1}px (rect {rect:?} panel {panel:?})"
                    ));
                }
            }
        }
        for clipped in &shapes {
            walk_shapes(&clipped.shape, &mut |shape, vis| {
                if !sidebar_item(vis, side) || full_bleed(vis, side) {
                    return;
                }
                let over = overflow_px(vis, panel);
                if over > TOL {
                    bad.push(format!(
                        "sidebar {sidebar_w:.0}: {} sticks out {over:.1}px (shape {vis:?} panel {panel:?})",
                        shape_label(shape)
                    ));
                }
            });
            let mut galleys = Vec::new();
            each_galley(&clipped.shape, &mut galleys);
            for (rect, text) in galleys {
                if !sidebar_item(rect, side) || full_bleed(rect, side) {
                    continue;
                }
                let over = overflow_px(rect, panel);
                if over > TOL {
                    bad.push(format!(
                        "sidebar {sidebar_w:.0}: galley {text:?} sticks out {over:.1}px (rect {rect:?} panel {panel:?})"
                    ));
                }
            }
        }
        bad
    }

    /// List rows are allocated across the whole column; their hit rect is not chrome.
    fn full_bleed(rect: Rect, side: Rect) -> bool {
        rect.width() >= side.width() - 4.0
    }

    #[test]
    fn sidebar_content_stays_inside_the_panel() {
        let widths = [220.0_f32, 280.0, 340.0];
        let mut bad = Vec::new();
        for &sidebar_w in &widths {
            bad.extend(sidebar_panel_overflow(sidebar_w));
        }
        assert!(
            bad.is_empty(),
            "sidebar panel guard ({}):\n{}",
            bad.len(),
            bad.into_iter().take(24).collect::<Vec<_>>().join("\n")
        );
    }

    fn settings_pane_rect(window_w: f32) -> Rect {
        Rect::from_min_size(
            egui::pos2(0.0, TAB_BAR_H),
            Vec2::new(window_w, WINDOW_H - TAB_BAR_H),
        )
    }

    fn paint_settings(window_w: f32, section: &str, language: Language) -> (Vec<egui::epaint::ClippedShape>, Rect, Option<egui::accesskit::TreeUpdate>) {
        let ctx = egui::Context::default();
        crate::ui_theme::apply(&ctx);
        ctx.enable_accesskit();
        let pane = settings_pane_rect(window_w);
        let content = settings_content_panel(pane);
        let mut settings = SettingsModal::default();
        settings.open_section(section);
        let mut config = crate::config::Config {
            language,
            ..Default::default()
        };
        let profiles = vec![ShellProfile::powershell(), ShellProfile::cmd()];
        let config_path = std::path::PathBuf::from(r"C:\Users\Matias\AppData\Roaming\ankar\config.toml");
        let mut updates = UpdateState::load();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(window_w, WINDOW_H))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            ui.scope_builder(
                egui::UiBuilder::new()
                    .id_salt(("layout_guard_settings", section))
                    .max_rect(pane),
                |ui| {
                    ui.set_clip_rect(pane);
                    let _ = settings.draw_pane(
                        ui,
                        pane,
                        &mut config,
                        &profiles,
                        &config_path,
                        true,
                        &mut updates,
                        true,
                    );
                },
            );
        });
        out.textures_delta.clear();
        (out.shapes, content, out.platform_output.accesskit_update.take())
    }

    fn in_settings_content(rect: Rect, content: Rect) -> bool {
        if !finite_box(rect) {
            return false;
        }
        let c = rect.center();
        c.x >= content.left() - TOL
            && c.x <= content.right() + TOL
            && c.y >= content.top() - TOL
            && c.y <= content.bottom() + TOL
    }

    fn content_full_bleed(rect: Rect, content: Rect) -> bool {
        rect.width() >= content.width() - 4.0
    }

    fn accesskit_rect(node: &egui::accesskit::Node) -> Option<Rect> {
        let bounds = node.bounds()?;
        Some(Rect::from_min_max(
            egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
            egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
        ))
    }

    fn row_rule_rights(shape: &egui::Shape, content: Rect, section: &str, out: &mut Vec<(f32, f32, f32)>) {
        match shape {
            egui::Shape::Vec(shapes) => {
                for child in shapes {
                    row_rule_rights(child, content, section, out);
                }
            }
            egui::Shape::LineSegment { points, stroke } if stroke.width >= 0.9 => {
                let a = points[0];
                let b = points[1];
                if (a.y - b.y).abs() > 0.5 {
                    return;
                }
                let left = a.x.min(b.x);
                let right = a.x.max(b.x);
                let y = a.y;
                let w = right - left;
                let full_row = w > content.width() * 0.55;
                let col_row =
                    section == "keyboard" && w > content.width() * 0.18 && w < content.width() * 0.52;
                if y > content.top() + 96.0
                    && left >= content.left() - TOL
                    && right <= content.right() + TOL + 1.0
                    && (full_row || col_row)
                {
                    out.push((right, left + w * 0.5, w));
                }
            }
            _ => {}
        }
    }

    fn cluster_right_edge(tag: &str, cluster: &[(f32, f32)]) -> Vec<String> {
        if cluster.is_empty() {
            return Vec::new();
        }
        let target = cluster
            .iter()
            .map(|(r, _)| *r)
            .fold(f32::NEG_INFINITY, f32::max);
        cluster
            .iter()
            .filter(|(r, _)| (target - r).abs() > TOL)
            .map(|(r, x)| {
                format!("{tag}: right control at x {x:.1} ends at {r:.1} (column edge {target:.1})")
            })
            .collect()
    }

    fn shared_right_edges(section: &str, content: Rect, rows: &[(f32, f32, f32)]) -> Vec<String> {
        if rows.is_empty() {
            return Vec::new();
        }
        if section == "keyboard" {
            let mid = content.center().x;
            let cols: Vec<(f32, f32)> = rows
                .iter()
                .filter(|(_, _, w)| *w < content.width() * 0.52)
                .map(|(r, x, _)| (*r, *x))
                .collect();
            let (left, right): (Vec<_>, Vec<_>) = cols.into_iter().partition(|(_, x)| *x < mid);
            let mut bad = cluster_right_edge("keyboard left", &left);
            bad.extend(cluster_right_edge("keyboard right", &right));
            bad
        } else {
            let pairs: Vec<(f32, f32)> = rows
                .iter()
                .filter(|(_, _, w)| *w > content.width() * 0.55)
                .map(|(r, x, _)| (*r, *x))
                .collect();
            cluster_right_edge(section, &pairs)
        }
    }

    fn settings_content_overflow(window_w: f32, section: &str, language: Language) -> Vec<String> {
        let (shapes, content, tree) = paint_settings(window_w, section, language);
        let panel = content;
        let mut bad = Vec::new();
        let mut row_rights: Vec<(f32, f32, f32)> = Vec::new();
        let tag = format!("{window_w:.0}x{WINDOW_H:.0} settings {section} {language:?}");
        if let Some(tree) = tree {
            for (_id, node) in &tree.nodes {
                if node.role() == egui::accesskit::Role::Window {
                    continue;
                }
                let Some(rect) = accesskit_rect(node) else {
                    continue;
                };
                if !in_settings_content(rect, content) || content_full_bleed(rect, content) {
                    continue;
                }
                // Scroll rows may straddle the panel bottom; AccessKit keeps the full rect.
                // Only flag horizontal (or top) overflow — bottom clip is intentional.
                let left = (panel.min.x - rect.min.x).max(0.0);
                let right = (rect.max.x - panel.max.x).max(0.0);
                let top = (panel.min.y - rect.min.y).max(0.0);
                let over = left.max(right).max(top);
                if over > TOL {
                    let label = node.label().unwrap_or("");
                    bad.push(format!(
                        "{tag}: widget {label:?} sticks out {over:.1}px (rect {rect:?} panel {panel:?})"
                    ));
                }
            }
        }
        for clipped in &shapes {
            let clip = clipped.clip_rect;
            row_rule_rights(&clipped.shape, content, section, &mut row_rights);
            walk_shapes(&clipped.shape, &mut |shape, vis| {
                let vis = vis.intersect(clip);
                if !finite_box(vis) {
                    return;
                }
                if !in_settings_content(vis, content) || content_full_bleed(vis, content) {
                    return;
                }
                // Bottom straddle is scroll clip; flag left/right/top only.
                let over = overflow_px(vis, panel);
                let bottom_only = (vis.max.y - panel.max.y).max(0.0) + 0.1 >= over;
                if over > TOL && !bottom_only {
                    bad.push(format!(
                        "{tag}: {} sticks out {over:.1}px (shape {vis:?} panel {panel:?})",
                        shape_label(shape)
                    ));
                }
            });
            let mut galleys = Vec::new();
            each_galley(&clipped.shape, &mut galleys);
            for (full, text) in galleys {
                let rect = full.intersect(clip);
                if full.max.x > clip.max.x + TOL && in_settings_content(rect, content) {
                    bad.push(format!("{tag}: galley {text:?} clipped {:.1}px at x {:.1}", full.max.x - clip.max.x, clip.max.x));
                }
                if !finite_box(rect) {
                    continue;
                }
                if !in_settings_content(rect, content) || content_full_bleed(rect, content) {
                    continue;
                }
                let over = overflow_px(rect, panel);
                let bottom_only = (rect.max.y - panel.max.y).max(0.0) + 0.1 >= over;
                if over > TOL && !bottom_only {
                    bad.push(format!(
                        "{tag}: galley {text:?} sticks out {over:.1}px (rect {rect:?} panel {panel:?})"
                    ));
                }
            }
        }
        bad.extend(shared_right_edges(section, content, &row_rights).into_iter().map(|line| {
            format!("{tag}: {line}")
        }));
        bad
    }

    #[test]
    fn settings_content_stays_inside_the_panel() {
        let mut bad = Vec::new();
        for &window_w in &SETTINGS_WINDOW_WIDTHS {
            for section in SETTINGS_SECTIONS {
                for language in [Language::En, Language::Es] {
                    bad.extend(settings_content_overflow(window_w, section, language));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "settings panel guard ({}):\n{}",
            bad.len(),
            bad.into_iter().take(24).collect::<Vec<_>>().join("\n")
        );
    }
}
