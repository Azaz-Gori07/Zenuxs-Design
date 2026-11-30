//! Design tokens (UI3 light and dark) and fonts.

use std::sync::{Arc, OnceLock};

use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub dark: bool,
    pub bg: Color32,
    pub panel: Color32,
    pub canvas: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    /// Dim text: disabled controls, placeholders, hints. At least 3:1 against the panels, fields
    /// and selected rows, yet dimmer than `text_secondary`.
    pub text_tertiary: Color32,
    pub icon: Color32,
    pub icon_secondary: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub field: Color32,
    pub field_hover_border: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_on: Color32,
    pub accent_text: Color32,
    pub selected_row: Color32,
    pub selected_row_child: Color32,
    /// Component, variant and instance names and icons in the panels: at least 4.5:1 (WCAG AA
    /// for text) on the panel, on a hovered row and on `component_row`. The canvas keeps
    /// [`COMPONENT`] for its outlines and labels.
    pub component: Color32,
    /// A selected component's row in the Layers panel.
    pub component_row: Color32,
    /// The rows inside a selected component: a tone of its row (`selected_row_child` is the plain
    /// selection's).
    pub component_row_child: Color32,
    pub danger: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub guide: Color32,
    pub tab_bar: Color32,
    pub tab_active: Color32,
    pub shadow: Color32,
    pub menu: Color32,
    pub menu_text: Color32,
    pub menu_hover: Color32,
    pub menu_dim: Color32,
    /// The ring around the control with the keyboard (keyboard navigation): at least 3:1 against
    /// the panels and the canvas.
    pub focus: Color32,
    /// What the person typed in the AI chat: a filled pill with [`Self::chat_user_text`] on it.
    pub chat_user: Color32,
    pub chat_user_text: Color32,
    /// The model's answer: a quiet card, so a long answer reads as text rather than a message from
    /// someone, with [`Self::chat_ai_text`] on it (4.5:1, the same ink as the panel's body text).
    pub chat_ai: Color32,
    pub chat_ai_text: Color32,
    /// The band a tool call's row sits on, a step off the panel so a run of calls reads as one
    /// block.
    pub chat_tool: Color32,
}

/// sycnUI's neutral deeper accent mark (high-contrast silver-graphite on light surfaces).
pub const BRAND: Color32 = Color32::from_rgb(0x52, 0x52, 0x5B);
/// sycnUI's bright monochrome primary accent (crisp off-white on dark matte carbon).
pub const ACCENT: Color32 = Color32::from_rgb(0xF4, 0xF4, 0xF5);
/// Ink on the bright monochrome accent surface (deep matte carbon).
pub const ACCENT_ON: Color32 = Color32::from_rgb(0x0D, 0x0D, 0x0F);
/// Dark contrast-safe accent for text under white.
pub const ACCENT_DARK: Color32 = Color32::from_rgb(0x27, 0x27, 0x2A);
/// Id of the canvas overlays' accent for this frame ([`set_canvas_page`]).
const CANVAS_ACCENT: &str = "sycnui-canvas-accent";

/// Remember the page colour the canvas shows. Its overlays (outlines, handles, arrows) take
/// whichever accent contrasts more with it: the lighter on a dark page, the deeper on a light one.
pub fn set_canvas_page(ctx: &Context, page: Color32) {
    let pick = if c(BRAND).contrast(c(page)) > c(ACCENT).contrast(c(page)) { BRAND } else { ACCENT };
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(CANVAS_ACCENT), pick));
}

/// `x` (opaque) as a document colour, for its contrast with another.
fn c(x: Color32) -> figcraft_color::Color {
    figcraft_color::Color::new(f32::from(x.r()) / 255.0, f32::from(x.g()) / 255.0, f32::from(x.b()) / 255.0, 1.0)
}

/// The accent for overlays drawn on the page ([`set_canvas_page`]); [`ACCENT`] before a page shows.
pub fn canvas_accent(ctx: &Context) -> Color32 {
    ctx.data(|d| d.get_temp(egui::Id::unique(CANVAS_ACCENT))).unwrap_or(ACCENT)
}

/// A fill under white text: the darker accent stands in for the light ones.
pub fn under_white(c: Color32) -> Color32 {
    if c == BRAND || c == ACCENT { ACCENT_DARK } else { c }
}

/// An AI agent attached over MCP: its avatar and the outline of the layers it works on (none of
/// the people colours, so it never looks like someone in a live session).
pub const AGENT: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);

pub const COMPONENT: Color32 = Color32::from_rgb(0x97, 0x47, 0xFF);
/// Handoff status badges (white text on these, in both themes).
pub const DEV_READY: Color32 = Color32::from_rgb(0x08, 0x7D, 0x4F);
pub const DEV_CHANGED: Color32 = Color32::from_rgb(0xA7, 0x5B, 0x00);
pub const DEV_COMPLETED: Color32 = Color32::from_rgb(0x6E, 0x6E, 0x73);

impl Tokens {
    pub fn light() -> Self {
        Self {
            dark: false,
            bg: Color32::from_rgb(0xFB, 0xFB, 0xFC),
            panel: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            canvas: Color32::from_rgb(0xF3, 0xF3, 0xF5),
            border: Color32::from_rgb(0xE4, 0xE4, 0xE7),
            border_strong: Color32::from_rgb(0xD4, 0xD4, 0xD8),
            text: Color32::from_rgb(0x11, 0x11, 0x13),
            text_secondary: Color32::from_rgb(0x52, 0x52, 0x5B),
            text_tertiary: Color32::from_rgb(0x71, 0x71, 0x7A),
            icon: Color32::from_rgb(0x18, 0x18, 0x1B),
            icon_secondary: Color32::from_rgb(0x71, 0x71, 0x7A),
            hover: Color32::from_rgb(0xF4, 0xF4, 0xF6),
            pressed: Color32::from_rgb(0xE8, 0xE8, 0xEC),
            field: Color32::from_rgb(0xF4, 0xF4, 0xF6),
            field_hover_border: Color32::from_rgb(0xD4, 0xD4, 0xD8),
            accent: Color32::from_rgb(0x18, 0x18, 0x1B),
            accent_hover: Color32::from_rgb(0x27, 0x27, 0x2A),
            accent_on: Color32::WHITE,
            accent_text: Color32::from_rgb(0x18, 0x18, 0x1B),
            selected_row: Color32::from_rgb(0xED, 0xED, 0xF0),
            selected_row_child: Color32::from_rgb(0xF5, 0xF5, 0xF7),
            component: Color32::from_rgb(0x86, 0x38, 0xF0),
            component_row: Color32::from_rgb(0xF1, 0xE9, 0xFF),
            component_row_child: Color32::from_rgb(0xF8, 0xF4, 0xFF),
            danger: Color32::from_rgb(0xE5, 0x48, 0x4D),
            success: DEV_READY,
            warning: Color32::from_rgb(0xF5, 0x9E, 0x0B),
            guide: Color32::from_rgb(0xE5, 0x48, 0x4D),
            tab_bar: Color32::from_rgb(0xEC, 0xEC, 0xEF),
            tab_active: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            shadow: Color32::from_black_alpha(36),
            menu: Color32::from_rgb(0x18, 0x18, 0x1B),
            menu_text: Color32::from_rgb(0xF4, 0xF4, 0xF5),
            menu_hover: Color32::from_rgb(0x27, 0x27, 0x2C),
            menu_dim: Color32::from_rgb(0x98, 0x98, 0xA0),
            focus: Color32::from_rgb(0x18, 0x18, 0x1B),
            chat_user: Color32::from_rgb(0x18, 0x18, 0x1B),
            chat_user_text: Color32::WHITE,
            chat_ai: Color32::from_rgb(0xF4, 0xF4, 0xF6),
            chat_ai_text: Color32::from_rgb(0x11, 0x11, 0x13),
            chat_tool: Color32::from_rgb(0xEF, 0xEF, 0xF2),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: Color32::from_rgb(0x11, 0x11, 0x13),
            panel: Color32::from_rgb(0x13, 0x13, 0x16),
            canvas: Color32::from_rgb(0x14, 0x14, 0x16),
            border: Color32::from_rgb(0x26, 0x26, 0x2A),
            border_strong: Color32::from_rgb(0x38, 0x38, 0x3E),
            text: Color32::from_rgb(0xF4, 0xF4, 0xF5),
            text_secondary: Color32::from_rgb(0xB4, 0xB4, 0xBC),
            text_tertiary: Color32::from_rgb(0x88, 0x88, 0x92),
            icon: Color32::from_rgb(0xF4, 0xF4, 0xF5),
            icon_secondary: Color32::from_rgb(0xA1, 0xA1, 0xAA),
            hover: Color32::from_rgb(0x22, 0x22, 0x26),
            pressed: Color32::from_rgb(0x2C, 0x2C, 0x32),
            field: Color32::from_rgb(0x1D, 0x1D, 0x21),
            field_hover_border: Color32::from_rgb(0x3C, 0x3C, 0x44),
            accent: ACCENT,
            accent_hover: Color32::WHITE,
            accent_on: ACCENT_ON,
            accent_text: ACCENT,
            selected_row: Color32::from_rgb(0x25, 0x25, 0x2A),
            selected_row_child: Color32::from_rgb(0x1D, 0x1D, 0x22),
            component: Color32::from_rgb(0xD2, 0x7C, 0xFF),
            component_row: Color32::from_rgb(0x3E, 0x30, 0x52),
            component_row_child: Color32::from_rgb(0x36, 0x2B, 0x47),
            danger: Color32::from_rgb(0xF2, 0x48, 0x22),
            success: DEV_READY,
            warning: Color32::from_rgb(0xFF, 0xCD, 0x29),
            guide: Color32::from_rgb(0xF2, 0x48, 0x22),
            tab_bar: Color32::from_rgb(0x0E, 0x0E, 0x10),
            tab_active: Color32::from_rgb(0x24, 0x24, 0x29),
            shadow: Color32::from_black_alpha(110),
            menu: Color32::from_rgb(0x16, 0x16, 0x19),
            menu_text: Color32::from_rgb(0xF4, 0xF4, 0xF5),
            menu_hover: Color32::from_rgb(0x25, 0x25, 0x2B),
            menu_dim: Color32::from_rgb(0x94, 0x94, 0x9E),
            focus: ACCENT,
            chat_user: Color32::from_rgb(0x26, 0x26, 0x2B),
            chat_user_text: Color32::from_rgb(0xF4, 0xF4, 0xF5),
            chat_ai: Color32::from_rgb(0x19, 0x19, 0x1D),
            chat_ai_text: Color32::from_rgb(0xF4, 0xF4, 0xF5),
            chat_tool: Color32::from_rgb(0x1E, 0x1E, 0x23),
        }
    }

    pub fn get(ctx: &Context) -> Tokens {
        ctx.data(|d| d.get_temp::<Tokens>(tokens_id())).unwrap_or_else(Tokens::light)
    }
}

/// Paint a Liquid Glass floating functional surface (subtle ambient shadow, frosted translucent
/// fill with opaque fallback when `reduce_motion` is on, specular top sheen, and hairline rim).
pub fn paint_liquid_glass(painter: &egui::Painter, rect: egui::Rect, radius: u8, t: &Tokens, reduce_motion: bool, prominent: bool) {
    let r = f32::from(radius);
    let shadows = if t.dark { [(10.0, 10u8), (5.0, 20), (1.5, 34)] } else { [(8.0, 6u8), (4.0, 12), (1.0, 18)] };
    for (expand, alpha) in shadows {
        painter.rect_filled(
            rect.expand(expand).translate(egui::vec2(0.0, expand * 0.45)),
            egui::CornerRadius::same((r + expand).min(255.0) as u8),
            Color32::from_black_alpha(alpha),
        );
    }

    let fill = if reduce_motion {
        t.panel
    } else if t.dark {
        Color32::from_rgba_unmultiplied(t.panel.r(), t.panel.g(), t.panel.b(), if prominent { 240 } else { 228 })
    } else {
        Color32::from_rgba_unmultiplied(t.panel.r(), t.panel.g(), t.panel.b(), if prominent { 246 } else { 236 })
    };
    painter.rect_filled(rect, egui::CornerRadius::same(radius), fill);

    // Upper frost sheen (functional specular hint)
    if !reduce_motion && rect.height() >= 18.0 {
        let sheen_h = (rect.height() * 0.36).clamp(8.0, 20.0);
        let sheen = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), sheen_h));
        let top_col = if t.dark { Color32::from_white_alpha(8) } else { Color32::from_white_alpha(72) };
        painter.rect_filled(sheen, egui::CornerRadius { nw: radius, ne: radius, sw: 0, se: 0 }, top_col);
    }

    let rim =
        if t.dark { Color32::from_white_alpha(if prominent { 42 } else { 32 }) } else { Color32::from_black_alpha(if prominent { 28 } else { 22 }) };
    painter.rect_stroke(rect, egui::CornerRadius::same(radius), Stroke::new(1.0, rim), egui::StrokeKind::Inside);

    if rect.width() > r * 2.0 + 4.0 {
        let spec = if t.dark { Color32::from_white_alpha(48) } else { Color32::from_white_alpha(210) };
        painter.line_segment([egui::pos2(rect.min.x + r, rect.min.y + 0.75), egui::pos2(rect.max.x - r, rect.min.y + 0.75)], Stroke::new(1.0, spec));
    }
}

/// Crisp ease-out boolean progress (`0.0..=1.0`), instant when `reduce_motion` is active.
pub fn ease_out_flag(ctx: &Context, id: egui::Id, on: bool, reduce_motion: bool) -> f32 {
    if reduce_motion {
        return if on { 1.0 } else { 0.0 };
    }
    let lin = ctx.animate_bool_with_time(id, on, ANIMATION_TIME);
    1.0 - (1.0 - lin).powi(3)
}

/// Stable id for temporary theme tokens.
fn tokens_id() -> egui::Id {
    egui::Id::unique("figcraft_tokens")
}

/// Fast crisp ease-out timing for UI transitions (~140 ms).
const ANIMATION_TIME: f32 = 0.14;

/// The scrollbar every scroll region uses: a thin floating thumb that is visible without being
/// hovered, so a panel that scrolls reads as scrollable rather than as content that ends at the
/// edge. It does not allocate width, so it never changes a panel's layout.
fn scroll_style() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        floating: true,
        bar_width: 9.0,
        floating_width: 5.0,
        floating_allocated_width: 0.0,
        handle_min_length: 20.0,
        bar_inner_margin: 2.0,
        foreground_color: true,
        dormant_background_opacity: 0.0,
        active_background_opacity: 0.0,
        interact_background_opacity: 0.12,
        dormant_handle_opacity: 0.42,
        active_handle_opacity: 0.62,
        interact_handle_opacity: 1.0,
        ..egui::style::ScrollStyle::floating()
    }
}

/// Install tokens and egui visuals.
pub fn apply(ctx: &Context, t: Tokens) {
    apply_with(ctx, t, false);
}

/// [`apply`], with egui's own animations (hover fades, openings, smooth scrolling to a target) off
/// when the system or the preferences ask for reduced motion. Prototype transitions still play.
pub fn apply_with(ctx: &Context, t: Tokens, reduce_motion: bool) {
    ctx.data_mut(|d| d.insert_temp(tokens_id(), t));
    ctx.set_visuals(visuals(t));
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(8.0, 4.0);
        s.spacing.interact_size = egui::vec2(24.0, 24.0);
        s.spacing.menu_margin = egui::Margin::same(8);
        s.spacing.window_margin = egui::Margin::same(12);
        s.text_styles = [
            (TextStyle::Small, FontId::new(10.0, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(11.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(11.0, FontFamily::Proportional)),
            (TextStyle::Heading, FontId::new(13.0, FontFamily::Name("semibold".into()))),
            (TextStyle::Monospace, FontId::new(11.0, FontFamily::Monospace)),
        ]
        .into();
        s.interaction.tooltip_delay = 0.4;
        s.animation_time = if reduce_motion { 0.0 } else { ANIMATION_TIME };
        s.scroll_animation = if reduce_motion { egui::style::ScrollAnimation::none() } else { egui::style::ScrollAnimation::default() };
        s.spacing.scroll = scroll_style();
    });
}

/// egui visuals for tokens `t`.
fn visuals(t: Tokens) -> Visuals {
    let mut v = if t.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = t.panel;
    v.window_fill = t.panel;
    v.extreme_bg_color = t.field;
    v.faint_bg_color = t.hover;
    v.override_text_color = Some(t.text);
    v.window_stroke = Stroke::new(1.0, t.border);
    v.window_corner_radius = egui::CornerRadius::same(13);
    v.menu_corner_radius = egui::CornerRadius::same(13);
    v.selection.bg_fill = t.accent.gamma_multiply(0.3);
    // Also the colour of selected text on that highlight (and a focused text box's outline): the
    // theme's readable green, not the darker one that sinks into the dark theme's highlight.
    v.selection.stroke = Stroke::new(1.0, t.accent_text);
    v.hyperlink_color = t.accent_text;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
        w.corner_radius = egui::CornerRadius::same(5);
        w.fg_stroke = Stroke::new(1.0, t.text);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
    v.widgets.noninteractive.bg_fill = t.panel;
    v.widgets.inactive.bg_fill = t.field;
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.bg_fill = t.hover;
    v.widgets.hovered.weak_bg_fill = t.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, t.field_hover_border);
    v.widgets.active.bg_fill = t.pressed;
    v.widgets.active.weak_bg_fill = t.pressed;
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: t.shadow };
    v.window_shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: t.shadow };
    v.text_cursor.stroke = Stroke::new(1.0, ACCENT);
    v
}

/// Draw `f` with the dark tokens and visuals: controls on the dark popovers (the style browser's
/// style editor), whichever theme the app shows.
pub fn on_dark<R>(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let saved = Tokens::get(&ctx);
    let dark = Tokens::dark();
    ctx.data_mut(|d| d.insert_temp(tokens_id(), dark));
    let r = ui
        .scope(|ui| {
            *ui.visuals_mut() = visuals(dark);
            f(ui)
        })
        .inner;
    ctx.data_mut(|d| d.insert_temp(tokens_id(), saved));
    r
}

/// UI fonts: Inter and the Archivo wordmark (from the craft-fonts build input) when present;
/// otherwise egui's defaults. With
/// `system`, also system faces for scripts those lack (Hebrew, joined Arabic, Ethiopic, the Indic
/// scripts and the others [`crate::bidi::script_fallbacks`] names) so names in them show,
/// and faces for the CJK scripts in `cjk` ([`crate::cjk`]).
///
/// The craft-fonts set embeds Noto Sans Arabic and Noto Sans Hebrew; with `system` off those
/// built-in faces are the whole RTL fallback, so tests and releases do not depend on installed fonts.
pub fn install_fonts(ctx: &Context, system: bool, cjk: u8) {
    let mut fonts = FontDefinitions::default();
    let find = |family: &str, style: &str| figcraft_text::CRAFT_FONTS.iter().find(|f| f.family == family && f.style == style).map(|f| f.bytes);
    let regular = find("Inter", "Regular");
    let semibold = find("Inter", "SemiBold").or_else(|| find("Inter", "Bold"));
    if let Some(r) = regular {
        fonts.font_data.insert("inter".into(), Arc::new(FontData::from_static(r)));
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "inter".into());
        }
    }
    let sb_name = if let Some(sb) = semibold {
        fonts.font_data.insert("inter-semibold".into(), Arc::new(FontData::from_static(sb)));
        "inter-semibold"
    } else {
        "inter"
    };
    let mut semi: Vec<String> = Vec::new();
    if fonts.font_data.contains_key(sb_name) {
        semi.push(sb_name.into());
    }
    semi.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.families.insert(FontFamily::Name("semibold".into()), semi);
    // Keep the logo's typeface independent of UI text. System Archivo is used when available;
    // releases with craft-fonts embed it so the wordmark does not depend on installation.
    let archivo = find("Archivo", "SemiBold").map(FontData::from_static).or_else(|| {
        system.then(|| figcraft_text::find_face("Archivo", "SemiBold")).flatten().filter(|face| face.family == "Archivo").map(|face| font_data(&face))
    });
    let mut brand = Vec::new();
    if let Some(data) = archivo {
        fonts.font_data.insert("archivo".into(), Arc::new(data));
        brand.push("archivo".into());
    }
    brand.extend(fonts.families.get(&FontFamily::Name("semibold".into())).cloned().unwrap_or_default());
    fonts.families.insert(FontFamily::Name("brand".into()), brand);
    // CJK and other scripts from craft-fonts as fallbacks (Noto Sans CJK only with FIGCRAFT_EMBED_CJK).
    const BUILT_IN: [&str; 7] =
        ["Inter", "BIZ UDPGothic", "Noto Sans CJK SC", "Noto Sans Arabic", "Noto Sans Hebrew", "Noto Sans Georgian", "Noto Sans Thai"];
    let lang = crate::i18n::current().map_or("en", |l| l.code);
    // A Chinese UI draws Han in a Chinese face: the built-in Japanese one goes after the system faces.
    let late = |family: &str| family == "BIZ UDPGothic" && crate::cjk::language(lang) == crate::cjk::HAN;
    let craft = |last: bool| {
        figcraft_text::CRAFT_FONTS
            .iter()
            .filter(move |f| f.family != "Inter" && f.style == "Regular" && BUILT_IN.contains(&f.family) && late(f.family) == last)
            .map(|f| (format!("craft-{}", f.family), FontData::from_static(f.bytes)))
    };
    let mut extra: Vec<(String, FontData)> = craft(false).collect();
    if system {
        // What the built-in faces above already draw.
        let embedded = |c: char| {
            BUILT_IN
                .into_iter()
                .filter(|f| !late(f) && figcraft_text::CRAFT_FONTS.iter().any(|cf| cf.family == *f))
                .filter_map(|f| figcraft_text::find_face(f, "Regular"))
                .any(|x| x.has_char(c))
        };
        let mut taken = Vec::new();
        extra.extend(crate::bidi::script_fallbacks(&embedded, &mut taken));
        extra.extend(key_symbol_fallbacks(&embedded, &mut taken));
        extra.extend(crate::cjk::faces(cjk, lang, &embedded).iter().map(|f| (format!("system-{}-{}", f.family, f.style), font_data(f))));
    }
    extra.extend(craft(true));
    for (key, data) in extra {
        fonts.font_data.insert(key.clone(), Arc::new(data));
        for fam in [FontFamily::Proportional, FontFamily::Name("semibold".into())] {
            if let Some(list) = fonts.families.get_mut(&fam) {
                list.push(key.clone());
            }
        }
    }
    ctx.set_fonts(fonts);
}

/// The glyphs macOS shortcuts are written with ([`figcraft_engine::keymap::display`]).
const KEY_SYMBOLS: &str = "⌃⌥⇧⌘⌫↵⇥⇞⇟←→↑↓";
/// System families that have them, in order of preference.
const KEY_FAMILIES: [&str; 6] = ["Lucida Grande", "Apple Symbols", "Segoe UI Symbol", "DejaVu Sans", "Noto Sans Symbols 2", "FreeSans"];

/// System faces for the shortcut glyphs the UI's own fonts lack (egui's default face has ⌘ but
/// not ⌥ or ↵); `taken` as for [`system_fallbacks`].
fn key_symbol_fallbacks(have: &dyn Fn(char) -> bool, taken: &mut Vec<Arc<figcraft_text::Face>>) -> Vec<(String, FontData)> {
    system_fallbacks(KEY_SYMBOLS.chars(), &KEY_FAMILIES, have, taken)
}

/// System faces, the first of `families` that has each, for the `samples` neither the UI's own
/// fonts (`have`) nor the faces already `taken` draw. Each face found joins `taken`, so a face that
/// several lists name is added once.
pub(crate) fn system_fallbacks(
    samples: impl IntoIterator<Item = char>,
    families: &[&str],
    have: &dyn Fn(char) -> bool,
    taken: &mut Vec<Arc<figcraft_text::Face>>,
) -> Vec<(String, FontData)> {
    let mut out = Vec::new();
    for c in samples {
        if have(c) || taken.iter().any(|f| f.has_char(c)) {
            continue;
        }
        let Some(face) = figcraft_text::face_with_char(c, families) else { continue };
        out.push((format!("system-{}-{}", face.family, face.style), font_data(&face)));
        taken.push(face);
    }
    out
}

/// egui font data over a face's bytes, without copying them (CJK faces are 10–20 MB). Font
/// database faces are never dropped, so a system face's shared bytes are kept for good: leaking
/// one more reference to them costs a pointer and gives egui the `'static` slice it needs.
pub fn font_data(face: &figcraft_text::Face) -> FontData {
    let bytes: &'static [u8] = match &face.bytes {
        figcraft_text::fontdb::FontBytes::Static(b) => b,
        figcraft_text::fontdb::FontBytes::Shared(v) => Box::leak(Box::new(v.clone())).as_slice(),
    };
    let mut data = FontData::from_static(bytes);
    data.index = face.index;
    data
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn brand(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("brand".into()))
}

/// The two-tone Archivo wordmark used in the home sidebar and About window.
pub fn paint_wordmark(painter: &egui::Painter, left_center: egui::Pos2, size: f32, t: &Tokens) {
    let font = brand(size);
    let sycn = painter.layout_no_wrap("sycn".into(), font.clone(), t.text);
    let sycn_width = sycn.size().x;
    painter.galley(egui::pos2(left_center.x, left_center.y - sycn.size().y / 2.0), sycn, t.text);
    painter.text(egui::pos2(left_center.x + sycn_width, left_center.y), egui::Align2::LEFT_CENTER, "UI", font, t.accent_text);
}

/// Paint sycnUI's official app icon from the asset.
pub fn paint_app_icon(ui: &egui::Ui, rect: egui::Rect) {
    static ICON: OnceLock<Option<egui::ColorImage>> = OnceLock::new();
    let image = ICON.get_or_init(|| {
        let rgba = image::load_from_memory(include_bytes!("../../../assets/app-icon/figcraft-64.png")).ok()?.to_rgba8();
        Some(egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
    });
    let Some(image) = image else {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(5), BRAND);
        crate::icons::paint(ui.painter(), rect.shrink(rect.width() * 0.22), crate::icons::Icon::Logo, ACCENT_ON);
        return;
    };
    let id = egui::Id::unique("figcraft_original_app_icon");
    let texture = ui.ctx().data(|data| data.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
        let texture = ui.ctx().load_texture("figcraft-original-app-icon", image.clone(), egui::TextureOptions::LINEAR);
        ui.ctx().data_mut(|data| data.insert_temp(id, texture.clone()));
        texture
    });
    ui.painter().image(texture.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn c32(c: figcraft_color::Color) -> Color32 {
    let [r, g, b, a] = c.to_rgba8();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Stable id for the current document-to-screen colour conversion.
fn screen_conversion_id() -> egui::Id {
    egui::Id::unique("figcraft_screen_conversion")
}

/// Remember the colour profile of the document on screen (once per frame): document colours drawn
/// by the UI ([`doc_c32`]) go from it to the screen's sRGB.
pub fn set_doc_profile(ctx: &Context, profile: figcraft_color::ColorProfile) {
    let conv = profile.conversion_to(figcraft_color::ColorProfile::Srgb);
    ctx.data_mut(|d| d.insert_temp(screen_conversion_id(), conv));
}

/// A document colour (a paint, swatch, background) for the screen: converted from the document's
/// colour profile to sRGB. UI chrome colours use [`c32`].
pub fn doc_c32(ctx: &Context, c: figcraft_color::Color) -> Color32 {
    let conv = ctx.data(|d| d.get_temp::<figcraft_color::ProfileConversion>(screen_conversion_id()));
    c32(conv.map_or(c, |k| k.apply(c)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_overlays_take_the_accent_that_stands_out_on_the_page() {
        let ctx = Context::default();
        assert_eq!(canvas_accent(&ctx), ACCENT, "before any page shows");
        set_canvas_page(&ctx, Color32::from_rgb(0x1E, 0x1E, 0x1E));
        assert_eq!(canvas_accent(&ctx), ACCENT, "the lighter lavender on a dark page");
        set_canvas_page(&ctx, Color32::WHITE);
        assert_eq!(canvas_accent(&ctx), BRAND, "the deeper lavender on a light page");
        set_canvas_page(&ctx, Color32::from_rgb(0xF5, 0xF5, 0xF5));
        assert_eq!(canvas_accent(&ctx), BRAND);
        // White text never sits on the light accents.
        assert_eq!(under_white(BRAND), ACCENT_DARK);
        assert_eq!(under_white(COMPONENT), COMPONENT);
    }

    /// `fill` (premultiplied, maybe translucent) painted over the opaque `bg`.
    fn over(fill: Color32, bg: Color32) -> Color32 {
        let k = 1.0 - f32::from(fill.a()) / 255.0;
        let mix = |f: u8, b: u8| (f32::from(f) + f32::from(b) * k).round().min(255.0) as u8;
        Color32::from_rgb(mix(fill.r(), bg.r()), mix(fill.g(), bg.g()), mix(fill.b(), bg.b()))
    }

    #[test]
    fn disabled_and_selected_text_stay_readable_in_both_themes() {
        for t in [Tokens::light(), Tokens::dark()] {
            let theme = if t.dark { "dark" } else { "light" };
            // Disabled text (a disabled button's label, placeholders) on panels, fields and
            // selected rows, still dimmer than secondary text.
            for bg in [t.panel, t.field, t.hover, t.selected_row, t.selected_row_child, t.component_row, t.component_row_child] {
                let ratio = c(t.text_tertiary).contrast(c(bg));
                assert!(ratio >= 3.0, "{theme}: dim text {:?} on {bg:?} is {ratio:.2}:1", t.text_tertiary);
                assert!(ratio < c(t.text_secondary).contrast(c(bg)), "{theme}: dim text reads dimmer than secondary text");
            }
            // Selected text (renaming a page or layer, any text box) on the selection highlight.
            let v = visuals(t);
            for bg in [t.panel, t.field] {
                let highlight = over(v.selection.bg_fill, bg);
                let ratio = c(v.selection.stroke.color).contrast(c(highlight));
                assert!(ratio >= 3.0, "{theme}: selected text on {highlight:?} is {ratio:.2}:1");
            }
        }
    }

    #[test]
    fn chat_bubbles_are_readable_in_both_themes() {
        for t in [Tokens::light(), Tokens::dark()] {
            let theme = if t.dark { "dark" } else { "light" };
            // Both message bodies are body text: WCAG AA, 4.5:1.
            let user = c(t.chat_user_text).contrast(c(t.chat_user));
            assert!(user >= 4.5, "{theme}: the person's message is {user:.2}:1");
            let answer = c(t.chat_ai_text).contrast(c(t.chat_ai));
            assert!(answer >= 4.5, "{theme}: the model's answer is {answer:.2}:1");
            // A tool row is meta text on a band a step off the panel, so 3:1.
            let tool = c(t.text_secondary).contrast(c(t.chat_tool));
            assert!(tool >= 3.0, "{theme}: a tool row is {tool:.2}:1");
            // The bands are distinguishable from the panel they sit on.
            for band in [t.chat_user, t.chat_ai, t.chat_tool] {
                assert_ne!(band, t.panel, "{theme}: a chat band is the panel's own colour");
            }
        }
    }

    #[test]
    fn ui_font_draws_every_mac_shortcut_glyph() {
        figcraft_text::scan_system_fonts();
        let lacking: String = KEY_SYMBOLS.chars().filter(|c| figcraft_text::face_with_char(*c, &KEY_FAMILIES).is_none()).collect();
        if !lacking.is_empty() {
            eprintln!("no system face here draws {lacking}; skipping");
            return;
        }
        let ctx = Context::default();
        install_fonts(&ctx, true, 0);
        let input =
            egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 100.0))), ..Default::default() };
        ctx.run_ui(input, |_| {}).textures_delta.clear();
        ctx.fonts_mut(|f| {
            for c in KEY_SYMBOLS.chars() {
                for font in [regular(11.0), semibold(11.0)] {
                    assert!(f.has_glyphs(&font, &c.to_string()), "UI font draws {c:?}");
                }
            }
        });
    }

    #[test]
    fn ui_font_draws_thai_with_the_built_in_thai_face() {
        // The web build has no system fonts: Thai layer names, frame labels and field text are drawn
        // by craft-fonts' Noto Sans Thai, a built-in fallback, when the build embeds it.
        if !figcraft_text::CRAFT_FONTS.iter().any(|f| f.family == "Noto Sans Thai") {
            eprintln!("built without craft-fonts' Noto Sans Thai; skipping");
            return;
        }
        let ctx = Context::default();
        install_fonts(&ctx, false, 0);
        let input =
            egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 100.0))), ..Default::default() };
        ctx.run_ui(input, |_| {}).textures_delta.clear();
        // "ภาษาไทย" (the Thai language) and "น้ำ" (water: a tone mark over SARA AM).
        let thai = "\u{0E20}\u{0E32}\u{0E29}\u{0E32}\u{0E44}\u{0E17}\u{0E22} \u{0E19}\u{0E49}\u{0E33}";
        ctx.fonts_mut(|f| {
            for font in [regular(11.0), semibold(11.0)] {
                assert!(f.has_glyphs(&font, thai), "UI font draws {thai:?}");
            }
        });
    }
}
