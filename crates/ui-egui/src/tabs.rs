//! The desktop tab strip: home, one tab per open file, new tab. In a frameless window it is also
//! the title bar: its empty space drags the window (double-click maximises), and it carries the
//! window buttons; the window's edges resize it.

use egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use figcraft_doc::NodeId;
use serde_json::json;

use crate::a11y::Tip;
use crate::i18n::{tr, trf};
use crate::icons::{self, Icon};
use crate::present::{PresentTab, Presenter};
use crate::theme::{Tokens, regular};
use crate::{FigApp, TitleBar};

pub const HEIGHT: f32 = 40.0;
const MIN_TAB_WIDTH: f32 = 96.0;
const OVERFLOW_WIDTH: f32 = 32.0;
/// Size of the Home, new tab and theme icons, and of a tab's file, live and play marks and the
/// overflow chevron. 20 pt is drawn at 20 pt at 100 % and 200 % display scale (`icons::paint`
/// steps the 16 pt grid by quarters).
const BAR_ICON: f32 = 20.0;
/// Size of the new tab and theme buttons that hold their icons.
const BAR_BUTTON: f32 = 32.0;
/// Size of a tab's close cross.
const CLOSE_ICON: f32 = 12.0;
/// Room kept for a tab's live mark.
const LIVE_MARK_WIDTH: f32 = 26.0;
const OPEN_TIME: f64 = 0.18;

/// Which tabs were open last frame and when the newly opened ones appeared. It is updated in place
/// in egui's memory; it only allocates when the set of tabs changes.
#[derive(Clone, Default)]
struct TabMotion {
    initialized: bool,
    known: Vec<u64>,
    opening: Vec<(u64, f64)>,
}

impl TabMotion {
    /// Track tabs added since the previous frame and expire their animations.
    fn begin_frame(&mut self, current: impl Iterator<Item = u64> + Clone, now: f64, reduce_motion: bool) {
        if !self.known.iter().copied().eq(current.clone()) {
            if self.initialized && !reduce_motion {
                for uid in current.clone().filter(|uid| !self.known.contains(uid)) {
                    self.opening.push((uid, now));
                }
            }
            self.known = current.collect();
        }
        self.initialized = true;
        if reduce_motion {
            self.opening.clear();
        } else {
            let known = &self.known;
            self.opening.retain(|(uid, started)| known.contains(uid) && now - *started < OPEN_TIME);
        }
    }
}

/// The entering tab's progress among `opening` (from [`TabMotion`]), or 1 when it is not animating.
fn open_progress(opening: &[(u64, f64)], uid: u64, now: f64) -> f32 {
    opening.iter().find(|(u, _)| *u == uid).map_or(1.0, |(_, started)| ((now - started) / OPEN_TIME).clamp(0.0, 1.0) as f32)
}

struct TabLayout {
    first: usize,
    widths: Vec<f32>,
    overflow: bool,
}

/// Shrink open tabs before moving the excess into the overflow menu.
fn tab_layout(preferred: &[f32], available: f32, active: Option<usize>) -> TabLayout {
    let count = preferred.len();
    let overflow = count as f32 * MIN_TAB_WIDTH > available;
    let visible = if overflow { ((available - OVERFLOW_WIDTH).max(0.0) / MIN_TAB_WIDTH).floor() as usize } else { count }.min(count);
    let first = active.unwrap_or(0).saturating_sub(visible / 2).min(count - visible);
    let mut widths = preferred[first..first + visible].to_vec();
    let budget = (available - if overflow { OVERFLOW_WIDTH } else { 0.0 }).max(0.0);
    let mut excess = (widths.iter().sum::<f32>() - budget).max(0.0);
    while excess > 0.01 {
        let flexible = widths.iter().filter(|w| **w > MIN_TAB_WIDTH + 0.01).count();
        if flexible == 0 {
            break;
        }
        let share = excess / flexible as f32;
        let mut removed = 0.0;
        for width in &mut widths {
            let shrink = (*width - MIN_TAB_WIDTH).max(0.0).min(share);
            *width -= shrink;
            removed += shrink;
        }
        excess -= removed;
    }
    TabLayout { first, widths, overflow }
}

/// Final document index and insertion marker for a tab dropped among the visible tabs.
fn tab_drop_position(visible: &[(usize, Rect)], from: usize, pointer_x: f32) -> Option<(usize, f32)> {
    let others: Vec<_> = visible.iter().copied().filter(|(index, _)| *index != from).collect();
    let slot = others.partition_point(|(_, rect)| rect.center().x < pointer_x);
    if let Some(&(index, rect)) = others.get(slot) {
        Some((index - usize::from(from < index), rect.min.x))
    } else {
        let &(index, rect) = others.last()?;
        Some((index + usize::from(from > index), rect.max.x))
    }
}

/// Draw the top tab bar: Home, document and presenter tabs, new-tab and window controls,
/// open/close/reorder animation and tab closing, pausing the presenter when going Home.
pub fn tab_bar(app: &mut FigApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let backdrop = app.workspace_backdrop(ui.ctx(), &t);
    let reduce_motion = app.reduce_motion();
    let bar_h = if app.ui.present.is_some() { HEIGHT } else { 54.0 };
    egui::Panel::top("tab_bar").exact_size(bar_h).show_separator_line(false).frame(egui::Frame::NONE.fill(backdrop)).show(ui, |ui| {
        let rect = ui.max_rect();
        let backdrop_ink = backdrop_icon_ink(backdrop, &t);
        let buttons_w = if app.ui.title_bar == TitleBar::Custom { window_buttons(app, ui, rect, backdrop_ink) } else { 0.0 };
        let cap_half = if bar_h >= 50.0 { 19.0 } else { 16.0 };
        let cap_cy = if bar_h >= 50.0 { rect.min.y + 29.0 } else { rect.center().y };
        let cap_y0 = cap_cy - cap_half;
        let cap_y1 = cap_cy + cap_half;
        let start_x = rect.min.x + if app.ui.title_bar == TitleBar::Inset { 76.0 } else { 10.0 };
        let mut x = start_x;
        // Main menu + Home buttons inside top-left capsule (`10 + 22 + 24 = 56` keeps tab X aligned).
        let menu_r = Rect::from_center_size(pos2(x + 11.0, rect.center().y), Vec2::splat(26.0));
        x += 22.0;
        let home_w = home_tab_width();
        let home_x = x;
        x += home_w;
        let document_tabs: Vec<usize> = app.session.docs.iter().enumerate().filter_map(|(i, d)| app.shows(d.uid).then_some(i)).collect();
        let now = ui.input(|input| input.time);
        let motion_id = ui.scope_id().with("tab_motion");
        let current_uids = document_tabs.iter().filter_map(|&i| app.session.docs.get(i).map(|d| d.uid));
        // Cloning `opening` is free while nothing animates (an empty Vec).
        let opening = ui.ctx().data_mut(|data| {
            let motion = data.get_temp_mut_or_default::<TabMotion>(motion_id);
            motion.begin_frame(current_uids, now, reduce_motion);
            motion.opening.clone()
        });
        let preferred: Vec<f32> = document_tabs.iter().map(|&i| preferred_width(app, i)).collect();
        let workspace_chrome = !app.ui.home && app.ui.present.is_none() && !app.ui.narrow;
        let right_bound = if workspace_chrome && rect.width() >= 960.0 && document_tabs.len() <= 5 {
            (rect.center().x - 168.0).max(x + 120.0)
        } else {
            rect.max.x - buttons_w - 70.0
        };
        let room = (right_bound - x - 46.0).max(0.0);
        let present_pref: Vec<f32> = app.ui.presents.iter().map(present_tab_width).collect();
        let present_on = app.ui.present.as_ref().and(app.ui.present_active);
        let active_present = present_on.and_then(|id| app.ui.presents.iter().position(|p| p.id == id));
        let present_layout = tab_layout(&present_pref, present_room(room, &present_pref, !document_tabs.is_empty()), active_present);
        let present_used = present_layout.widths.iter().sum::<f32>() + if present_layout.overflow { OVERFLOW_WIDTH } else { 0.0 };
        let available = (room - present_used).max(0.0);
        let active_tab = document_tabs.iter().position(|&i| i == app.session.active);
        let layout = tab_layout(&preferred, available, active_tab);
        let tabs_total_w: f32 = layout.widths.iter().sum::<f32>()
            + if layout.overflow { OVERFLOW_WIDTH } else { 0.0 }
            + present_layout.widths.iter().sum::<f32>()
            + if present_layout.overflow { OVERFLOW_WIDTH } else { 0.0 };
        let cap_left_end = (x + tabs_total_w + 46.0).min(right_bound);
        let left_cap = Rect::from_min_max(pos2(start_x - 4.0, cap_y0), pos2(cap_left_end, cap_y1));
        crate::theme::paint_liquid_glass(ui.painter(), left_cap, cap_half as u8, &t, reduce_motion, false);

        let mresp = ui.interact(menu_r, ui.scope_id().with("top_main_menu"), Sense::click()).tip(tr("Main menu"));
        if mresp.hovered() || app.ui.main_menu {
            ui.painter().rect_filled(menu_r, CornerRadius::same(10), t.hover);
        }
        icons::paint(ui.painter(), Rect::from_center_size(menu_r.center(), Vec2::splat(16.0)), Icon::Menu, t.icon);
        if mresp.clicked() {
            app.ui.main_menu = !app.ui.main_menu;
        }
        if app.ui.main_menu {
            crate::a11y::popup(&mut app.ui.nav, mresp.id, crate::menus::main_menu_id());
        }
        home_tab(app, ui, &t, home_x, left_cap);

        let mut tab_rects = Vec::with_capacity(layout.widths.len());
        let mut tab_x = x;
        for &width in &layout.widths {
            tab_rects.push(Rect::from_min_size(pos2(tab_x, rect.min.y), vec2(width, rect.height())));
            tab_x += width;
        }
        let mut switch = None;
        let mut close = None;
        // A tab dragged off the strip, or "Open in new window", moves to a window of its own.
        let mut detach = None;
        let mut dragging = None;
        let mut dropped = None;
        let several = !ui.ctx().embed_viewports();
        for (slot, &w) in layout.widths.iter().enumerate() {
            let i = document_tabs[layout.first + slot];
            let d = &app.session.docs[i];
            let active = i == app.session.active && !app.ui.home && app.ui.present.is_none();
            let name = &d.doc.name;
            // In a live session: a mark after the name says whether others get in.
            let live = live_mark(app, d.uid);
            let lost = live_lost(app, d.uid);
            let dirty = d.is_dirty();
            let r = tab_rects[slot];
            let body_r = Rect::from_min_max(r.min, pos2(r.max.x - 32.0, r.max.y));
            let close_r = Rect::from_min_max(body_r.right_top(), r.max);
            let resp = ui.interact(body_r, ui.scope_id().with(("tab", d.uid)), Sense::click_and_drag());
            let cresp = ui.interact(close_r, ui.scope_id().with(("tabclose", d.uid)), Sense::click()).tip(tr("Close tab"));
            match tab_gesture(ui, &resp, rect, several) {
                Some(TabGesture::Detach(p)) => detach = Some((i, Some(p))),
                Some(TabGesture::Drop(px)) => dropped = Some((i, px)),
                Some(TabGesture::Drag(p)) => dragging = Some((i, p)),
                None => {}
            }
            if several {
                crate::right::context_popup(&resp).show(|ui| {
                    if crate::right::menu_item(ui, tr("Open in new window"), "") {
                        detach = Some((i, None));
                        ui.close();
                    }
                });
            }
            let label = if lost { trf("{name}, disconnected from its live session", &[("name", name)]) } else { tab_label(name, live) };
            let resp = if live.is_some() || lost { resp.on_hover_text(&label) } else { resp };
            crate::a11y::tab(&resp, &label, active);
            let progress = open_progress(&opening, d.uid, now);
            let ai_activity = tab_ai_activity(app, d.uid);
            let tab = TabPaint {
                name,
                kind: d.doc.kind,
                rects: [r, close_r],
                width: w,
                state: [active, resp.hovered(), cresp.hovered(), dirty],
                live,
                lost,
                progress,
                ai_activity,
            };
            paint_tab(ui, &t, &tab);
            if cresp.clicked() {
                close = Some(i);
            }
            if resp.clicked() && close.is_none() {
                switch = Some(i);
            }
            if resp.middle_clicked() {
                close = Some(i);
            }
            x += w;
        }
        let visible: Vec<(usize, Rect)> = tab_rects.iter().copied().enumerate().map(|(slot, r)| (document_tabs[layout.first + slot], r)).collect();
        if let Some((from, p)) = dragging
            && (rect.min.y - 12.0..=rect.max.y + 12.0).contains(&p.y)
            && let Some((_, at)) = tab_drop_position(&visible, from, p.x)
        {
            ui.painter().line_segment([pos2(at, rect.min.y + 8.0), pos2(at, rect.max.y - 8.0)], Stroke::new(3.0, t.accent_text));
        }
        let reorder = dropped.and_then(|(from, at)| tab_drop_position(&visible, from, at).map(|(to, _)| (from, to)));
        if layout.overflow {
            let resp = overflow_button(ui, &t, pos2(x, left_cap.min.y + 4.0), "tab_overflow", tr("Open files"));
            switch = doc_overflow_menu(app, &resp, &document_tabs).or(switch);
            x += OVERFLOW_WIDTH;
        }
        let mut to_present = None;
        let mut close_present_tab = None;
        for (tab, &w) in app.ui.presents.iter().skip(present_layout.first).zip(&present_layout.widths) {
            let active = present_on == Some(tab.id);
            let (clicked, closed) =
                present_tab(ui, &t, tab, Rect::from_min_size(pos2(x, left_cap.min.y + 4.0), vec2(w, left_cap.height() - 8.0)), active);
            if clicked && !active {
                to_present = Some(tab.id);
            }
            if closed {
                close_present_tab = Some(tab.id);
            }
            x += w;
        }
        if present_layout.overflow {
            let resp = overflow_button(ui, &t, pos2(x, left_cap.min.y + 4.0), "present_overflow", tr("Open presentations"));
            to_present = present_overflow_menu(app, &resp, present_on).or(to_present);
            x += OVERFLOW_WIDTH;
        }
        // New tab inside the left pill.
        let nr = Rect::from_center_size(pos2(x + 22.0, rect.center().y), Vec2::splat(BAR_BUTTON));
        let nresp = ui.interact(nr, ui.scope_id().with("newtab"), Sense::click()).tip(crate::shortcuts::tip(tr("New design file"), "file.new"));
        if nresp.hovered() {
            ui.painter().rect_filled(nr, CornerRadius::same(10), t.hover);
        }
        icons::paint(ui.painter(), Rect::from_center_size(nr.center(), Vec2::splat(16.0)), Icon::Plus, t.icon);
        if nresp.clicked() {
            pause_present(app);
            app.run("file.new", json!({}));
            app.ui.home = false;
        }
        let theme_r = theme_toggle(app, ui, &t, rect, buttons_w, backdrop_ink);
        top_bar_capsules_and_drag(app, ui, &t, rect, left_cap, theme_r, workspace_chrome, reduce_motion);
        apply_tab_bar_actions(app, ui, switch, close_present_tab, to_present, detach, reorder, close, !opening.is_empty());
    });
}

#[allow(clippy::too_many_arguments)]
fn apply_tab_bar_actions(
    app: &mut FigApp,
    ui: &Ui,
    switch: Option<usize>,
    close_present_tab: Option<u64>,
    to_present: Option<u64>,
    detach: Option<(usize, Option<egui::Pos2>)>,
    reorder: Option<(usize, usize)>,
    close: Option<usize>,
    animating: bool,
) {
    if let Some(i) = switch {
        pause_present(app);
        app.run("doc.switch", json!({"index": i}));
        app.ui.home = false;
    }
    if let Some(id) = close_present_tab {
        close_present(app, id);
    } else if let Some(id) = to_present {
        show_present(app, id);
    }
    if let Some((i, at)) = detach {
        detach_tab(app, ui, i, at);
    }
    if let Some((from, to)) = reorder
        && from != to
    {
        app.run("file.moveTab", json!({"from": from, "to": to}));
    }
    if let Some(i) = close {
        close_tab(app, ui, i);
    }
    if animating {
        ui.ctx().request_repaint();
    }
}

/// Lay out top-center mode capsule, top-right actions capsule, and window-drag regions.
#[allow(clippy::too_many_arguments)]
fn top_bar_capsules_and_drag(
    app: &mut FigApp,
    ui: &mut Ui,
    t: &Tokens,
    rect: Rect,
    left_cap: Rect,
    theme_r: Rect,
    workspace_chrome: bool,
    reduce_motion: bool,
) {
    let mut used_ranges: Vec<(f32, f32)> = vec![(rect.min.x, left_cap.max.x)];
    if workspace_chrome {
        if let Some(rc) = top_right_actions_capsule(app, ui, t, rect, left_cap.max.x, theme_r.min.x - 10.0, reduce_motion) {
            if let Some(cc) = top_center_mode_capsule(app, ui, t, rect, left_cap.max.x + 12.0, rc.min.x - 12.0, reduce_motion) {
                used_ranges.push((cc.min.x, cc.max.x));
            }
            used_ranges.push((rc.min.x, theme_r.min.x));
        } else if let Some(cc) = top_center_mode_capsule(app, ui, t, rect, left_cap.max.x + 12.0, theme_r.min.x - 12.0, reduce_motion) {
            used_ranges.push((cc.min.x, cc.max.x));
        }
    }
    if app.ui.title_bar == TitleBar::Native {
        return;
    }
    used_ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut cursor = left_cap.max.x;
    let mut slot = 0usize;
    for (a, b) in used_ranges.into_iter().skip(1) {
        if a > cursor {
            drag_free_space(ui, rect, cursor, a, slot);
            slot += 1;
        }
        cursor = cursor.max(b);
    }
    if theme_r.min.x > cursor {
        drag_free_space(ui, rect, cursor, theme_r.min.x, slot);
    }
}

/// Home-screen single-bar window chrome: renders theme toggle, custom window buttons, and
/// (when open documents exist) compact tab pills + `+` next to the `sycnUI` brand so Home never
/// stacks a second header bar on top of its navigation bar.
pub(crate) fn home_top_chrome(app: &mut FigApp, ui: &mut Ui, t: &Tokens, bar: Rect) -> (f32, f32) {
    let backdrop_ink = backdrop_icon_ink(t.canvas, t);
    let buttons_w = if app.ui.title_bar == TitleBar::Custom { window_buttons(app, ui, bar, backdrop_ink) } else { 0.0 };
    let theme_r = theme_toggle(app, ui, t, bar, buttons_w, backdrop_ink);
    let right_bound = theme_r.min.x - 10.0;

    let mut x = bar.min.x + 96.0;
    let document_tabs: Vec<usize> = app.session.docs.iter().enumerate().filter_map(|(i, d)| app.shows(d.uid).then_some(i)).collect();
    if !document_tabs.is_empty() && x + 120.0 < right_bound {
        let mut switch = None;
        let max_tabs = 2usize;
        let shown: Vec<usize> = document_tabs.iter().copied().take(max_tabs).collect();
        let tab_w = ((right_bound - x - 44.0).min(shown.len() as f32 * 120.0) / shown.len() as f32).max(64.0);
        for &i in &shown {
            let d = &app.session.docs[i];
            let r = Rect::from_center_size(pos2(x + tab_w / 2.0, bar.center().y), vec2(tab_w - 4.0, 28.0));
            let resp = ui.interact(r, ui.scope_id().with(("home_tab", d.uid)), Sense::click());
            crate::a11y::tab(&resp, &d.doc.name, false);
            ui.painter().rect_filled(r, CornerRadius::same(14), if resp.hovered() { t.hover } else { t.field });
            ui.painter().rect_stroke(r, CornerRadius::same(14), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
            icons::paint(
                ui.painter(),
                Rect::from_center_size(pos2(r.min.x + 14.0, r.center().y), Vec2::splat(13.0)),
                icons::file_mark(d.doc.kind),
                t.accent_text,
            );
            crate::bidi::paint_name(
                ui.painter(),
                pos2(r.min.x + 26.0, r.center().y),
                &d.doc.name,
                regular(11.0),
                t.text,
                (r.width() - 34.0).max(0.0),
            );
            if resp.clicked() {
                switch = Some(i);
            }
            x += tab_w;
        }
        let nr = Rect::from_center_size(pos2(x + 14.0, bar.center().y), Vec2::splat(26.0));
        let nresp = ui.interact(nr, ui.scope_id().with("home_newtab"), Sense::click()).tip(crate::shortcuts::tip(tr("New design file"), "file.new"));
        if nresp.hovered() {
            ui.painter().rect_filled(nr, CornerRadius::same(13), t.hover);
        }
        icons::paint(ui.painter(), Rect::from_center_size(nr.center(), Vec2::splat(14.0)), Icon::Plus, t.icon);
        if nresp.clicked() {
            app.run("file.new", json!({}));
            app.ui.home = false;
        }
        x += 34.0;
        if let Some(i) = switch {
            app.run("doc.switch", json!({"index": i}));
            app.ui.home = false;
        }
    }
    if app.ui.title_bar == TitleBar::Custom && right_bound > x {
        drag_free_space(ui, bar, x, right_bound, 0);
    }
    (x, right_bound)
}

/// Top-Center Liquid Glass mode capsule: `Design | Prototype | Dev Mode`.
fn top_center_mode_capsule(app: &mut FigApp, ui: &mut Ui, t: &Tokens, bar: Rect, min_x: f32, max_x: f32, reduce_motion: bool) -> Option<Rect> {
    let modes = [(crate::RightTab::Design, tr("Design")), (crate::RightTab::Prototype, tr("Prototype")), (crate::RightTab::Inspect, "Dev Mode")];
    let pad = 6.0;
    let gap = 5.0;
    let mut widths = [0.0f32; 3];
    for (idx, (_, label)) in modes.iter().enumerate() {
        let g = ui.painter().layout_no_wrap((*label).to_owned(), crate::theme::semibold(12.0), t.text);
        widths[idx] = g.size().x + 30.0;
    }
    let total_w = widths.iter().sum::<f32>() + gap * 2.0 + pad * 2.0;
    let cap_h = 38.0;
    let cap_cy = if bar.height() >= 50.0 { bar.min.y + 29.0 } else { bar.center().y };
    let cap = Rect::from_center_size(pos2(bar.center().x, cap_cy), vec2(total_w, cap_h));
    if cap.min.x < min_x || cap.max.x > max_x {
        return None;
    }
    crate::theme::paint_liquid_glass(ui.painter(), cap, 19, t, reduce_motion, false);

    let mut x = cap.min.x + pad;
    let cy = cap.center().y;
    for (idx, (tab, label)) in modes.iter().enumerate() {
        let w = widths[idx];
        let r = Rect::from_min_size(pos2(x, cy - 15.0), vec2(w, 30.0));
        let active = app.ui.right_tab == *tab || (app.ui.right_tab == crate::RightTab::Chat && app.ui.property_tab == *tab);
        let resp = ui.interact(r, ui.scope_id().with(("top_mode", idx)), Sense::click()).on_hover_text(*label);
        crate::a11y::tab(&resp, label, active);
        if active {
            ui.painter().rect_filled(r, CornerRadius::same(14), t.accent);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, CornerRadius::same(14), t.hover);
        }
        let col = if active {
            t.accent_on
        } else if resp.hovered() {
            t.text
        } else {
            t.text_secondary
        };
        ui.painter().text(r.center(), Align2::CENTER_CENTER, *label, crate::theme::semibold(12.0), col);
        if resp.clicked() {
            app.ui.property_tab = *tab;
            if *tab == crate::RightTab::Design && app.session.tool.tool == figcraft_engine::ToolId::Pencil {
                app.run("tool.set", json!({"tool": "move"}));
            }
            if app.ui.right_tab != *tab {
                crate::proto_panel::open_editor(ui.ctx(), None);
            }
            app.ui.right_tab = *tab;
        }
        x += w + gap;
    }
    Some(cap)
}

/// Top-Right Liquid Glass action capsule: `Avatars | ▶ Present | Export | Share`.
fn top_right_actions_capsule(app: &mut FigApp, ui: &mut Ui, t: &Tokens, bar: Rect, min_x: f32, max_x: f32, reduce_motion: bool) -> Option<Rect> {
    let share_g = ui.painter().layout_no_wrap(tr("Share").to_owned(), crate::theme::semibold(12.0), t.accent_on);
    let share_w = (share_g.size().x + 32.0).max(70.0);
    let export_g = ui.painter().layout_no_wrap(tr("Export").to_owned(), regular(12.0), t.text);
    let export_w = export_g.size().x + 24.0;
    let play_w = 46.0;
    let people_w = 46.0;
    let total_w = 12.0 + people_w + play_w + 6.0 + export_w + 8.0 + share_w + 6.0;
    if max_x - total_w < min_x + 12.0 {
        return None;
    }
    let cap_cy = if bar.height() >= 50.0 { bar.min.y + 29.0 } else { bar.center().y };
    let cap = Rect::from_min_size(pos2(max_x - total_w, cap_cy - 19.0), vec2(total_w, 38.0));
    crate::theme::paint_liquid_glass(ui.painter(), cap, 19, t, reduce_motion, false);

    let cy = cap.center().y;
    let share_r = Rect::from_min_size(pos2(cap.max.x - 5.0 - share_w, cy - 15.0), vec2(share_w, 30.0));
    let sresp = ui.interact(share_r, ui.scope_id().with("share"), Sense::click()).tip(tr("Share: live session, export"));
    ui.painter().rect_filled(share_r, CornerRadius::same(15), if sresp.hovered() { t.accent_hover } else { t.accent });
    ui.painter().galley(share_r.center() - share_g.size() / 2.0, share_g, t.accent_on);
    crate::live::share_popover(app, &sresp);

    let exp_r = Rect::from_min_size(pos2(share_r.min.x - 6.0 - export_w, cy - 15.0), vec2(export_w, 30.0));
    let eresp = ui.interact(exp_r, ui.scope_id().with("top_export"), Sense::click()).tip(crate::shortcuts::tip(tr("Export"), "file.export"));
    if eresp.hovered() {
        ui.painter().rect_filled(exp_r, CornerRadius::same(14), t.hover);
    }
    ui.painter().galley(exp_r.center() - export_g.size() / 2.0, export_g, if eresp.hovered() { t.text } else { t.text_secondary });
    if eresp.clicked() {
        app.run("file.export", json!({}));
    }

    let play_r = Rect::from_min_size(pos2(exp_r.min.x - 6.0 - play_w, cy - 14.0), vec2(play_w, 28.0));
    let (tri_r, chev_r) = (
        Rect::from_min_max(play_r.min, pos2(play_r.max.x - 14.0, play_r.max.y)),
        Rect::from_min_max(pos2(play_r.max.x - 14.0, play_r.min.y), play_r.max),
    );
    let present_keys = crate::toolbar::pretty_shortcut(crate::shortcuts::shortcut("proto.present").unwrap_or(""));
    let presp = ui.interact(tri_r, ui.scope_id().with("play"), Sense::click()).tip(format!("{}  {present_keys}", tr("Present")));
    let mresp = ui.interact(chev_r, ui.scope_id().with("play_menu"), Sense::click()).tip(tr("Present or preview"));
    if presp.hovered() || mresp.hovered() {
        ui.painter().rect_filled(play_r, CornerRadius::same(12), t.hover);
    }
    let c = play_r.center() - vec2(6.0, 0.0);
    ui.painter().add(egui::Shape::closed_line(vec![c + vec2(-4.0, -5.5), c + vec2(5.5, 0.0), c + vec2(-4.0, 5.5)], Stroke::new(1.4, t.icon)));
    icons::paint(ui.painter(), Rect::from_center_size(play_r.center() + vec2(10.0, 0.0), vec2(9.0, 9.0)), Icon::Chevron, t.icon_secondary);
    if people_w > 0.0 {
        crate::live::people_bar(app, ui, Rect::from_min_max(pos2(cap.min.x + 8.0, cap.min.y), pos2(play_r.min.x - 4.0, cap.max.y)));
    }
    if presp.clicked() {
        app.run("proto.present", json!({}));
    }
    crate::right::menu_popup(&mresp).width(200.0).show(|ui| {
        if crate::right::menu_item(ui, tr("Present"), &present_keys) {
            app.run("proto.present", json!({}));
            ui.close();
        }
        let (label, cmd) = if app.ui.preview.is_some() { (tr("Close preview"), "proto.closePreview") } else { (tr("Preview"), "proto.preview") };
        if crate::right::menu_item(ui, label, "") {
            app.run(cmd, json!({}));
            ui.close();
        }
    });
    Some(cap)
}

/// The chevron button at `at` that opens a menu of the tabs that did not fit.
fn overflow_button(ui: &mut Ui, t: &Tokens, at: egui::Pos2, salt: &str, label: &'static str) -> egui::Response {
    let r = Rect::from_min_size(at, vec2(OVERFLOW_WIDTH, HEIGHT));
    let resp = ui.interact(r, ui.scope_id().with(salt), Sense::click()).tip(label);
    crate::a11y::menu_button(&resp, label, crate::a11y::menu_open(&resp));
    if resp.hovered() {
        ui.painter().rect_filled(r, CornerRadius::ZERO, t.hover);
    }
    icons::paint(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(BAR_ICON)), Icon::Chevron, t.icon);
    resp
}

/// Only the free space between `from_x` and `to_x` drags the window (a full-bar drag target would
/// steal tab drags); double click maximizes.
fn drag_free_space(ui: &mut Ui, rect: Rect, from_x: f32, to_x: f32, slot: usize) {
    if from_x >= to_x {
        return;
    }
    let free = Rect::from_min_max(pos2(from_x, rect.min.y), pos2(to_x, rect.max.y));
    let drag = ui.interact(free, ui.scope_id().with(("titlebar_drag", slot)), Sense::click_and_drag());
    if drag.drag_started() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if drag.double_clicked() {
        let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
    }
}

/// Closes tab `i`: with unsaved changes it asks first (Don't Save / Cancel / Save), and Alt held
/// drops them without asking.
fn close_tab(app: &mut FigApp, ui: &Ui, i: usize) {
    // A branch tab's edits live on in its main file: closing it loses nothing.
    let dirty = app.session.docs.get(i).is_some_and(|d| d.is_dirty() && d.branch_of.is_none());
    if dirty && ui.input(|inp| inp.modifiers.alt) {
        app.run("file.close", json!({"index": i, "force": true}));
    } else {
        crate::windows::ask_close_tab(app, i);
    }
}

fn home_tab_width() -> f32 {
    24.0
}

/// The Home tab inside the top-left capsule; returns its width.
fn home_tab(app: &mut FigApp, ui: &mut Ui, t: &Tokens, x: f32, cap: Rect) -> f32 {
    let w = home_tab_width();
    let hr = Rect::from_center_size(pos2(x + w / 2.0, cap.center().y), vec2(w, 26.0));
    let hresp = ui.interact(hr, ui.scope_id().with("home"), Sense::click()).tip(tr("Home"));
    let home_active = (app.ui.home || !app.has_files()) && app.ui.present.is_none();
    crate::a11y::tab(&hresp, tr("Home"), home_active);
    if home_active {
        ui.painter().rect_filled(hr, CornerRadius::same(13), t.selected_row);
    } else if hresp.hovered() {
        ui.painter().rect_filled(hr, CornerRadius::same(13), t.hover);
    }
    icons::paint(ui.painter(), Rect::from_center_size(hr.center(), Vec2::splat(16.0)), Icon::Home, t.icon);
    if hresp.clicked() {
        pause_present(app);
        app.ui.home = true;
    }
    w
}

/// Foreground icon colour that stays legible over the unified canvas backdrop regardless of UI theme.
fn backdrop_icon_ink(backdrop: Color32, t: &Tokens) -> Color32 {
    let lum = 0.2126 * f32::from(backdrop.r()) + 0.7152 * f32::from(backdrop.g()) + 0.0722 * f32::from(backdrop.b());
    if lum < 128.0 { Color32::from_rgb(0xF4, 0xF4, 0xF5) } else { t.icon }
}

/// The theme toggle, left of the window buttons; returns its rect.
fn theme_toggle(app: &mut FigApp, ui: &mut Ui, t: &Tokens, rect: Rect, buttons_w: f32, ink: Color32) -> Rect {
    let theme_r = Rect::from_center_size(pos2(rect.max.x - buttons_w - 26.0, rect.center().y), Vec2::splat(BAR_BUTTON));
    let tresp = ui.interact(theme_r, ui.scope_id().with("theme"), Sense::click()).tip(tr("Toggle light/dark theme"));
    if tresp.hovered() {
        ui.painter().rect_filled(theme_r, CornerRadius::same(5), t.hover);
    }
    icons::paint(
        ui.painter(),
        Rect::from_center_size(theme_r.center(), Vec2::splat(BAR_ICON)),
        if app.ui.dark { Icon::Sun } else { Icon::Moon },
        ink,
    );
    if tresp.clicked() {
        let cmd = if app.ui.dark { "view.themeLight" } else { "view.themeDark" };
        app.run(cmd, json!({}));
    }
    theme_r
}

/// What a drag on a document tab is doing.
enum TabGesture {
    /// Released far off the strip: the tab moves to a window of its own, at this point.
    Detach(egui::Pos2),
    /// Released on the strip, at this x.
    Drop(f32),
    /// Still dragging, at this point.
    Drag(egui::Pos2),
}

/// The drag on a tab body `resp` in the tab bar `rect`, if any.
fn tab_gesture(ui: &Ui, resp: &egui::Response, rect: Rect, several: bool) -> Option<TabGesture> {
    if !(resp.dragged() || resp.drag_stopped()) {
        return None;
    }
    let p = ui.input(|inp| inp.pointer.latest_pos())?;
    if !resp.drag_stopped() {
        return Some(TabGesture::Drag(p));
    }
    if several && (p.y - rect.center().y).abs() > HEIGHT * 2.0 {
        Some(TabGesture::Detach(p))
    } else if (rect.min.y - 12.0..=rect.max.y + 12.0).contains(&p.y) {
        Some(TabGesture::Drop(p.x))
    } else {
        None
    }
}

/// The menu of document tabs that did not fit: the one picked.
fn doc_overflow_menu(app: &FigApp, resp: &egui::Response, document_tabs: &[usize]) -> Option<usize> {
    let mut switch = None;
    crate::right::menu_popup(resp).show(|ui| {
        egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
            for &i in document_tabs {
                let Some(d) = app.session.docs.get(i) else { continue };
                let on = i == app.session.active && !app.ui.home && app.ui.present.is_none();
                let label = if d.is_dirty() { format!("{} •", d.doc.name) } else { d.doc.name.clone() };
                if crate::right::menu_check(ui, on, &label, "") {
                    switch = Some(i);
                    ui.close();
                }
            }
        });
    });
    switch
}

/// The menu of presentation tabs that did not fit: the one picked (not the one already shown).
fn present_overflow_menu(app: &FigApp, resp: &egui::Response, present_on: Option<u64>) -> Option<u64> {
    let mut to_present = None;
    crate::right::menu_popup(resp).show(|ui| {
        egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
            for tab in &app.ui.presents {
                let on = present_on == Some(tab.id);
                if crate::right::menu_check(ui, on, &present_tab_name(tab), "") {
                    if !on {
                        to_present = Some(tab.id);
                    }
                    ui.close();
                }
            }
        });
    });
    to_present
}

/// Moves tab `i` to a window of its own; `at` is where the pointer let go, in the tab bar.
fn detach_tab(app: &mut FigApp, ui: &Ui, i: usize, at: Option<egui::Pos2>) {
    // Where the pointer let go, on the screen.
    let at = at.and_then(|p| ui.input(|inp| inp.viewport().inner_rect).map(|r| r.min + p.to_vec2() - vec2(60.0, HEIGHT / 2.0)));
    if let Err(e) = crate::windows::open(app, ui.ctx(), Some(i), None, at) {
        app.toast(e);
    }
}

/// How wide document tab `i` wants to be: its name, the live mark and the unsaved dot.
fn preferred_width(app: &FigApp, i: usize) -> f32 {
    let d = &app.session.docs[i];
    let mark_w = if live_mark(app, d.uid).is_some() || live_lost(app, d.uid) { LIVE_MARK_WIDTH } else { 0.0 };
    let dot_w = if d.is_dirty() && mark_w > 0.0 { 12.0 } else { 0.0 };
    (regular(12.0).size * 0.6 * d.doc.name.chars().count() as f32 + 64.0 + mark_w + dot_w).clamp(120.0, 220.0)
}

/// A tab's accessible name: `name`, and in a live session whether others get in.
fn tab_label(name: &str, live: Option<bool>) -> String {
    match live {
        Some(true) => trf("{name}, in a live session", &[("name", &name)]),
        Some(false) => trf("{name}, online, open only to you", &[("name", &name)]),
        None => name.to_string(),
    }
}

/// Whether another tab's AI chat is running in the background (`Some(true)`) or has an unread reply (`Some(false)`).
fn tab_ai_activity(app: &FigApp, uid: u64) -> Option<bool> {
    if app.ui.chat.background_streamings.contains_key(&uid) {
        Some(true)
    } else if app.ui.chat.unread_tabs.contains(&uid) {
        Some(false)
    } else {
        None
    }
}

/// What to draw for one document tab.
struct TabPaint<'a> {
    name: &'a str,
    kind: figcraft_doc::FileKind,
    /// The tab, and its close target.
    rects: [Rect; 2],
    width: f32,
    /// [active, body hovered, close hovered, unsaved changes].
    state: [bool; 4],
    /// In a live session: whether others get in.
    live: Option<bool>,
    /// Disconnected from its live session.
    lost: bool,
    /// How far the opening animation is (0..=1).
    progress: f32,
    /// `Some(true)` = AI running in background, `Some(false)` = unread AI reply, `None` = idle.
    ai_activity: Option<bool>,
}

/// Draws a document tab: background, icon, name, live mark, unsaved dot and close button.
fn paint_tab(ui: &Ui, t: &Tokens, tab: &TabPaint) {
    let TabPaint { name, kind, rects: [r, close_r], width: w, state: [active, hovered, close_hovered, dirty], live, lost, progress, ai_activity } =
        *tab;
    let mark_w = if live.is_some() || lost { LIVE_MARK_WIDTH } else { 0.0 };
    let paint_r = r.translate(vec2(-28.0 * (1.0 - progress).powi(2), 0.0));
    let painter = ui.painter().with_clip_rect(r);
    if active {
        painter.rect_filled(paint_r.shrink2(vec2(3.0, 12.0)), CornerRadius::same(14), t.tab_active.linear_multiply(progress));
        painter.rect_stroke(
            paint_r.shrink2(vec2(3.0, 12.0)),
            CornerRadius::same(14),
            Stroke::new(1.0, t.border.linear_multiply(progress)),
            egui::StrokeKind::Inside,
        );
    } else if hovered || close_hovered {
        painter.rect_filled(paint_r.shrink2(vec2(3.0, 12.0)), CornerRadius::same(14), t.hover.linear_multiply(progress));
    }
    icons::paint(
        &painter,
        Rect::from_center_size(pos2(paint_r.min.x + 17.0, paint_r.center().y), Vec2::splat(16.0)),
        icons::file_mark(kind),
        t.accent_text.linear_multiply(progress),
    );
    if let Some(running) = ai_activity {
        let dot_col = if running {
            let pulse = 0.55 + 0.45 * (ui.input(|i| i.time) as f32 * 4.0).sin().abs();
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
            t.accent.gamma_multiply(pulse)
        } else {
            t.accent
        };
        painter.circle_filled(pos2(paint_r.min.x + 23.0, paint_r.center().y - 6.0), 3.2, dot_col.linear_multiply(progress));
    }
    // The unsaved-changes dot follows the name on screen, whichever way the name reads.
    let shown = crate::bidi::paint_name(
        &painter,
        pos2(paint_r.min.x + 32.0, paint_r.center().y),
        name,
        regular(12.0),
        t.text.linear_multiply(progress),
        (w - mark_w - if dirty { 72.0 } else { 60.0 }).max(0.0),
    );
    let at = Rect::from_center_size(pos2(paint_r.max.x - 42.0, paint_r.center().y), Vec2::splat(BAR_ICON));
    if lost {
        icons::paint(&painter, at, Icon::LiveDisconnected, t.danger.linear_multiply(progress));
    } else if let Some(shared) = live {
        icons::paint(&painter, at, crate::online::mark(shared), if shared { t.success } else { t.icon_secondary }.linear_multiply(progress));
    }
    if dirty {
        painter.text(pos2(shown.max.x + 4.0, paint_r.center().y), Align2::LEFT_CENTER, "•", regular(12.0), t.text.linear_multiply(progress));
    }
    let cr = Rect::from_center_size(close_r.center() + vec2(paint_r.min.x - r.min.x, 0.0), Vec2::splat(20.0));
    // The close target never overlaps the draggable body, including on inactive tabs.
    if hovered || close_hovered || active {
        if close_hovered {
            painter.rect_filled(cr, CornerRadius::same(4), t.pressed.linear_multiply(progress));
        }
        icons::paint(&painter, Rect::from_center_size(cr.center(), Vec2::splat(CLOSE_ICON)), Icon::Close, t.icon_secondary.linear_multiply(progress));
    }
}

/// One presentation tab in `r`: whether it was clicked and whether it was closed (its X or a
/// middle click).
fn present_tab(ui: &mut Ui, t: &Tokens, tab: &PresentTab, r: Rect, active: bool) -> (bool, bool) {
    let label = present_tab_name(tab);
    let body_r = Rect::from_min_max(r.min, pos2(r.max.x - 32.0, r.max.y));
    let close_r = Rect::from_min_max(body_r.right_top(), r.max);
    let resp = ui.interact(body_r, ui.scope_id().with(("presentation_tab", tab.id)), Sense::click()).tip(tr("Present"));
    let cresp = ui.interact(close_r, ui.scope_id().with(("presentation_close", tab.id)), Sense::click()).tip(tr("Close preview"));
    crate::a11y::tab(&resp, &label, active);
    let hovered = resp.hovered() || cresp.hovered();
    if active {
        ui.painter().rect_filled(r, CornerRadius::ZERO, t.tab_active);
    } else if hovered {
        ui.painter().rect_filled(r, CornerRadius::ZERO, t.hover);
    }
    icons::paint(ui.painter(), Rect::from_center_size(pos2(r.min.x + 19.0, r.center().y), Vec2::splat(BAR_ICON)), Icon::Play, t.icon);
    crate::bidi::paint_name(ui.painter(), pos2(r.min.x + 34.0, r.center().y), &label, regular(12.0), t.text, r.width() - 62.0);
    if hovered || active {
        let cr = Rect::from_center_size(close_r.center(), Vec2::splat(20.0));
        if cresp.hovered() {
            ui.painter().rect_filled(cr, CornerRadius::same(4), t.pressed);
        }
        icons::paint(ui.painter(), Rect::from_center_size(cr.center(), Vec2::splat(CLOSE_ICON)), Icon::Close, t.icon_secondary);
    }
    let closed = cresp.clicked() || resp.middle_clicked() || cresp.middle_clicked();
    (resp.clicked(), closed)
}

/// The part of the strip's free `room` the presentation tabs may use: all they want, but at most
/// half of it while file tabs share the strip, so they shrink or overflow before covering controls.
fn present_room(room: f32, preferred: &[f32], files: bool) -> f32 {
    preferred.iter().sum::<f32>().min(if files { room / 2.0 } else { room })
}

fn present_tab_width(tab: &PresentTab) -> f32 {
    (regular(12.0).size * 0.6 * present_tab_name(tab).chars().count() as f32 + 64.0).clamp(140.0, 260.0)
}

/// "file - page", or the file alone when the page has no name.
fn present_tab_name(tab: &PresentTab) -> String {
    if tab.page_name.is_empty() { tab.file.clone() } else { format!("{} - {}", tab.file, tab.page_name) }
}

/// The presentation tabs for `ui.inspect`: each one's name and whether it is on screen.
pub fn present_tabs_inspect(app: &FigApp) -> serde_json::Value {
    let on_screen = |id| app.ui.present.is_some() && app.ui.present_active == Some(id);
    app.ui.presents.iter().map(|t| json!({"name": present_tab_name(t), "active": on_screen(t.id)})).collect()
}

/// The presenter on screen, else the paused one of the active presentation tab.
pub fn shown_or_paused(app: &FigApp) -> Option<&Presenter> {
    app.ui.present.as_ref().or_else(|| {
        let id = app.ui.present_active?;
        app.ui.presents.iter().find(|t| t.id == id)?.pres.as_ref()
    })
}

/// The index of the open file with `uid`, when a file tab shows it.
fn owner(app: &FigApp, uid: u64) -> Option<usize> {
    app.session.docs.iter().position(|d| d.uid == uid && app.shows(uid))
}

/// The presentation on screen plays the file in front (or no tab holds it). Only then may it read
/// and change that file.
pub fn present_owner_active(app: &FigApp) -> bool {
    let Some(tab) = app.ui.present_active.and_then(|id| app.ui.presents.iter().find(|t| t.id == id)) else { return true };
    owner(app, tab.doc_uid).is_some_and(|i| i == app.session.active)
}

/// Puts the presenter on screen back into its tab, where it keeps its state.
fn pause_present(app: &mut FigApp) {
    let Some(p) = app.ui.present.take() else { return };
    let id = app.ui.present_active;
    if let Some(t) = app.ui.presents.iter_mut().find(|t| Some(t.id) == id) {
        t.pres = Some(p);
    }
}

/// Presents from `start`: the tab of its page in this file shows again (from `start` when that
/// changed), else a new tab opens.
pub fn open_present(app: &mut FigApp, start: NodeId) {
    let Ok(ds) = app.session.ds() else { return };
    let (uid, path) = (ds.uid, ds.path.clone());
    let page = ds.doc.page_of(start).unwrap_or(ds.page);
    let file = ds.doc.name.clone();
    let page_name = ds.doc.node(page).map(|n| n.name.clone()).unwrap_or_default();
    let mut pres = Presenter::new(start);
    pres.view = app.ui.present_view;
    let same = |t: &&PresentTab| t.page == page && (t.doc_uid == uid || (path.is_some() && t.path == path));
    if let Some(id) = app.ui.presents.iter().find(same).map(|t| t.id) {
        show_present(app, id);
        if app.ui.present.as_ref().is_some_and(|p| p.start() != start) {
            app.ui.present = Some(pres);
        }
        return;
    }
    pause_present(app);
    let id = app.ui.present_next;
    app.ui.present_next += 1;
    app.ui.presents.push(PresentTab { id, pres: None, doc_uid: uid, path, page, file, page_name });
    app.ui.present = Some(pres);
    app.ui.present_active = Some(id);
    app.ui.home = false;
}

/// Brings tab `id` to the front and its file too, when that file is open.
fn show_present(app: &mut FigApp, id: u64) {
    app.ui.home = false;
    if app.ui.present.is_some() && app.ui.present_active == Some(id) {
        return;
    }
    pause_present(app);
    let Some(tab) = app.ui.presents.iter_mut().find(|t| t.id == id) else { return };
    let Some(p) = tab.pres.take() else { return };
    let uid = tab.doc_uid;
    if let Some(i) = owner(app, uid).filter(|i| *i != app.session.active) {
        app.run("doc.switch", json!({"index": i}));
    }
    app.ui.present = Some(p);
    app.ui.present_active = Some(id);
}

/// Closes tab `id`. If it was on screen, its file comes to the front, or Home when it is closed.
pub fn close_present(app: &mut FigApp, id: u64) {
    let Some(k) = app.ui.presents.iter().position(|t| t.id == id) else { return };
    let tab = app.ui.presents.remove(k);
    if app.ui.present_active != Some(id) {
        return;
    }
    app.ui.present_active = None;
    if app.ui.present.take().is_none() {
        return;
    }
    match owner(app, tab.doc_uid) {
        Some(i) => {
            if i != app.session.active {
                app.run("doc.switch", json!({"index": i}));
            }
            app.ui.home = false;
        }
        None => app.ui.home = true,
    }
}

/// A file that opens again has a new uid. Find it by its path to give its tabs back.
pub fn relink_presents(app: &mut FigApp) {
    let docs = &app.session.docs;
    for t in &mut app.ui.presents {
        let found = docs.iter().find(|d| d.uid == t.doc_uid).or_else(|| docs.iter().find(|d| t.path.is_some() && d.path == t.path));
        if let Some(d) = found {
            t.doc_uid = d.uid;
            t.path = d.path.clone();
            t.file = d.doc.name.clone();
            if let Some(n) = d.doc.node(t.page) {
                t.page_name = n.name.clone();
            }
        }
    }
}

/// What the tab of document `uid` says about its live session: others get in (`true`: a session
/// this app hosts or joined, a file shared online), only you do (`false`: a file of yours on a
/// server, not shared now), or it has none.
pub fn live_mark(app: &FigApp, uid: u64) -> Option<bool> {
    let live = app.session.live_of(uid);
    live.shared().filter(|_| live.doc_uid == Some(uid))
}

/// Document `uid` is a live session's whose connection is gone: what happens in it reaches no one.
pub fn live_lost(app: &FigApp, uid: u64) -> bool {
    let live = app.session.live_of(uid);
    live.disconnected() && live.doc_uid == Some(uid)
}

/// Minimise, maximise/restore and close at the right end of the title bar; returns their width.
fn window_buttons(app: &mut FigApp, ui: &mut Ui, bar: Rect, ink: Color32) -> f32 {
    const W: f32 = 46.0;
    let t = Tokens::get(ui.ctx());
    let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
    let buttons = [
        (Icon::WinMinimize, tr("Minimize"), egui::ViewportCommand::Minimized(true)),
        (
            if max { Icon::WinRestore } else { Icon::WinMaximize },
            if max { tr("Restore") } else { tr("Maximize") },
            egui::ViewportCommand::Maximized(!max),
        ),
        (Icon::Close, tr("Close"), egui::ViewportCommand::Close),
    ];
    for (k, (icon, tip, cmd)) in buttons.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(bar.max.x - W * (3 - k) as f32, bar.min.y), vec2(W, bar.height()));
        let resp = ui.interact(r, ui.scope_id().with(("window_button", k)), Sense::click()).tip(tip);
        let close = k == 2;
        let mut col = ink;
        if resp.hovered() {
            // Closing turns the button red, the others take the hover tint.
            let fill = if close { Color32::from_rgb(0xE8, 0x11, 0x23) } else { t.hover };
            ui.painter().rect_filled(r, CornerRadius::ZERO, fill);
            if close {
                col = Color32::WHITE;
            }
        }
        icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(14.0, 14.0)), icon, col);
        if resp.clicked() {
            if close {
                crate::windows::request_close(app, ui.ctx());
            } else {
                ui.ctx().send_viewport_cmd(cmd);
            }
        }
    }
    W * 3.0
}

/// Invisible strips along a frameless window's edges and corners that resize it.
pub fn resize_edges(ctx: &egui::Context) {
    use egui::{CursorIcon, ResizeDirection as D};
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    const E: f32 = 5.0;
    let s = ctx.content_rect();
    let (x0, y0, x1, y1) = (s.min.x, s.min.y, s.max.x, s.max.y);
    let zones = [
        (Rect::from_min_max(pos2(x0 + E, y0), pos2(x1 - E, y0 + E)), D::North, CursorIcon::ResizeNorth),
        (Rect::from_min_max(pos2(x0 + E, y1 - E), pos2(x1 - E, y1)), D::South, CursorIcon::ResizeSouth),
        (Rect::from_min_max(pos2(x0, y0 + E), pos2(x0 + E, y1 - E)), D::West, CursorIcon::ResizeWest),
        (Rect::from_min_max(pos2(x1 - E, y0 + E), pos2(x1, y1 - E)), D::East, CursorIcon::ResizeEast),
        (Rect::from_min_max(pos2(x0, y0), pos2(x0 + E, y0 + E)), D::NorthWest, CursorIcon::ResizeNorthWest),
        (Rect::from_min_max(pos2(x1 - E, y0), pos2(x1, y0 + E)), D::NorthEast, CursorIcon::ResizeNorthEast),
        (Rect::from_min_max(pos2(x0, y1 - E), pos2(x0 + E, y1)), D::SouthWest, CursorIcon::ResizeSouthWest),
        (Rect::from_min_max(pos2(x1 - E, y1 - E), pos2(x1, y1)), D::SouthEast, CursorIcon::ResizeSouthEast),
    ];
    egui::Area::new(egui::Id::unique("window_resize_edges")).order(egui::Order::Foreground).fixed_pos(s.min).interactable(true).show(ctx, |ui| {
        for (k, (r, dir, cursor)) in zones.into_iter().enumerate() {
            let resp = ui.interact(r, egui::Id::unique(("window_edge", k)), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if resp.drag_started() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            }
        }
    });
}

#[cfg(test)]
mod layout_tests {
    use super::{MIN_TAB_WIDTH, OPEN_TIME, OVERFLOW_WIDTH, TabMotion, open_progress, present_room, tab_drop_position, tab_layout};
    use egui::{Rect, pos2};

    #[test]
    fn many_presentation_tabs_stay_inside_their_share_of_the_strip() {
        let preferred = vec![260.0; 8];
        let room = 900.0;
        let layout = tab_layout(&preferred, present_room(room, &preferred, true), Some(7));
        assert!(layout.overflow);
        assert!(layout.first <= 7 && 7 < layout.first + layout.widths.len());
        assert!(layout.widths.iter().all(|&width| width >= MIN_TAB_WIDTH));
        assert!(layout.widths.iter().sum::<f32>() + OVERFLOW_WIDTH <= room / 2.0 + 0.01);
        assert_eq!(present_room(room, &preferred, false), room);
        assert_eq!(present_room(room, &[200.0], true), 200.0);
    }

    #[test]
    fn tabs_shrink_to_fit_before_overflowing() {
        let preferred = vec![120.0; 10];
        let layout = tab_layout(&preferred, 1100.0, Some(5));
        assert!(!layout.overflow);
        assert_eq!(layout.first, 0);
        assert_eq!(layout.widths.len(), preferred.len());
        assert!(layout.widths.iter().all(|&width| (width - 110.0).abs() < 0.01));
    }

    #[test]
    fn excess_tabs_leave_room_for_overflow_and_keep_the_active_tab_visible() {
        let preferred = vec![120.0; 24];
        let available = 1100.0;
        let layout = tab_layout(&preferred, available, Some(23));
        assert!(layout.overflow);
        assert!(layout.first <= 23 && 23 < layout.first + layout.widths.len());
        assert!(layout.widths.iter().all(|&width| width >= MIN_TAB_WIDTH));
        assert!(layout.widths.iter().sum::<f32>() + OVERFLOW_WIDTH <= available + 0.01);
    }

    #[test]
    fn drop_position_places_a_tab_between_its_neighbors() {
        let visible = (0..4)
            .map(|index| (index, Rect::from_min_max(pos2(index as f32 * 120.0, 0.0), pos2((index + 1) as f32 * 120.0, 40.0))))
            .collect::<Vec<_>>();
        assert_eq!(tab_drop_position(&visible, 0, 330.0).map(|(to, _)| to), Some(2));
        assert_eq!(tab_drop_position(&visible, 3, 30.0).map(|(to, _)| to), Some(0));
    }

    #[test]
    fn new_tabs_animate_unless_motion_is_reduced() {
        let mut motion = TabMotion::default();
        motion.begin_frame([1].into_iter(), 0.0, false);
        assert!(motion.opening.is_empty(), "the tabs open at start-up don't animate");
        motion.begin_frame([1, 2].into_iter(), 1.0, false);
        assert_eq!(open_progress(&motion.opening, 2, 1.0), 0.0);
        assert_eq!(open_progress(&motion.opening, 1, 1.0), 1.0);
        motion.begin_frame([1, 2].into_iter(), 1.0 + 2.0 * OPEN_TIME, false);
        assert!(motion.opening.is_empty(), "the animation ends");
        motion.begin_frame([1, 2, 3].into_iter(), 2.0, true);
        assert!(motion.opening.is_empty(), "Reduce motion opens tabs at once");
    }
}
