//! Built-in Home surface. Not a workspace tab, so it is never saved or spawned.
//! Painting this does not start a ConPTY. A PTY starts only when the prompt submits.

use crate::config::Config;
use crate::dotmatrix;
use crate::i18n::{fill, t, Key, Language};
use crate::layout::Workspace;
use crate::logos::LogoAtlas;
use crate::sidebar::SidebarState;
use crate::sysinfo::Snapshot;
use crate::ui_theme::{self, Icon};
use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Sense, Stroke, Ui, Vec2};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// Key/value rows. Battery is omitted when the machine has none.
/// `None` (first read still running) yields "—" for every value.
#[cfg_attr(not(test), allow(dead_code))]
pub fn info_rows(snap: Option<&Snapshot>) -> Vec<(&'static str, String)> {
    let text = |get: fn(&Snapshot) -> &str| snap.map(get).unwrap_or("—").to_string();
    let mut rows = vec![
        ("OS", text(|s| &s.os)),
        ("Kernel", text(|s| &s.kernel_arch)),
        ("Uptime", text(|s| &s.uptime)),
        ("Shell", text(|s| &s.shell)),
        ("Display", text(|s| &s.display)),
        ("CPU", text(|s| &s.cpu)),
        ("GPU", text(|s| &s.gpu)),
        ("Memory", text(|s| &s.memory)),
        ("Disk", text(|s| &s.disk)),
    ];
    if let Some(battery) = snap.and_then(|s| s.battery.clone()) {
        rows.push(("Battery", battery));
    }
    rows.push(("Locale", text(|s| &s.locale)));
    let terminal = snap
        .map(|s| format!("Ankar {}", s.version))
        .unwrap_or_else(|| "—".into());
    rows.push(("Terminal", terminal));
    rows
}

fn command_bytes(line: &str) -> Option<Vec<u8>> {
    if line.trim().is_empty() {
        None
    } else {
        let mut bytes = line.as_bytes().to_vec();
        bytes.push(b'\r');
        Some(bytes)
    }
}

#[derive(Clone)]
struct ProjectCard {
    name: String,
    subline: String,
    needs: bool,
    /// `Some` focuses that session. `None` focuses the project group.
    tab_id: Option<u64>,
    group: String,
}

pub fn draw(
    ui: &mut egui::Ui,
    workspace: &mut Workspace,
    config: &mut Config,
    sidebar: &mut SidebarState,
    logos: &mut LogoAtlas,
    pause_prompt_focus: bool,
) {
    ui.painter()
        .rect_filled(ui.max_rect(), CornerRadius::ZERO, ui_theme::BG);

    let (hour, minute, second, ms) = local_hms();
    let delay = Duration::from_millis(u64::from(1000_u32.saturating_sub(ms).max(1)));
    if ui.input(|i| i.focused) {
        ui.ctx().request_repaint_after(delay);
    }

    let snap = crate::sysinfo::snapshot();
    let host = snap
        .as_ref()
        .map(|s| s.user_host.clone())
        .unwrap_or_else(|| "—".into());
    let prompt_host = prompt_label(&host);

    let full = ui.max_rect();
    let content = egui::Rect::from_min_max(
        full.min + Vec2::splat(24.0),
        full.max - Vec2::new(24.0, 16.0),
    );
    let mut page = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(content)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );

    egui::ScrollArea::vertical()
        .id_salt("home_scroll")
        .auto_shrink([false, false])
        .show(&mut page, |ui| {
            ui.spacing_mut().item_spacing.y = 20.0;
            paint_hero(ui, config.language, hour, minute, second, content.width());
            prompt_row(ui, workspace, &prompt_host, pause_prompt_focus);
            let (pinned, recent) = home_sections(workspace, config, Instant::now());
            section_header(ui, &t(config.language, Key::Pinned).to_uppercase());
            card_grid(ui, workspace, config, sidebar, &pinned, true, content.width());
            section_header(ui, &t(config.language, Key::HomeRecent).to_uppercase());
            card_grid(ui, workspace, config, sidebar, &recent, false, content.width());
            ui.add_space(8.0);
            launcher_grid(ui, workspace, config, logos, content.width());
        });
}

fn local_hms() -> (u32, u32, u32, u32) {
    #[cfg(windows)]
    {
        use std::mem::MaybeUninit;
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        unsafe {
            let mut st = MaybeUninit::<SYSTEMTIME>::uninit();
            GetLocalTime(st.as_mut_ptr());
            let st = st.assume_init();
            (
                st.wHour as u32,
                st.wMinute as u32,
                st.wSecond as u32,
                st.wMilliseconds as u32,
            )
        }
    }
    #[cfg(not(windows))]
    {
        (0, 0, 0, 0)
    }
}

fn windows_user_upper() -> String {
    std::env::var("USERNAME")
        .unwrap_or_else(|_| String::from("USER"))
        .to_ascii_uppercase()
}

fn greeting_key(hour: u32) -> Key {
    match hour {
        0..=11 => Key::HomeGoodMorning,
        12..=16 => Key::HomeGoodAfternoon,
        _ => Key::HomeGoodEvening,
    }
}

fn prompt_label(user_host: &str) -> String {
    let tilde = user_host.find('@').map_or(user_host, |i| &user_host[..i]);
    let machine = user_host
        .split_once('@')
        .map(|(_, h)| h)
        .unwrap_or("localhost");
    format!("{tilde}@{machine} ~")
}

fn paint_hero(ui: &mut Ui, lang: Language, hour: u32, minute: u32, second: u32, content_w: f32) {
    let dot_px = (content_w * 0.052).clamp(3.5, 6.5);
    let greet_px = (dot_px * 0.38).clamp(2.0, 3.0);
    let clock = format!("{hour:02}:{minute:02}");
    let name = windows_user_upper();
    let greeting = fill(lang, greeting_key(hour), "{name}", &name);
    let greet_ascii = greeting
        .chars()
        .all(|c| c.is_ascii() && (c.is_ascii_uppercase() || c.is_ascii_digit() || " ,.-+'!?".contains(c)));

    let row = ui.available_rect_before_wrap();
    let greet_h = if greet_ascii {
        dotmatrix::measure(&greeting, greet_px).y
    } else {
        ui_theme::SIZE_UI + 2.0
    };
    let hero_h = dotmatrix::measure(&clock, dot_px).y + greet_h + 12.0;
    let ring_r = (hero_h * 0.55).clamp(48.0, 88.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(row.width(), hero_h.max(ring_r * 2.0)), Sense::hover());
    let painter = ui.painter();

    let x = rect.left();
    let mut y = rect.top();
    dotmatrix::paint(painter, egui::pos2(x, y), &clock, dot_px, ui_theme::TEXT);
    y += dotmatrix::measure(&clock, dot_px).y + 8.0;
    if greet_ascii {
        dotmatrix::paint(painter, egui::pos2(x, y), &greeting, greet_px, ui_theme::TEXT_MUTED);
    } else {
        painter.text(
            egui::pos2(x, y),
            Align2::LEFT_TOP,
            &greeting,
            FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional),
            ui_theme::TEXT_MUTED,
        );
    }

    let center = egui::pos2(rect.right() - ring_r - 8.0, rect.center().y);
    ui_theme::paint_tick_ring(
        painter,
        center,
        ring_r,
        minute,
        ui_theme::TEXT_FAINT,
        ui_theme::TEXT_FAINT,
    );
    paint_clock_second_hand(painter, center, ring_r, second);
}

fn paint_clock_second_hand(painter: &egui::Painter, center: egui::Pos2, radius: f32, second: u32) {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let angle = TAU * second as f32 / 60.0 - FRAC_PI_2;
    let (sin, cos) = angle.sin_cos();
    let tip = center + egui::vec2(cos * radius, sin * radius);
    painter.line_segment([center, tip], Stroke::new(1.5, ui_theme::TEXT));
    painter.circle_filled(center, 2.0, ui_theme::TEXT);
}

fn section_header(ui: &mut Ui, title: &str) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::hover());
    let painter = ui.painter();
    painter.text(
        rect.left_top() + Vec2::new(0.0, 1.0),
        Align2::LEFT_TOP,
        title,
        FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional),
        ui_theme::TEXT_MUTED,
    );
    let y = rect.bottom() - 2.0;
    ui_theme::paint_dotted_divider(painter, y, rect.left()..rect.right(), ui_theme::TEXT_FAINT);
    ui.add_space(10.0);
}

use crate::sidebar::{prefer_group_label, project_group_id, project_group_key, same_project_group};

#[derive(Clone)]
struct ProjAgg {
    label: String,
    repo_path: Option<String>,
    sessions: usize,
    needs_you: bool,
    newest: Instant,
}

/// Project or session card line. A missing branch is the session's age, not "—".
pub(crate) fn card_subtitle(
    branch: Option<&str>,
    sessions: usize,
    age: Duration,
    lang: Language,
) -> String {
    if sessions == 0 {
        return t(lang, Key::Idle).to_ascii_lowercase();
    }
    let head = branch
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "—")
        .map(str::to_string)
        .unwrap_or_else(|| relative_age(age));
    format!("{head} · {}", session_count(sessions, lang))
}

fn relative_age(age: Duration) -> String {
    let secs = age.as_secs();
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h", secs / 3600)
    } else {
        format!("{}d", secs / 86_400)
    }
}

fn session_count(n: usize, lang: Language) -> String {
    match (n, lang) {
        (1, Language::En) => "1 session".into(),
        (1, Language::Es) => "1 sesión".into(),
        (_, other) => fill(other, Key::HomeSessions, "{count}", &n.to_string()),
    }
}

fn home_sections(
    workspace: &Workspace,
    config: &Config,
    now: Instant,
) -> (Vec<ProjectCard>, Vec<ProjectCard>) {
    let lang = config.language;
    let mut by_name: BTreeMap<String, ProjAgg> = BTreeMap::new();
    for tab in &workspace.tabs {
        if tab.pinned {
            continue;
        }
        let label = project_group_key(&tab.project_key);
        let id = project_group_id(&label);
        let e = by_name.entry(id).or_insert_with(|| ProjAgg {
            label: label.clone(),
            repo_path: None,
            sessions: 0,
            needs_you: false,
            newest: tab.status_changed_at,
        });
        prefer_group_label(&mut e.label, &label);
        e.sessions += 1;
        if tab.needs_you_now() {
            e.needs_you = true;
        }
        if tab.status_changed_at > e.newest {
            e.newest = tab.status_changed_at;
        }
        if e.repo_path.is_none() && tab.project_key != "(no project)" {
            e.repo_path = Some(tab.project_key.clone());
        }
    }

    let branch_of = |path: Option<&str>| {
        path.and_then(|p| crate::gitinfo::branch(Path::new(p)))
    };

    let mut pinned = Vec::new();
    for tab in &workspace.tabs {
        if !tab.pinned {
            continue;
        }
        let group = project_group_key(&tab.project_key);
        let repo = (tab.project_key != "(no project)").then(|| tab.project_key.clone());
        pinned.push(ProjectCard {
            name: tab.shown_name().to_string(),
            subline: card_subtitle(
                branch_of(repo.as_deref()).as_deref(),
                1,
                now.saturating_duration_since(tab.status_changed_at),
                lang,
            ),
            needs: tab.needs_you_now(),
            tab_id: Some(tab.id),
            group,
        });
    }
    for name in &config.pinned_projects {
        let agg = by_name.get(&project_group_id(name));
        let sessions = agg.map(|a| a.sessions).unwrap_or(0);
        // Pinned sessions were left out of `by_name`. Count them too.
        let pinned_here = workspace.tabs.iter().filter(|t| {
            t.pinned && same_project_group(&project_group_key(&t.project_key), name)
        }).count();
        let sessions = sessions + pinned_here;
        let needs_you = agg.is_some_and(|a| a.needs_you)
            || workspace.tabs.iter().any(|t| {
                t.pinned && t.needs_you_now() && same_project_group(&project_group_key(&t.project_key), name)
            });
        let age = workspace
            .tabs
            .iter()
            .filter(|t| same_project_group(&project_group_key(&t.project_key), name))
            .map(|t| t.status_changed_at)
            .max()
            .map(|at| now.saturating_duration_since(at))
            .unwrap_or(Duration::ZERO);
        let repo = agg.and_then(|a| a.repo_path.clone()).or_else(|| {
            workspace.tabs.iter().find_map(|t| {
                (same_project_group(&project_group_key(&t.project_key), name)
                    && t.project_key != "(no project)")
                    .then(|| t.project_key.clone())
            })
        });
        pinned.push(ProjectCard {
            name: name.clone(),
            subline: card_subtitle(branch_of(repo.as_deref()).as_deref(), sessions, age, lang),
            needs: needs_you,
            tab_id: None,
            group: name.clone(),
        });
    }

    let mut recent_tabs: Vec<_> = workspace.tabs.iter().filter(|t| !t.pinned).collect();
    recent_tabs.sort_by_key(|t| std::cmp::Reverse(t.status_changed_at));
    let mut recent = Vec::new();
    let mut seen_groups = std::collections::HashSet::new();
    for tab in recent_tabs {
        let group = project_group_key(&tab.project_key);
        if !seen_groups.insert(project_group_id(&group)) {
            continue;
        }
        let repo = (tab.project_key != "(no project)").then(|| tab.project_key.clone());
        recent.push(ProjectCard {
            name: tab.shown_name().to_string(),
            subline: card_subtitle(
                branch_of(repo.as_deref()).as_deref(),
                1,
                now.saturating_duration_since(tab.status_changed_at),
                lang,
            ),
            needs: false,
            tab_id: Some(tab.id),
            group,
        });
    }
    let mut projects: Vec<_> = by_name
        .iter()
        .filter(|(id, _)| !config.pinned_projects.iter().any(|p| same_project_group(p, id)))
        .collect();
    projects.sort_by_key(|(_, agg)| std::cmp::Reverse(agg.newest));
    for (id, agg) in projects {
        if seen_groups.contains(id.as_str()) {
            continue;
        }
        recent.push(ProjectCard {
            name: agg.label.clone(),
            subline: card_subtitle(
                branch_of(agg.repo_path.as_deref()).as_deref(),
                agg.sessions,
                now.saturating_duration_since(agg.newest),
                lang,
            ),
            needs: false,
            tab_id: None,
            group: agg.label.clone(),
        });
    }
    (pinned, recent)
}

fn card_grid(
    ui: &mut Ui,
    workspace: &mut Workspace,
    config: &mut Config,
    sidebar: &mut SidebarState,
    cards: &[ProjectCard],
    pinned_section: bool,
    content_w: f32,
) {
    if cards.is_empty() {
        ui.add_space(4.0);
        return;
    }
    let min_w = if pinned_section { 148.0 } else { 200.0 };
    let gap = 10.0;
    let cols = ((content_w + gap) / (min_w + gap)).floor().max(1.0) as usize;
    let card_w = ((content_w - gap * (cols.saturating_sub(1)) as f32) / cols as f32)
        .max(min_w)
        .min(content_w);

    let mut i = 0;
    while i < cards.len() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for _ in 0..cols {
                if i >= cards.len() {
                    break;
                }
                let tab_id = cards[i].tab_id;
                let group = cards[i].group.clone();
                let resp = project_card(ui, &cards[i], pinned_section, card_w);
                let tab_index = tab_id
                    .and_then(|id| workspace.tabs.iter().position(|t| t.id == id))
                    .or_else(|| {
                        workspace
                            .tabs
                            .iter()
                            .position(|t| same_project_group(&project_group_key(&t.project_key), &group))
                    });
                let tab_pinned = tab_index
                    .and_then(|idx| workspace.tabs.get(idx))
                    .is_some_and(|t| t.pinned);
                if let Some(idx) = tab_index {
                    if let Some(action) = crate::sidebar::open_session_menu(&resp, tab_pinned, config.language) {
                        let ctx = ui.ctx().clone();
                        crate::sidebar::run_session_menu(
                            &ctx,
                            workspace,
                            config,
                            sidebar,
                            idx,
                            action,
                            true,
                        );
                        i += 1;
                        continue;
                    }
                }
                if resp.clicked() {
                    focus_home_card(workspace, tab_id, &group);
                }
                i += 1;
            }
        });
    }
    ui.add_space(4.0);
}

fn project_card(ui: &mut Ui, card: &ProjectCard, pinned: bool, width: f32) -> egui::Response {
    let h = 68.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
    let resp = ui.interact(
        rect,
        egui::Id::unique(("home_card", card.tab_id, &card.group)),
        Sense::click(),
    );
    let painter = ui.painter();
    let fill = if resp.hovered() {
        ui_theme::SURFACE_2
    } else {
        ui_theme::BG
    };
    painter.rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_CARD), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(ui_theme::RADIUS_CARD),
        Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
        egui::StrokeKind::Inside,
    );
    let pad = 14.0;
    let mut name_x = rect.left() + pad;
    if pinned && card.needs {
        let dot = egui::pos2(name_x + 3.0, rect.top() + pad + 6.0);
        painter.circle_filled(dot, 3.5, ui_theme::NEEDS);
        name_x += 12.0;
    }
    let name_font = FontId::new(ui_theme::SIZE_UI, FontFamily::Proportional);
    let name_max_w = (rect.right() - pad - name_x).max(0.0);
    let shown_name = crate::sidebar::ellipsize(ui, &card.name, name_font.clone(), name_max_w);
    let sub_font = FontId::new(ui_theme::SIZE_UI_SMALL, FontFamily::Proportional);
    let sub_max_w = (rect.right() - pad - (rect.left() + pad)).max(0.0);
    let shown_sub = crate::sidebar::ellipsize(ui, &card.subline, sub_font.clone(), sub_max_w);
    let painter = ui.painter();
    painter.text(
        egui::pos2(name_x, rect.top() + pad),
        Align2::LEFT_TOP,
        &shown_name,
        name_font,
        ui_theme::TEXT,
    );
    painter.text(
        egui::pos2(rect.left() + pad, rect.top() + pad + 22.0),
        Align2::LEFT_TOP,
        &shown_sub,
        sub_font,
        ui_theme::TEXT_MUTED,
    );
    resp
}

fn focus_home_card(workspace: &mut Workspace, tab_id: Option<u64>, group: &str) {
    if let Some(id) = tab_id {
        if let Some(i) = workspace.tabs.iter().position(|t| t.id == id) {
            workspace.active_tab = i;
            workspace.showing_home = false;
            return;
        }
    }
    focus_project(workspace, group);
}

fn focus_project(workspace: &mut Workspace, group: &str) {
    if let Some(i) = workspace
        .tabs
        .iter()
        .position(|t| same_project_group(&project_group_key(&t.project_key), group))
    {
        workspace.active_tab = i;
        workspace.showing_home = false;
    }
}

fn prompt_row(
    ui: &mut Ui,
    workspace: &mut Workspace,
    prompt_host: &str,
    pause_prompt_focus: bool,
) {
    let width = ui.available_width();
    let row_h = 40.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, row_h), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CornerRadius::same(ui_theme::RADIUS_INPUT),
        ui_theme::BG,
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(ui_theme::RADIUS_INPUT),
        Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
        egui::StrokeKind::Inside,
    );
    painter.text(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        prompt_host,
        FontId::new(ui_theme::SIZE_UI, FontFamily::Monospace),
        ui_theme::TEXT_MUTED,
    );
    painter.text(
        egui::pos2(rect.right() - 14.0, rect.center().y),
        Align2::RIGHT_CENTER,
        "Ctrl+Shift+K",
        FontId::new(ui_theme::SIZE_KBD, FontFamily::Proportional),
        ui_theme::TEXT_FAINT,
    );

    let id = ui.make_persistent_id("home_prompt");
    let mut line = ui.data(|d| d.get_temp::<String>(id).unwrap_or_default());
    let edit_w = (rect.width() - 28.0 - 90.0).max(80.0);
    let font = FontId::new(ui_theme::SIZE_UI, FontFamily::Monospace);
    let mut child = ui.new_child(
        egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
            egui::pos2(rect.left() + 14.0 + prompt_host_width(ui, prompt_host), rect.center().y - 10.0),
            Vec2::new(edit_w, 20.0),
        )),
    );
    let resp = child.add(
        egui::TextEdit::singleline(&mut line)
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::symmetric(0, 0))
            .font(font)
            .text_color(ui_theme::TEXT),
    );
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.is_none());
    if resp.lost_focus() && enter {
        let bytes = command_bytes(&line);
        if launch(ui, workspace, bytes) {
            line.clear();
        }
    } else if !pause_prompt_focus && !resp.has_focus() && !ui.ctx().text_edit_focused() {
        resp.request_focus();
    }
    ui.data_mut(|d| d.insert_temp(id, line));
}

fn prompt_host_width(ui: &Ui, prompt_host: &str) -> f32 {
    let font = FontId::new(ui_theme::SIZE_UI, FontFamily::Monospace);
    ui.fonts_mut(|f| f.layout_no_wrap(prompt_host.to_owned(), font, ui_theme::TEXT_MUTED).size().x)
        + 6.0
}

fn launcher_grid(
    ui: &mut Ui,
    workspace: &mut Workspace,
    config: &Config,
    logos: &mut LogoAtlas,
    content_w: f32,
) {
    let launchers = crate::launchers::enabled_launchers(config);
    if launchers.is_empty() {
        return;
    }
    let cwd = workspace.active_tab().and_then(|t| t.cwd.clone());
    let min_w = 140.0;
    let gap = 8.0;
    let cols = ((content_w + gap) / (min_w + gap)).floor().max(1.0) as usize;
    let cell_w = ((content_w - gap * (cols.saturating_sub(1)) as f32) / cols as f32).max(min_w);
    let row_gap = 8.0;

    let mut i = 0;
    while i < launchers.len() {
        if i > 0 {
            ui.add_space(row_gap);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for _ in 0..cols {
                if i >= launchers.len() {
                    break;
                }
                let launcher = launchers[i];
                let label = launcher.name.clone();
                let resp = launcher_cell(ui, logos, launcher, cell_w);
                if resp.clicked() {
                    let installed = logos.is_installed(&launcher.command);
                    if installed || logos.recheck(&launcher.command) {
                        let _ = crate::launchers::run_launcher(ui.ctx(), workspace, launcher, cwd.clone());
                    } else {
                        let ps = crate::shell::ShellProfile::powershell();
                        let cmd_line = if launcher.args.is_empty() {
                            launcher.command.clone()
                        } else {
                            format!("{} {}", launcher.command, launcher.args.join(" "))
                        };
                        let cmd_quoted =
                            crate::shell::ShellKind::quote_powershell_literal(&cmd_line);
                        let script = format!(
                            "Write-Host '{name} is not installed.' -ForegroundColor Yellow; Write-Host ('Command: ' + {cmd_quoted}) -ForegroundColor Cyan",
                            name = launcher.name.replace('\'', "''"),
                        );
                        let args = vec!["-NoLogo".into(), "-NoExit".into(), "-Command".into(), script];
                        let _ = workspace.open_command_tab(
                            ui.ctx(),
                            &fill(config.language, Key::MissingName, "{name}", &label),
                            &ps.program,
                            &args,
                            cwd.clone(),
                        );
                    }
                }
                i += 1;
            }
        });
    }
}

fn launcher_cell(
    ui: &mut Ui,
    logos: &mut LogoAtlas,
    launcher: &crate::config::Launcher,
    width: f32,
) -> egui::Response {
    const LOGO_PX: f32 = 22.0;
    const LABEL_PX: f32 = 14.0;
    const GAP: f32 = 8.0;

    let tex = logos.get(ui.ctx(), launcher.logo_key(), LOGO_PX);
    let installed = logos.is_installed(&launcher.command);
    let text = launcher.name.as_str();
    let h = 40.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, h), Sense::click());
    let fill = if resp.hovered() {
        ui_theme::SURFACE_2
    } else {
        ui_theme::BG
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(ui_theme::RADIUS_PILL), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(ui_theme::RADIUS_PILL),
        Stroke::new(ui_theme::STROKE, ui_theme::BORDER),
        egui::StrokeKind::Inside,
    );
    let label_font = FontId::new(LABEL_PX, FontFamily::Proportional);
    let text_w = ui
        .fonts_mut(|f| f.layout_no_wrap(text.to_owned(), label_font.clone(), ui_theme::TEXT).size().x);
    let content_w = LOGO_PX + GAP + text_w;
    let mut x = rect.center().x - content_w * 0.5;
    let y = rect.center().y;
    let ic_rect = egui::Rect::from_center_size(egui::pos2(x + LOGO_PX * 0.5, y), Vec2::splat(LOGO_PX));
    if let Some(tex) = tex {
        let tint = if installed {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(110)
        };
        painter.image(
            tex.id(),
            ic_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            tint,
        );
    } else {
        let ic = Icon::from_name(&launcher.icon).unwrap_or(Icon::Bot);
        let mut color = ui_theme::parse_hex_color(&launcher.color).unwrap_or(ui_theme::TEXT_MUTED);
        if !installed {
            color = color.gamma_multiply(0.45);
        }
        painter.text(
            ic_rect.center(),
            Align2::CENTER_CENTER,
            ic.codepoint().to_string(),
            FontId::new(LOGO_PX - 4.0, FontFamily::Name(ui_theme::FONT_ICONS.into())),
            color,
        );
    }
    x += LOGO_PX + GAP;
    painter.text(
        egui::pos2(x, y),
        Align2::LEFT_CENTER,
        text,
        label_font,
        ui_theme::TEXT,
    );
    resp
}

fn launch(ui: &Ui, workspace: &mut Workspace, bytes: Option<Vec<u8>>) -> bool {
    let cwd = crate::layout::new_session_cwd(workspace.active_tab().and_then(|t| t.cwd.as_deref()));
    let profile = crate::shell::default_profile();
    if let Err(e) = workspace.open_tab(ui.ctx(), &profile, Some(cwd)) {
        log::warn!("home prompt failed to open a tab: {e}");
        return false;
    }
    let Some(bytes) = bytes else {
        return true;
    };
    if let Some(tab) = workspace.active_tab_mut() {
        let pane = tab.focused_pane;
        if let Some(session) = tab.sessions.get_mut(&pane) {
            session.write(bytes);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::SessionStatus;

    fn snap(battery: Option<&str>) -> Snapshot {
        let s = |t: &str| t.to_string();
        Snapshot {
            user_host: s("ada@ankar"),
            os: s("Windows"),
            kernel_arch: s("10 x64"),
            uptime: s("1h"),
            shell: s("pwsh"),
            display: s("1920x1080"),
            cpu: s("cpu"),
            gpu: s("gpu"),
            memory: s("8 GB"),
            disk: s("100 GB"),
            battery: battery.map(str::to_string),
            locale: s("en-US"),
            version: s("0.1.0"),
        }
    }

    #[test]
    fn rows_dash_until_the_first_read_and_skip_a_missing_battery() {
        let rows = info_rows(None);
        assert!(rows.iter().all(|(_, v)| v == "—"));
        assert!(rows.iter().all(|(k, _)| *k != "Battery"));
        assert_eq!(rows.first().map(|(k, _)| *k), Some("OS"));
        assert_eq!(rows.last().map(|(k, _)| *k), Some("Terminal"));

        let with = snap(Some("80%"));
        let rows = info_rows(Some(&with));
        let keys: Vec<_> = rows.iter().map(|(k, _)| *k).collect();
        let disk = keys.iter().position(|k| *k == "Disk").unwrap();
        assert_eq!(keys[disk + 1], "Battery");
        assert_eq!(keys[disk + 2], "Locale");
        assert_eq!(
            rows.last().map(|(k, v)| (*k, v.as_str())),
            Some(("Terminal", "Ankar 0.1.0"))
        );
        let without = snap(None);
        assert!(info_rows(Some(&without))
            .iter()
            .all(|(k, _)| *k != "Battery"));
    }

    #[test]
    fn enter_on_an_empty_prompt_sends_nothing_and_a_command_sends_cr() {
        assert_eq!(command_bytes(""), None);
        assert_eq!(command_bytes("   \t"), None);
        assert_eq!(command_bytes("dir"), Some(b"dir\r".to_vec()));
        assert_eq!(command_bytes("echo hi"), Some(b"echo hi\r".to_vec()));
    }

    #[test]
    fn card_subtitle_uses_age_and_a_singular_session() {
        let m = Duration::from_secs(90);
        assert_eq!(
            card_subtitle(None, 1, m, Language::En),
            "1m · 1 session"
        );
        assert_eq!(
            card_subtitle(Some("—"), 1, m, Language::En),
            "1m · 1 session"
        );
        assert_eq!(
            card_subtitle(None, 2, m, Language::En),
            "1m · 2 sessions"
        );
        assert_eq!(
            card_subtitle(Some("main"), 2, Duration::from_secs(5), Language::En),
            "main · 2 sessions"
        );
        assert_eq!(card_subtitle(None, 0, m, Language::En), "idle");
        assert_eq!(
            card_subtitle(None, 1, m, Language::Es),
            "1m · 1 sesión"
        );
        assert_eq!(
            card_subtitle(None, 3, Duration::from_secs(3), Language::Es),
            "3s · 3 sesiones"
        );
    }

    #[test]
    fn recent_cards_collapse_one_project_to_one_card() {
        let now = Instant::now();
        let (spawn_tx, spawn_rx) = std::sync::mpsc::channel();
        let mut ws = Workspace {
            tabs: vec![bare_tab("Matias", r"C:\Users\Matias")],
            active_tab: 0,
            showing_home: true,
            next_id: 3,
            profiles: Vec::new(),
            pending_profiles: None,
            term_spawn: crate::config::TermSpawnOpts::from(&Config::default()),
            dirty: false,
            skip_save_until_dirty: true,
            last_autosave: now,
            new_tab_placement: crate::config::NewTabPlacement::AfterCurrent,
            spawn_tx,
            spawn_rx,
        };
        let (_, recent) = home_sections(&ws, &Config::default(), now);
        assert_eq!(recent.len(), 1, "session card and project card are the same cwd");
        assert_eq!(recent[0].name, "Matias");
        ws.tabs.push(bare_tab("Other", r"C:\code\Other"));
        let (_, recent) = home_sections(&ws, &Config::default(), now);
        assert_eq!(recent.len(), 2);
    }

    #[test]
    fn pinned_project_card_is_red_only_for_needs_you_tabs() {
        let now = Instant::now();
        let mut tab = bare_tab("Matias", r"C:\Users\Matias");
        tab.status = SessionStatus::Waiting;
        let (spawn_tx, spawn_rx) = std::sync::mpsc::channel();
        let mut ws = Workspace {
            tabs: vec![tab],
            active_tab: 0,
            showing_home: true,
            next_id: 3,
            profiles: Vec::new(),
            pending_profiles: None,
            term_spawn: crate::config::TermSpawnOpts::from(&Config::default()),
            dirty: false,
            skip_save_until_dirty: true,
            last_autosave: now,
            new_tab_placement: crate::config::NewTabPlacement::AfterCurrent,
            spawn_tx,
            spawn_rx,
        };
        let mut config = Config::default();
        config.pinned_projects.push("Matias".into());
        let (pinned, _) = home_sections(&ws, &config, now);
        assert!(!pinned[0].needs, "a finished Waiting tab is neutral");
        ws.tabs[0].needs_you = true;
        let (pinned, _) = home_sections(&ws, &config, now);
        assert!(pinned[0].needs);
    }

    fn bare_tab(name: &str, key: &str) -> crate::layout::Tab {
        crate::layout::Tab {
            id: 1,
            title: name.into(),
            custom_title: None,
            profile_id: "pwsh".into(),
            cwd: Some(std::path::PathBuf::from(key)),
            layout: crate::layout::LayoutNode::Leaf(2),
            sessions: std::collections::HashMap::new(),
            focused_pane: 2,
            command: None,
            program: None,
            args: Vec::new(),
            session_name: name.into(),
            pinned: false,
            project_key: key.into(),
            status: SessionStatus::Idle,
            needs_you: false,
            blocked_kind: crate::terminal::BlockedKind::Other,
            unseen: false,
            last_turn: None,
            activity: None,
            exit_code: None,
            status_changed_at: Instant::now(),
            prev_status: SessionStatus::Idle,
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

    #[test]
    fn a_typed_command_is_not_wrapped_in_cmd_c() {
        let line = r#"echo a&b|c"d^e%f;g h"#;
        let text = String::from_utf8(command_bytes(line).unwrap()).unwrap();
        assert_eq!(text, format!("{line}\r"));
        let lower = text.to_ascii_lowercase();
        assert!(!lower.contains("cmd /c") && !lower.contains("-command"));
    }

    #[test]
    fn e2e_home_unfocused_does_not_repaint_quickly() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let mut ws = crate::layout::tests::bare(&[("a", false)]);
        let mut cfg = Config::default();
        let mut sidebar = SidebarState::default();
        let mut logos = LogoAtlas::new(&ctx, Vec::new());
        let mut delay = std::time::Duration::ZERO;
        for _ in 0..3 {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(960.0, 700.0))),
                focused: false,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                draw(ui, &mut ws, &mut cfg, &mut sidebar, &mut logos, false);
            });
            out.textures_delta.clear();
            delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        assert!(
            delay >= std::time::Duration::from_secs(5),
            "unfocused Home scheduled repaint_delay={delay:?}"
        );
    }

    #[test]
    fn home_project_card_ellipsizes_long_title_and_subtitle_inside_card() {
        let ctx = egui::Context::default();
        ui_theme::apply(&ctx);
        let long_title = "Actualizar indicador de elementos fijados en el panel principal";
        let mut ws = crate::layout::tests::bare(&[
            (long_title, true),
            ("Implementar sincronizacion en tiempo real de sesiones largas", false),
        ]);
        ws.tabs[0].project_key = r"C:\Work\ProyectoConNombreMuyLargoParaSublinea".into();
        ws.tabs[1].project_key = r"C:\Work\OtroProyectoConNombreExtenso".into();
        let mut cfg = Config::default();
        cfg.pinned_projects
            .push("ProyectoFijadoConNombreExtremadamenteLargoParaTarjeta".into());
        let mut sidebar = SidebarState::default();
        let mut logos = LogoAtlas::new(&ctx, Vec::new());

        for win_w in [900.0_f32, 1280.0_f32] {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(win_w, 720.0),
                )),
                focused: false,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                draw(ui, &mut ws, &mut cfg, &mut sidebar, &mut logos, false);
            });
            out.textures_delta.clear();

            let mut card_rects = Vec::new();
            let mut text_shapes: Vec<(egui::Rect, String)> = Vec::new();
            fn collect(
                shape: &egui::Shape,
                cards: &mut Vec<egui::Rect>,
                texts: &mut Vec<(egui::Rect, String)>,
            ) {
                match shape {
                    egui::Shape::Vec(v) => {
                        for s in v {
                            collect(s, cards, texts);
                        }
                    }
                    egui::Shape::Rect(r) => {
                        if (r.rect.height() - 68.0).abs() < 1.0 && r.stroke.width > 0.0 {
                            cards.push(r.rect);
                        }
                    }
                    egui::Shape::Text(t) => {
                        texts.push((t.visual_bounding_rect(), t.galley.text().to_string()));
                    }
                    _ => {}
                }
            }
            for cs in &out.shapes {
                collect(&cs.shape, &mut card_rects, &mut text_shapes);
            }
            assert!(
                card_rects.len() >= 3,
                "expected pinned + recent cards at width {win_w}, got {}",
                card_rects.len()
            );
            let mut saw_ellipsized = false;
            for (trect, text) in &text_shapes {
                let cy = trect.center().y;
                if let Some(card) = card_rects
                    .iter()
                    .find(|c| cy >= c.min.y && cy <= c.max.y && trect.min.x >= c.min.x - 1.0 && trect.min.x <= c.max.x)
                {
                    assert!(
                        trect.max.x <= card.max.x - 10.0,
                        "card text {text:?} overflowed card at width {win_w}: text_max_x={} card_max_x={}",
                        trect.max.x,
                        card.max.x
                    );
                    if text.contains('…') && text.starts_with("Actualizar") {
                        saw_ellipsized = true;
                    }
                }
            }
            assert!(
                saw_ellipsized,
                "expected long title to be ellipsized with '…' at width {win_w}"
            );
        }
    }
}