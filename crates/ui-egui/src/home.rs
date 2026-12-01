//! The home screen: Recents (new file, open, join with a code, the Getting started tips, open and
//! recent files ([`crate::home_recents`]), and templates to start from on a first run), Online (your online files:
//! [`crate::online`]) and Templates (the starter templates as cards with thumbnails rendered from
//! the documents themselves, searched and filtered by kind).

use std::collections::BTreeMap;

use egui::{Align2, Color32, CornerRadius, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use figcraft_engine::templates::{Kind, TEMPLATES, Template};
use serde_json::json;

use crate::FigApp;
use crate::a11y::{self, Tip};
use crate::i18n::{tr, tr_noop};
use crate::icons::{self, Icon};
use crate::theme::{Tokens, regular, semibold};
use crate::widgets;
pub mod home_recents;
pub mod online;

/// The section the home screen shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Recents,
    Online,
    Templates,
    Plugins,
}

impl Section {
    /// Top navigation tabs, left to right.
    const ALL: [(Section, Icon, &str); 4] = [
        (Section::Recents, Icon::Home, tr_noop("Recents")),
        (Section::Online, Icon::Online, tr_noop("Online")),
        (Section::Templates, Icon::Assets, tr_noop("Templates")),
        (Section::Plugins, Icon::Styles, tr_noop("Plugins & MCP")),
    ];

    /// The id `ui.set {homeSection}` and `ui.inspect` use.
    pub fn id(self) -> &'static str {
        match self {
            Section::Recents => "recents",
            Section::Online => "online",
            Section::Templates => "templates",
            Section::Plugins => "plugins",
        }
    }

    pub fn parse(id: &str) -> Option<Section> {
        Section::ALL.into_iter().map(|(section, ..)| section).find(|section| section.id() == id)
    }
}

/// The home screen's own state.
#[derive(Default)]
pub struct Home {
    pub section: Section,
    /// Searches known files and starter templates together from the home sidebar.
    pub file_query: String,
    /// Quick-launch prompt typed into the home screen AI omnibar.
    pub ai_prompt: String,
    /// Target preset for home AI omnibar: 0 = Auto, 1 = Mobile, 2 = Web, 3 = Tokens.
    pub ai_platform: u8,
    /// The Templates search text and kind filter.
    pub query: String,
    pub kind: Option<Kind>,
    /// The recent files: what is known about each, and the selection.
    pub recents: crate::home_recents::Recents,
}

const CARD_W: f32 = 248.0;
const THUMB_H: f32 = 124.0;
const CARD_H: f32 = THUMB_H + 72.0;
const GAP: f32 = 20.0;
/// Templates offered on a first run.
const FIRST_RUN: usize = 4;

/// The Getting started tips: (title, what to do, the command whose shortcut shows).
const TIPS: [(&str, &str, &str); 6] = [
    (tr_noop("Draw a frame"), tr_noop("Pick the Frame tool, then drag on the canvas or choose a device size"), "tool.frame"),
    (tr_noop("Add auto layout"), tr_noop("Select layers and they space themselves as their content changes"), "layout.add"),
    (tr_noop("Make a component"), tr_noop("Turn a layer into a component, reuse it, and change every copy at once"), "component.create"),
    (tr_noop("Prototype"), tr_noop("Link frames on the Prototype tab, then present the flow"), "proto.present"),
    (tr_noop("Share with a code"), tr_noop("Start sharing with the Share button, then pass on the code it gives"), "collab.share"),
    (tr_noop("Export"), tr_noop("Export frames and layers as PNG, JPG, SVG or PDF"), "file.export"),
];

/// A row of the home screen's file lists.
pub(crate) struct FileRow<'a> {
    /// The mark before the name, and its colour.
    pub mark: Option<(Icon, Color32)>,
    pub name: &'a str,
    pub ink: Color32,
    /// What its right end says (a path, where the file is), with its size and colour.
    pub detail: &'a str,
    pub detail_size: f32,
    pub detail_ink: Color32,
}

/// Paint `row` in `r` (highlighted while `resp` is hovered): the name first, the detail in the
/// room left after it, cut at its start; true when either is cut.
pub(crate) fn file_row(ui: &Ui, t: &Tokens, r: Rect, resp: &Response, row: &FileRow) -> bool {
    /// Between the name and the detail.
    const GAP: f32 = 16.0;
    /// A detail with less room than this is left out rather than shown as a bare ellipsis.
    const MIN_DETAIL: f32 = 48.0;
    if resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::same(5), t.hover);
    }
    if let Some((icon, tint)) = row.mark {
        icons::paint(ui.painter(), Rect::from_min_size(pos2(r.min.x + 8.0, r.center().y - 8.0), vec2(16.0, 16.0)), icon, tint);
    }
    let (name_font, detail_font) = (regular(12.0), regular(row.detail_size));
    let width = |s: &str, font: &egui::FontId| ui.painter().layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x;
    let room = (r.width() - 40.0).max(0.0);
    let name_w = width(row.name, &name_font);
    let detail_w = width(row.detail, &detail_font);
    // When both don't fit, the name keeps at least 60% of the row and the detail gets the rest.
    let name_max = if name_w + GAP + detail_w <= room { name_w } else { name_w.min((room - GAP - detail_w).max(room * 0.6)) };
    let name = widgets::elide_font(ui, row.name, name_max, name_font.clone());
    let detail_room = room - width(&name, &name_font) - GAP;
    let detail = if row.detail.is_empty() || detail_room < MIN_DETAIL {
        String::new()
    } else {
        widgets::elide_start_font(ui, row.detail, detail_room, detail_font.clone())
    };
    let cut = name != row.name || detail != row.detail;
    ui.painter().text(pos2(r.min.x + 32.0, r.center().y), Align2::LEFT_CENTER, name, name_font, row.ink);
    ui.painter().text(pos2(r.max.x - 8.0, r.center().y), Align2::RIGHT_CENTER, detail, detail_font, row.detail_ink);
    cut
}

/// A row of Recents' own lists: laid out in place, named for screen readers, ringed with the
/// keyboard on it; true when chosen.
fn listed(ui: &mut Ui, t: &Tokens, id: Id, height: f32, row: &FileRow) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(640.0), height), Sense::hover());
    let mut resp = ui.interact(r, id, Sense::click());
    a11y::button(&resp, row.name);
    if file_row(ui, t, r, &resp, row) {
        // Cut to fit: in full on hover.
        resp = resp.on_hover_text(format!("{}\n{}", row.name, row.detail));
    }
    focus_ring(ui, t, r, &resp, 5);
    resp.clicked()
}

pub fn show(app: &mut FigApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    dropped(app, ui.ctx());
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(t.canvas)).show(ui, |ui| {
        let rect = ui.max_rect();
        let top_h = 54.0;
        let top_bar = Rect::from_min_size(rect.min, vec2(rect.width(), top_h));
        ui.painter().rect_filled(top_bar, CornerRadius::ZERO, t.canvas);
        ui.painter().line_segment([top_bar.left_bottom(), top_bar.right_bottom()], Stroke::new(1.0, t.border));
        top_nav(app, ui, &t, top_bar);

        if app.ui.home_view.file_query.trim().is_empty() && app.ui.home_view.section == Section::Online {
            let margin_x = if rect.width() >= 1000.0 { 280.0 } else { 40.0 };
            let area = Rect::from_min_max(pos2(rect.min.x + margin_x, top_bar.max.y + 24.0), rect.max - vec2(40.0, 24.0));
            crate::online::section(app, ui, area, &t);
            opened_join(app);
            return;
        }
        let main = Rect::from_min_max(pos2(rect.min.x, top_bar.max.y), rect.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(main), |ui| {
            egui::ScrollArea::vertical().id_salt("home").auto_shrink([false, false]).show(ui, |ui| {
                let avail_w = ui.available_width();
                let content_w = (avail_w - 80.0).clamp(200.0, 1120.0);
                let side_pad = ((avail_w - content_w) * 0.5).max(0.0);
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(0, 20)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(side_pad);
                        ui.vertical(|ui| {
                            ui.set_width(content_w);
                            ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                            if app.ui.home_view.file_query.trim().is_empty() {
                                match app.ui.home_view.section {
                                    Section::Templates => templates(app, ui, &t),
                                    Section::Plugins => plugins_page(app, ui, &t),
                                    _ => recents(app, ui, &t),
                                }
                            } else {
                                search_results(app, ui, &t);
                                opened_join(app);
                            }
                        });
                    });
                });
            });
        });
    });
    // The whole window is the drop target, not only the canvas.
    crate::drop_overlay(ui.ctx(), ui.ctx().content_rect(), tr("Drop to open"));
}

/// Files dropped on the home screen: each one the app opens becomes a document of its own (the
/// editor then shows it), behind an "Opening as a new file" card ([`crate::pending_open`]); anything
/// else is turned away with a toast. A file that fails to open keeps the engine's own error.
fn dropped(app: &mut FigApp, ctx: &egui::Context) {
    let files = ctx.input(|i| i.raw.dropped_files.clone());
    for f in files {
        if !crate::opens(f.path()) {
            app.toast(tr("Drop a .figcraft, .fig, .jam, .sketch, .json, .svg or image file."));
            continue;
        }
        crate::pending_open::open_dropped(app, &f);
    }
}

/// Draw the centered top Home navigation bar (Desktop & Browser): brand, horizontal section tabs,
/// inline search, Preferences gear and Plugins & MCP access.
fn top_nav(app: &mut FigApp, ui: &mut Ui, t: &Tokens, bar: Rect) {
    let cy = bar.center().y;
    crate::theme::paint_app_icon(ui, Rect::from_center_size(pos2(bar.min.x + 28.0, cy), vec2(22.0, 22.0)));
    crate::theme::paint_wordmark(ui.painter(), pos2(bar.min.x + 48.0, cy), 14.5, t);
    let (left_end, right_bound) = crate::tabs::home_top_chrome(app, ui, t, bar);

    // Centered horizontal navigation tabs (Recents, Online, Templates, Plugins & MCP).
    let mut tab_widths = [0.0f32; 4];
    for (idx, (_, _, label)) in Section::ALL.iter().enumerate() {
        let g = ui.painter().layout_no_wrap(tr(label).to_owned(), semibold(12.5), t.text);
        tab_widths[idx] = g.size().x + 22.0;
    }
    let total_tabs_w: f32 = tab_widths.iter().sum::<f32>();

    // Right controls inside `right_bound` (left of theme toggle & window buttons): Preferences, ⌘K, Search.
    let pref_g = ui.painter().layout_no_wrap(tr("Preferences").to_owned(), regular(11.5), t.text);
    let pref_w = (26.0 + pref_g.size().x + 12.0).max(96.0);
    let pref_r = Rect::from_center_size(pos2(right_bound - pref_w / 2.0, cy), vec2(pref_w, 28.0));
    let key_label = figcraft_engine::keymap::display("Cmd+,", crate::shortcuts::platform());
    let pref_resp = ui.interact(pref_r, ui.scope_id().with("home_preferences"), Sense::click()).tip(format!("{} ({})", tr("Preferences"), key_label));
    a11y::button(&pref_resp, tr("Preferences"));
    if app.ui.preferences || pref_resp.hovered() {
        ui.painter().rect_filled(pref_r, CornerRadius::same(8), if app.ui.preferences { t.selected_row } else { t.hover });
    }
    icons::paint(ui.painter(), Rect::from_center_size(pos2(pref_r.min.x + 15.0, cy), vec2(14.0, 14.0)), Icon::Adjust, t.icon);
    ui.painter().galley(pos2(pref_r.min.x + 26.0, cy - pref_g.size().y / 2.0), pref_g, t.text);
    if pref_resp.clicked() {
        app.ui.preferences = !app.ui.preferences;
    }

    let k_text = crate::toolbar::pretty_shortcut("Cmd+K");
    let k_g = ui.painter().layout_no_wrap(k_text, semibold(10.5), t.text_secondary);
    let k_w = (k_g.size().x + 14.0).max(34.0);
    let k_r = Rect::from_center_size(pos2(pref_r.min.x - 8.0 - k_w / 2.0, cy), vec2(k_w, 26.0));
    let kresp = ui.interact(k_r, ui.scope_id().with("home_palette"), Sense::click()).tip(tr("Actions"));
    if kresp.hovered() {
        ui.painter().rect_filled(k_r, CornerRadius::same(7), t.hover);
    }
    ui.painter().rect_stroke(k_r, CornerRadius::same(7), Stroke::new(1.0, t.border), StrokeKind::Inside);
    ui.painter().galley(k_r.center() - k_g.size() / 2.0, k_g, t.text_secondary);
    if kresp.clicked() {
        crate::menus::toggle_palette(&mut app.ui);
    }

    let search_w = if bar.width() >= 1100.0 { 168.0 } else { 116.0 };
    let search_r = Rect::from_min_size(pos2(k_r.min.x - 10.0 - search_w, cy - widgets::FIELD_H / 2.0), vec2(search_w, widgets::FIELD_H));

    let min_tabs_x = left_end.max(bar.min.x + 124.0);
    let tabs_start = (bar.center().x - total_tabs_w / 2.0).max(min_tabs_x).min((search_r.min.x - 12.0 - total_tabs_w).max(min_tabs_x));
    let mut tx = tabs_start;
    for (idx, (section, _, label)) in Section::ALL.into_iter().enumerate() {
        let w = tab_widths[idx];
        let r = Rect::from_min_size(pos2(tx, bar.min.y), vec2(w, bar.height()));
        let resp = ui.interact(r, ui.scope_id().with(("home_section", label)), Sense::click());
        let current = app.ui.home_view.file_query.trim().is_empty() && app.ui.home_view.section == section;
        a11y::tab(&resp, tr(label), current);
        if resp.hovered() && !current {
            ui.painter().rect_filled(r.shrink2(vec2(4.0, 10.0)), CornerRadius::same(8), t.hover);
        }
        ui.painter().text(r.center(), Align2::CENTER_CENTER, tr(label), semibold(12.5), if current { t.text } else { t.text_secondary });
        if current {
            ui.painter().line_segment([pos2(r.min.x + 10.0, bar.max.y - 1.5), pos2(r.max.x - 10.0, bar.max.y - 1.5)], Stroke::new(2.0, t.accent));
        }
        if resp.clicked() {
            app.ui.home_view.section = section;
            app.ui.home_view.file_query.clear();
        }
        tx += w;
    }

    ui.scope_builder(egui::UiBuilder::new().max_rect(search_r), |ui| {
        let response = widgets::text_input(
            ui,
            Id::unique("home_file_search"),
            &mut app.ui.home_view.file_query,
            search_r.width(),
            tr("Search files and templates"),
        );
        a11y::text(&response, tr("Search files and templates"), &app.ui.home_view.file_query);
        if (response.has_focus() || response.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.ui.home_view.file_query.clear();
        }
    });
}

fn file_matches(name: &str, location: &str, query: &str) -> bool {
    name.to_lowercase().contains(query) || location.to_lowercase().contains(query)
}

/// One search over known files and starter templates. It never sends a query or owner token to a
/// server; online files are opened through their existing owner-token command only on click.
fn search_results(app: &mut FigApp, ui: &mut Ui, t: &Tokens) {
    heading(ui, t, tr("Search results"));
    let query = app.ui.home_view.file_query.trim().to_lowercase();
    let mut count = open_files(app, ui, t, &query);
    count += crate::home_recents::section(app, ui, t, &query);

    let online: Vec<_> = app.session.prefs.online_files.iter().filter(|f| file_matches(&f.name, &f.server, &query)).cloned().collect();
    let mut open_online = None;
    if !online.is_empty() {
        subheading(ui, t, tr("Online files"));
        for f in &online {
            count += 1;
            let host = figcraft_engine::online::server_host(&f.server);
            let icon = crate::online::mark(f.shared.is_some());
            let row = FileRow {
                mark: Some((icon, if f.shared.is_some() { t.success } else { t.icon_secondary })),
                name: &f.name,
                ink: t.text,
                detail: host,
                detail_size: 11.0,
                detail_ink: t.text_secondary,
            };
            if listed(ui, t, ui.scope_id().with(("search_online", &f.server, &f.file)), 36.0, &row) {
                open_online = Some(f.clone());
            }
        }
    }
    let templates: Vec<&Template> = TEMPLATES.iter().filter(|template| matches(template, &query, None)).collect();
    if !templates.is_empty() {
        subheading(ui, t, tr("Templates"));
        template_grid(app, ui, t, &templates);
    }
    if count == 0 && templates.is_empty() {
        ui.label(egui::RichText::new(tr("No files or templates match your search")).font(semibold(13.0)).color(t.text));
        ui.add_space(6.0);
        widgets::label(ui, tr("Try another search, or browse templates."), t.text_secondary);
        ui.add_space(16.0);
        if widgets::button(ui, tr("Show all templates"), false, true).clicked() {
            app.ui.home_view.file_query.clear();
            app.ui.home_view.section = Section::Templates;
        }
    }
    if let Some(file) = open_online {
        crate::online::open(app, &file);
    }
}

/// A ring around a card or row that has the keyboard.
fn focus_ring(ui: &Ui, t: &Tokens, rect: Rect, resp: &Response, radius: u8) {
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, CornerRadius::same(radius), Stroke::new(2.0, t.focus), StrokeKind::Outside);
    }
}

/// A card's background and border (lit on hover, ringed with the keyboard on it).
fn card_frame(ui: &Ui, t: &Tokens, rect: Rect, resp: &Response) {
    ui.painter().rect_filled(rect, CornerRadius::same(12), if resp.hovered() { t.hover } else { t.panel });
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0, if resp.hovered() { t.border_strong } else { t.border }),
        StrokeKind::Inside,
    );
    focus_ring(ui, t, rect, resp, 12);
}

fn heading(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.label(egui::RichText::new(text).font(semibold(19.0)).color(t.text));
    ui.add_space(12.0);
}

fn subheading(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.add_space(18.0);
    ui.label(egui::RichText::new(text).font(semibold(12.0)).color(t.text_secondary));
    ui.add_space(8.0);
}

/// Centered Raycast-style AI studio omnibar + hero header on the Home stage (Image 2).
fn ai_omnibar(app: &mut FigApp, ui: &mut Ui, t: &Tokens) {
    let avail = ui.available_width();
    let hero_w = avail.min(780.0);
    let hero_pad = ((avail - hero_w) / 2.0).max(0.0);
    let view_h = ui.ctx().content_rect().height();
    let has_recents = crate::home_recents::listed(&app.session.prefs.recent_files).next().is_some();
    let top_space = if has_recents {
        ((view_h - 480.0).max(0.0) * 0.30).clamp(124.0, 200.0)
    } else {
        ((view_h - 900.0).max(0.0) * 0.40 + 40.0).clamp(40.0, 150.0)
    };

    ui.add_space(top_space);
    let (title_r, _) = ui.allocate_exact_size(vec2(avail, 96.0), Sense::hover());
    ui.painter().text(pos2(title_r.center().x, title_r.min.y + 24.0), Align2::CENTER_CENTER, "sycnUI", semibold(44.0), t.text);
    ui.painter().text(
        pos2(title_r.center().x, title_r.min.y + 72.0),
        Align2::CENTER_CENTER,
        "Prompt to editable system & canvas",
        regular(15.0),
        t.text_secondary,
    );
    ui.add_space(24.0);

    let box_h = 152.0;
    let (row_r, _) = ui.allocate_exact_size(vec2(avail, box_h), Sense::hover());
    let rect = Rect::from_min_size(pos2(row_r.min.x + hero_pad, row_r.min.y), vec2(hero_w, box_h));
    crate::theme::paint_liquid_glass(ui.painter(), rect, 18, t, app.reduce_motion(), false);

    let field_r = Rect::from_min_max(pos2(rect.min.x + 18.0, rect.min.y + 16.0), pos2(rect.max.x - 18.0, rect.max.y - 46.0));
    let id = Id::unique("home_ai_omnibar");
    let focused = ui.memory(|m| m.has_focus(id));
    if focused {
        ui.painter().rect_stroke(rect, CornerRadius::same(18), Stroke::new(1.2, t.accent), StrokeKind::Inside);
    }

    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field_r).layout(egui::Layout::top_down(egui::Align::Min)));
    let resp = child.add(
        egui::TextEdit::multiline(&mut app.ui.home_view.ai_prompt)
            .id(id)
            .frame(egui::Frame::NONE)
            .desired_width(field_r.width())
            .desired_rows(4)
            .hint_text("Describe a screen, type /architect, or drop .figcraft / .svg…")
            .font(regular(14.5))
            .text_color(t.text),
    );
    let _ = &resp;

    // Bottom omnibar action bar: + Import, / Skill, Mobile/Web/Tokens, active model, Generate ->
    let bar_y = rect.max.y - 20.0;
    let mut x = rect.min.x + 12.0;
    let import_g = ui.painter().layout_no_wrap("+ Import".into(), semibold(11.0), t.text_secondary);
    let ir = Rect::from_min_size(pos2(x, bar_y - 12.0), vec2(import_g.size().x + 16.0, 24.0));
    let iresp = ui.interact(ir, ui.scope_id().with("home_omni_import"), Sense::click()).tip("Open .figcraft, .svg or image");
    ui.painter().rect_filled(ir, CornerRadius::same(12), if iresp.hovered() { t.hover } else { t.field });
    ui.painter().rect_stroke(ir, CornerRadius::same(12), Stroke::new(1.0, t.border), StrokeKind::Inside);
    ui.painter().galley(ir.center() - import_g.size() / 2.0, import_g, if iresp.hovered() { t.text } else { t.text_secondary });
    if iresp.clicked() {
        app.open_dialog();
    }
    x = ir.max.x + 6.0;

    let skill_g = ui.painter().layout_no_wrap("/ Skill".into(), semibold(11.0), t.text_secondary);
    let sr = Rect::from_min_size(pos2(x, bar_y - 12.0), vec2(skill_g.size().x + 16.0, 24.0));
    let sresp = ui.interact(sr, ui.scope_id().with("home_skill_chip"), Sense::click()).tip("Insert /architect skill prefix");
    ui.painter().rect_filled(sr, CornerRadius::same(12), if sresp.hovered() { t.hover } else { t.field });
    ui.painter().rect_stroke(sr, CornerRadius::same(12), Stroke::new(1.0, t.border), StrokeKind::Inside);
    ui.painter().galley(sr.center() - skill_g.size() / 2.0, skill_g, if sresp.hovered() { t.text } else { t.text_secondary });
    if sresp.clicked() && !app.ui.home_view.ai_prompt.contains("/architect") {
        app.ui.home_view.ai_prompt = format!("/architect {}", app.ui.home_view.ai_prompt.trim_start());
        ui.memory_mut(|m| m.request_focus(id));
    }
    x = sr.max.x + 8.0;

    let seg_w_limit = rect.max.x - 190.0;
    let mut seg_items: Vec<(u8, &str, f32)> = Vec::new();
    let mut seg_x = x;
    for (idx, pname) in [(1u8, "Mobile"), (2u8, "Web"), (3u8, "Tokens")] {
        let g = ui.painter().layout_no_wrap(pname.into(), semibold(11.0), t.text);
        let w = g.size().x + 16.0;
        if seg_x + w + 8.0 > seg_w_limit {
            break;
        }
        seg_items.push((idx, pname, w));
        seg_x += w + 2.0;
    }
    if !seg_items.is_empty() {
        let group_w = seg_items.iter().map(|(_, _, w)| *w).sum::<f32>() + (seg_items.len().saturating_sub(1) as f32) * 2.0 + 4.0;
        let group_r = Rect::from_min_size(pos2(x, bar_y - 13.0), vec2(group_w, 26.0));
        ui.painter().rect_filled(group_r, CornerRadius::same(13), t.field);
        ui.painter().rect_stroke(group_r, CornerRadius::same(13), Stroke::new(1.0, t.border), StrokeKind::Inside);
        let mut sx = group_r.min.x + 2.0;
        for (idx, pname, w) in seg_items {
            let on = app.ui.home_view.ai_platform == idx;
            let pr = Rect::from_min_size(pos2(sx, bar_y - 11.0), vec2(w, 22.0));
            let presp = ui.interact(pr, ui.scope_id().with(("home_plat", idx)), Sense::click());
            if on {
                ui.painter().rect_filled(pr, CornerRadius::same(11), t.accent);
            } else if presp.hovered() {
                ui.painter().rect_filled(pr, CornerRadius::same(11), t.hover);
            }
            let col = if on {
                t.accent_on
            } else if presp.hovered() {
                t.text
            } else {
                t.text_secondary
            };
            ui.painter().text(pr.center(), Align2::CENTER_CENTER, pname, semibold(11.0), col);
            if presp.clicked() {
                app.ui.home_view.ai_platform = if on { 0 } else { idx };
            }
            sx += w + 2.0;
        }
        x = group_r.max.x + 8.0;
    }

    let can = !app.ui.home_view.ai_prompt.trim().is_empty();
    let gen_w = 96.0;
    let gen_r = Rect::from_min_size(pos2(rect.max.x - 12.0 - gen_w, bar_y - 14.0), vec2(gen_w, 28.0));
    let model_name = match app.session.chat_model(figcraft_ai::AIModelRole::Design) {
        Ok((role, _)) => role.profile.name.clone(),
        Err(_) => "No model".to_owned(),
    };
    let max_model_w = (gen_r.min.x - x - 12.0).max(0.0);
    if max_model_w >= 48.0 {
        let shown = widgets::elide_font(ui, &model_name, max_model_w, regular(11.0));
        ui.painter().text(pos2(gen_r.min.x - 10.0, bar_y), Align2::RIGHT_CENTER, shown, regular(11.0), t.text_secondary);
    }

    let gresp = ui.interact(gen_r, ui.scope_id().with("home_ai_generate"), Sense::click()).tip("Create a new design file and start generating");
    let gen_bg = if !can {
        if gresp.hovered() { t.hover } else { t.field }
    } else if gresp.hovered() {
        t.accent_hover
    } else {
        t.accent
    };
    ui.painter().rect_filled(gen_r, CornerRadius::same(14), gen_bg);
    if !can {
        ui.painter().rect_stroke(gen_r, CornerRadius::same(14), Stroke::new(1.0, t.border_strong), StrokeKind::Inside);
    }
    ui.painter().text(gen_r.center(), Align2::CENTER_CENTER, "Generate →", semibold(11.5), if can { t.accent_on } else { t.text_secondary });

    let enter_send = focused && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
    if can && (gresp.clicked() || enter_send) {
        let raw = std::mem::take(&mut app.ui.home_view.ai_prompt);
        let prefix = match app.ui.home_view.ai_platform {
            1 => "[Target: Mobile App 390x844] ",
            2 => "[Target: Desktop Web 1440x900] ",
            3 => "[Target: Design Tokens & Component Architecture Sheet] ",
            _ => "",
        };
        let prompt = format!("{prefix}{}", raw.trim());
        app.run("file.new", json!({}));
        app.ui.home = false;
        app.ui.right_tab = crate::RightTab::Chat;
        if let Err(e) = crate::chat::send(app, &prompt) {
            app.ui.chat.failure = Some(e);
            app.ui.chat.draft = prompt;
        }
    }
    ui.add_space(12.0);
}

fn recents(app: &mut FigApp, ui: &mut Ui, t: &Tokens) {
    ai_omnibar(app, ui, t);

    // Centered quick action pill buttons matching Image 2 (`+ New design file`, `+ New board`, `Open file`).
    let avail = ui.available_width();
    let (mut new_file, mut new_board, mut open) = (false, false, false);
    let pills = [(Icon::PenNib, tr("New design file")), (Icon::Board, tr("New board")), (Icon::Page, tr("Open file"))];
    let mut widths = [0.0f32; 3];
    for (idx, (_, label)) in pills.iter().enumerate() {
        let g = ui.painter().layout_no_wrap((*label).to_owned(), semibold(11.5), t.text);
        widths[idx] = 28.0 + g.size().x + 16.0;
    }
    let gap = 10.0;
    let total_w: f32 = widths.iter().sum::<f32>() + gap * 2.0;
    let (strip_r, _) = ui.allocate_exact_size(vec2(avail, 32.0), Sense::hover());
    let mut x = (strip_r.center().x - total_w / 2.0).max(strip_r.min.x);
    for (idx, (icon, label)) in pills.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, strip_r.min.y), vec2(widths[idx], 32.0));
        let resp = ui.interact(r, ui.scope_id().with(("home_pill_action", idx)), Sense::click());
        a11y::button(&resp, label);
        ui.painter().rect_filled(r, CornerRadius::same(16), if resp.hovered() { t.hover } else { t.panel });
        ui.painter().rect_stroke(
            r,
            CornerRadius::same(16),
            Stroke::new(1.0, if resp.hovered() { t.border_strong } else { t.border }),
            StrokeKind::Inside,
        );
        focus_ring(ui, t, r, &resp, 16);
        icons::paint(ui.painter(), Rect::from_center_size(pos2(r.min.x + 18.0, r.center().y), vec2(13.0, 13.0)), icon, t.icon);
        ui.painter().text(pos2(r.min.x + 30.0, r.center().y), Align2::LEFT_CENTER, label, semibold(11.5), t.text);
        if resp.clicked() {
            match idx {
                0 => new_file = true,
                1 => new_board = true,
                _ => open = true,
            }
        }
        x += widths[idx] + gap;
    }

    if new_file || new_board {
        app.run(if new_board { "file.newBoard" } else { "file.new" }, json!({}));
        app.ui.home = false;
    }
    if open {
        app.open_dialog();
    }
    let has_recents = crate::home_recents::listed(&app.session.prefs.recent_files).next().is_some();
    ui.add_space(if has_recents { 42.0 } else { 14.0 });
    if !has_recents {
        // A first run: nothing to reopen yet, so offer starter templates immediately below the CTA pills.
        subheading(ui, t, tr("Start from a template"));
        let shown: Vec<&Template> = TEMPLATES.iter().take(FIRST_RUN).collect();
        template_grid(app, ui, t, &shown);
        ui.add_space(10.0);
        if widgets::button(ui, tr("See all templates"), false, true).clicked() {
            app.ui.home_view.section = Section::Templates;
        }
        ui.add_space(14.0);
        // Join a file someone shared (above Open files so join stays reachable on first run).
        subheading(ui, t, tr("Join with a code"));
        ui.scope(|ui| {
            ui.set_max_width(540.0);
            crate::live::join_row(app, ui, 260.0);
        });
        opened_join(app);
        open_files(app, ui, t, "");
    } else {
        crate::home_recents::section(app, ui, t, "");
        ui.add_space(12.0);
        open_files(app, ui, t, "");
        subheading(ui, t, tr("Join with a code"));
        ui.scope(|ui| {
            ui.set_max_width(540.0);
            crate::live::join_row(app, ui, 260.0);
        });
        opened_join(app);
    }
    if !app.session.prefs.getting_started_dismissed {
        ui.add_space(12.0);
        getting_started(app, ui, t);
    }
}

/// The Open files list: the documents whose name or path has `query` (lower case; all for ""), a
/// row each; choosing one shows its tab. How many are listed.
fn open_files(app: &mut FigApp, ui: &mut Ui, t: &Tokens, query: &str) -> usize {
    let hit = |d: &&figcraft_engine::DocState| file_matches(&d.doc.name, d.path.as_deref().unwrap_or_default(), query);
    let count = app.session.docs.iter().filter(hit).count();
    if count == 0 {
        return 0;
    }
    subheading(ui, t, tr("Open files"));
    let mut switch = None;
    for (i, d) in app.session.docs.iter().enumerate().filter(|(_, d)| hit(d)) {
        let detail = d.path.as_deref().unwrap_or_default();
        let row = FileRow {
            mark: Some((icons::file_mark(d.doc.kind), t.accent_text)),
            name: &d.doc.name,
            ink: t.text,
            detail,
            detail_size: 11.0,
            detail_ink: t.text_secondary,
        };
        if listed(ui, t, ui.scope_id().with(("open", d.uid)), 36.0, &row) {
            switch = Some(i);
        }
    }
    if let Some(i) = switch {
        app.run("doc.switch", json!({"index": i}));
        app.ui.home = false;
    }
    count
}

/// The file joined from the home screen (a code, or one of your online files) opened in a tab of
/// its own: show it. (A join that was left is forgotten.)
fn opened_join(app: &mut FigApp) {
    match app.ui.live.home_join.map(|id| app.session.live.get(id).map(figcraft_engine::live::Live::syncing)) {
        Some(Some(true)) => {
            app.ui.live.home_join = None;
            app.ui.home = false;
        }
        Some(None) => app.ui.live.home_join = None,
        _ => {}
    }
}

/// The Getting started card: short tips with their shortcuts as the keymap has them now, and a
/// button that puts the card away (Help ▸ Getting started brings it back).
fn getting_started(app: &mut FigApp, ui: &mut Ui, t: &Tokens) {
    let width = ui.available_width().min(3.0 * CARD_W + 2.0 * GAP);
    let columns = if width >= 720.0 { 3 } else { 1 };
    let (cell_w, cell_h) = ((width - 32.0) / columns as f32, 62.0);
    let rows = TIPS.len().div_ceil(columns);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 52.0 + rows as f32 * cell_h + 8.0), Sense::hover());
    a11y::container_bounds(ui, rect);
    ui.painter().rect_filled(rect, CornerRadius::same(12), t.field);
    ui.painter().text(rect.min + vec2(16.0, 24.0), Align2::LEFT_CENTER, tr("Getting started"), semibold(13.0), t.text);
    let close = Rect::from_min_size(pos2(rect.max.x - 36.0, rect.min.y + 12.0), vec2(24.0, 24.0));
    if widgets::icon_button_at(
        ui,
        ui.scope_id().with("tips_close"),
        close,
        Icon::Close,
        tr("Hide these tips (Getting started in the Help menu shows them again)"),
    ) {
        app.run("help.gettingStarted", json!({"show": false}));
        app.services.save_prefs(&app.session.prefs);
    }
    for (i, (title, line, command)) in TIPS.into_iter().enumerate() {
        let cell = Rect::from_min_size(
            rect.min + vec2(16.0 + (i % columns) as f32 * cell_w, 48.0 + (i / columns) as f32 * cell_h),
            vec2(cell_w - 16.0, cell_h),
        );
        let badge = Rect::from_min_size(cell.min + vec2(0.0, 2.0), vec2(20.0, 20.0));
        ui.painter().rect_filled(badge, CornerRadius::same(10), t.panel);
        ui.painter().text(badge.center(), Align2::CENTER_CENTER, (i + 1).to_string(), semibold(10.0), t.text_secondary);
        let x = cell.min.x + 30.0;
        let title_end = ui.painter().text(pos2(x, cell.min.y + 12.0), Align2::LEFT_CENTER, tr(title), semibold(12.0), t.text).max.x;
        if let Some(key) = shortcut(command) {
            ui.painter().text(pos2(title_end + 8.0, cell.min.y + 12.0), Align2::LEFT_CENTER, key, regular(11.0), t.text_tertiary);
        }
        let galley = lines(ui, tr(line), regular(11.0), t.text_secondary, cell.max.x - x, 2);
        ui.painter().galley(pos2(x, cell.min.y + 24.0), galley, t.text_secondary);
    }
}

/// A command's shortcut as this platform writes it, as the keymap has it now.
pub(crate) fn shortcut(command: &str) -> Option<String> {
    crate::shortcuts::shortcut(command).map(|key| figcraft_engine::keymap::display(key, crate::shortcuts::platform()))
}

/// `text` wrapped at `width`, at most `rows` lines (the last one ends with an ellipsis).
fn lines(ui: &Ui, text: &str, font: egui::FontId, color: Color32, width: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_string(), font, color, width.max(1.0));
    job.wrap.max_rows = rows;
    ui.fonts_mut(|f| f.layout_job(job))
}

fn matches(template: &Template, query: &str, kind: Option<Kind>) -> bool {
    let q = query.trim().to_lowercase();
    let has = |s: &str| s.to_lowercase().contains(&q);
    kind.is_none_or(|k| k == template.kind)
        && (q.is_empty()
            || [template.name, template.description, template.kind.label()].into_iter().any(|s| has(s) || has(tr(s)))
            || has(template.size))
}

/// Full-page Plugins & MCP section inside Home (never opens a cramped modal over Home).
fn plugins_page(app: &mut FigApp, ui: &mut Ui, t: &Tokens) {
    heading(ui, t, tr("Plugins & MCP"));
    ui.label(
        egui::RichText::new("Manage local WASM plugins, plugin directories, external MCP servers, AI providers, and studio skills.")
            .font(regular(12.5))
            .color(t.text_secondary),
    );
    ui.add_space(18.0);

    let full_w = ui.available_width();
    let side_by_side = full_w >= 920.0;
    if side_by_side {
        let gap = 24.0;
        let plugins_w = ((full_w - gap) * 0.38).clamp(320.0, 440.0);
        let mcp_w = (full_w - gap - plugins_w).max(360.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(plugins_w);
                plugins_card_section(app, ui, t);
            });
            ui.add_space(gap);
            ui.vertical(|ui| {
                ui.set_width(mcp_w);
                mcp_ai_card_section(app, ui, t);
            });
        });
    } else {
        plugins_card_section(app, ui, t);
        ui.add_space(20.0);
        mcp_ai_card_section(app, ui, t);
    }
}

fn plugins_card_section(app: &mut FigApp, ui: &mut Ui, t: &Tokens) {
    egui::Frame::NONE
        .fill(t.panel)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::same(18))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(tr("Plugins")).font(semibold(15.0)).color(t.text));
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Sandboxed WASM extensions and plugin directories").font(regular(11.5)).color(t.text_secondary));
            ui.add_space(12.0);
            crate::dialogs::plugins_ui::embedded_plugins(app, ui, t);
        });
}

fn mcp_ai_card_section(app: &mut FigApp, ui: &mut Ui, t: &Tokens) {
    egui::Frame::NONE
        .fill(t.panel)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::same(18))
        .show(ui, |ui| {
            ui.label(egui::RichText::new("MCP & AI Studio").font(semibold(15.0)).color(t.text));
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("External MCP servers, model providers, API keys, and custom skills").font(regular(11.5)).color(t.text_secondary),
            );
            ui.add_space(12.0);
            crate::dialogs::ai_settings::embedded_page(app, ui);
        });
}

/// Draw template search and kind filter, show no-match guidance and a "Show all templates"
/// button that clears the query and kind, and lay matching templates out in a grid.
fn templates(app: &mut FigApp, ui: &mut Ui, t: &Tokens) {
    heading(ui, t, tr("Templates"));
    ui.horizontal(|ui| {
        let search = widgets::text_input(ui, Id::unique("home_template_search"), &mut app.ui.home_view.query, 260.0, tr("Search templates"));
        a11y::text(&search, tr("Search templates"), &app.ui.home_view.query);
        let labels: Vec<&str> = std::iter::once(tr("All")).chain(Kind::ALL.iter().map(|k| tr(k.label()))).collect();
        let active = app.ui.home_view.kind.and_then(|k| Kind::ALL.iter().position(|x| *x == k)).map_or(0, |i| i + 1);
        ui.scope(|ui| {
            ui.set_max_width((labels.len() as f32 * 124.0).min(ui.available_width()));
            if let Some(i) = widgets::segmented_text(ui, &labels, active) {
                app.ui.home_view.kind = i.checked_sub(1).and_then(|i| Kind::ALL.get(i).copied());
            }
        });
    });
    ui.add_space(24.0);
    let (query, kind) = (app.ui.home_view.query.clone(), app.ui.home_view.kind);
    let shown: Vec<&Template> = TEMPLATES.iter().filter(|x| matches(x, &query, kind)).collect();
    if shown.is_empty() {
        ui.add_space(24.0);
        ui.label(egui::RichText::new(tr("No templates match your search")).font(semibold(13.0)).color(t.text));
        ui.add_space(6.0);
        ui.label(egui::RichText::new(tr("Try another word, or look at every kind.")).font(regular(12.0)).color(t.text_secondary));
        ui.add_space(14.0);
        if widgets::button(ui, tr("Show all templates"), false, true).clicked() {
            app.ui.home_view.query.clear();
            app.ui.home_view.kind = None;
        }
        return;
    }
    template_grid(app, ui, t, &shown);
}

/// Template cards in as many columns as fit; choosing one opens a new document made from it.
fn template_grid(app: &mut FigApp, ui: &mut Ui, t: &Tokens, list: &[&Template]) {
    let columns = (((ui.available_width() + GAP) / (CARD_W + GAP)).floor() as usize).max(1);
    let dark = ui.visuals().dark_mode;
    let mut thumbs: Thumbs = ui.data(|d| d.get_temp(Id::unique("template_thumbs"))).unwrap_or_default();
    let mut chosen = None;
    let mut rendered = false;
    for row in list.chunks(columns) {
        ui.horizontal(|ui| {
            for template in row {
                let key = (template.id, dark);
                if !thumbs.0.contains_key(&key) && ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, vec2(CARD_W, CARD_H))) {
                    if rendered {
                        // One a frame keeps the screen moving; the rest follow.
                        ui.ctx().request_repaint();
                    } else {
                        thumbs.0.insert(key, thumbnail(ui.ctx(), template, app.session.new_page_background()));
                        rendered = true;
                    }
                }
                if template_card(ui, t, template, thumbs.0.get(&key).and_then(Option::as_ref)) {
                    chosen = Some(*template);
                }
            }
        });
        ui.add_space(GAP);
    }
    ui.data_mut(|d| d.insert_temp(Id::unique("template_thumbs"), thumbs));
    if let Some(template) = chosen
        && app.run("file.newFromTemplate", json!({"template": template.id, "name": tr(template.name)})).is_some()
    {
        app.ui.home = false;
    }
}

fn template_card(ui: &mut Ui, t: &Tokens, template: &Template, thumb: Option<&Thumb>) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(CARD_W, CARD_H), Sense::click());
    let (name, description) = (tr(template.name), tr(template.description));
    a11y::button(&resp, &format!("{name}: {description}"));
    card_frame(ui, t, r, &resp);
    let picture = Rect::from_min_size(r.min, vec2(CARD_W, THUMB_H)).shrink(1.0);
    let top = CornerRadius { nw: 11, ne: 11, sw: 0, se: 0 };
    match thumb {
        Some(thumb) => {
            ui.painter().rect_filled(picture, top, thumb.page);
            let size = thumb.texture.size_vec2();
            let inner = picture.shrink(10.0);
            let fit = (inner.width() / size.x).min(inner.height() / size.y);
            let image = Rect::from_center_size(inner.center(), size * fit);
            ui.painter().image(thumb.texture.id(), image, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            ui.painter().rect_filled(picture, top, t.field);
            icons::paint(ui.painter(), Rect::from_center_size(picture.center(), vec2(20.0, 20.0)), Icon::Frame, t.icon_secondary);
        }
    }
    ui.painter().line_segment([picture.left_bottom(), picture.right_bottom()], Stroke::new(1.0, t.border));
    let (x, w) = (r.min.x + 14.0, CARD_W - 28.0);
    let y = picture.max.y + 20.0;
    ui.painter().text(pos2(x, y), Align2::LEFT_CENTER, widgets::elide_font(ui, name, w, semibold(12.0)), semibold(12.0), t.text);
    let galley = lines(ui, description, regular(11.0), t.text_secondary, w, 2);
    ui.painter().galley(pos2(x, y + 11.0), galley, t.text_secondary);
    let tag = format!("{} · {}", tr(template.kind.label()), template.size);
    ui.painter().text(pos2(x, r.max.y - 15.0), Align2::LEFT_CENTER, widgets::elide_font(ui, &tag, w, regular(10.0)), regular(10.0), t.text_tertiary);
    resp.clicked()
}

/// A template's picture: its first page's frames, and the page colour they sit on.
#[derive(Clone)]
struct Thumb {
    texture: egui::TextureHandle,
    page: Color32,
}

/// Pictures by template and theme (the page colour follows the theme); `None`: nothing to show.
#[derive(Clone, Default)]
struct Thumbs(BTreeMap<(&'static str, bool), Option<Thumb>>);

/// Build `template` and render the top of its first page to fit a card.
fn thumbnail(ctx: &egui::Context, template: &Template, background: figcraft_color::Color) -> Option<Thumb> {
    let doc = template.build(background).ok()?;
    let frames = doc.node(doc.first_page()?)?.children.clone();
    let bounds = frames.iter().filter_map(|id| figcraft_render::export_bounds(&doc, *id)).reduce(|a, b| a.union(b))?;
    if !(bounds.width() > 0.0 && bounds.height() > 0.0) {
        return None;
    }
    // A page much taller than a card shows its top, as wide as the card.
    let (w, h) = (f64::from(CARD_W - 22.0), f64::from(THUMB_H - 22.0));
    let area = figcraft_geom::Rect::new(bounds.x0, bounds.y0, bounds.x1, bounds.y1.min(bounds.y0 + bounds.width() * h / w * 1.5));
    let scale = (w / area.width()).min(h / area.height()) * f64::from(ctx.pixels_per_point());
    let pix = figcraft_render::render_area(&doc, &frames, area, scale.min(1.0))?;
    let image = crate::render_worker::screen_image(&pix, doc.color_profile);
    let texture = ctx.load_texture(format!("template-thumb-{}", template.id), image, egui::TextureOptions::LINEAR);
    Some(Thumb { texture, page: crate::theme::c32(background) })
}

/// Tests: the templates whose pictures are cached for the light or dark theme.
#[cfg(test)]
pub(crate) fn cached_thumbnails(ctx: &egui::Context, dark: bool) -> Vec<&'static str> {
    let thumbs: Thumbs = ctx.data(|d| d.get_temp(Id::unique("template_thumbs"))).unwrap_or_default();
    thumbs.0.iter().filter(|((_, d), thumb)| *d == dark && thumb.is_some()).map(|((id, _), _)| *id).collect()
}
