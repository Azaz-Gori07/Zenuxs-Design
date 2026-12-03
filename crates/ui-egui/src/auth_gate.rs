//! Strict cloud authentication entry gate for Desktop.
//!
//! Renders a high-density procedural pixel/vector animation filling the window,
//! with a centered welcome prompt and Login / Create Account card overlay.

use std::sync::mpsc::{Receiver, channel};

use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use serde_json::Value;

use crate::FigApp;
use crate::i18n::tr;
use crate::theme::{Tokens, regular, semibold};

const DEFAULT_SERVER: &str = "http://127.0.0.1:47901";

/// Desktop entry authentication gate state.
pub struct AuthGate {
    /// Whether strict sign-in is required before entering the Editor.
    pub required: bool,
    /// Set to `true` once cloud login/session verification succeeds.
    pub authenticated: bool,
    /// Account server URL (`figcraft-server` `accounts_listen`).
    pub server_url: String,
    pub email: String,
    pub password: String,
    pub name: String,
    pub register_mode: bool,
    pub show_server: bool,
    pub busy: bool,
    pub error: Option<String>,
    job: Option<AuthJob>,
}

struct AuthJob {
    rx: Receiver<Result<AuthSuccess, String>>,
    #[cfg(not(target_arch = "wasm32"))]
    _thread: Option<std::thread::JoinHandle<()>>,
}

struct AuthSuccess {
    server_url: String,
    token: String,
    email: String,
    name: String,
    settings: Option<Value>,
    documents: Vec<figcraft_ai::CloudDocument>,
    chats: Vec<(String, Value)>,
}

impl Default for AuthGate {
    fn default() -> Self {
        Self {
            required: false,
            authenticated: false,
            server_url: DEFAULT_SERVER.to_string(),
            email: String::new(),
            password: String::new(),
            name: String::new(),
            register_mode: false,
            show_server: false,
            busy: false,
            error: None,
            job: None,
        }
    }
}

/// Poll any in-flight authentication + cloud hydration worker.
pub fn drain(app: &mut FigApp) {
    let Some(ref job) = app.ui.auth_gate.job else {
        return;
    };
    let Ok(reply) = job.rx.try_recv() else {
        return;
    };
    app.ui.auth_gate.job = None;
    app.ui.auth_gate.busy = false;
    match reply {
        Ok(ok) => apply_auth_success(app, ok),
        Err(err) => {
            app.ui.auth_gate.error = Some(err);
        }
    }
}

/// Hydrate user settings, credentials, cloud document catalog, and project chats into `app`.
#[allow(clippy::too_many_arguments)]
pub fn hydrate_cloud_workspace(
    app: &mut FigApp,
    server: &str,
    token: &str,
    email: &str,
    name: &str,
    settings: Option<&Value>,
    documents: &[figcraft_ai::CloudDocument],
    chats: &[(String, Value)],
) {
    let server = server.trim().to_string();
    let _ = app.session.execute("ai.account.server", &serde_json::json!({"url": server}));
    let _ = app
        .session
        .execute("ai.credential.set", &serde_json::json!({"integration": "cloud", "profileId": "session", "field": "token", "value": token}));
    let _ = app.session.execute("collab.user", &serde_json::json!({"name": if name.is_empty() { email } else { name }}));
    let docs_json: Vec<Value> = documents.iter().map(|d| serde_json::json!({"id": d.id, "name": d.name})).collect();
    let _ = app.session.execute("ai.cloud.documents.set", &serde_json::json!({"documents": docs_json}));
    if let Some(root) = settings {
        let inner = root.get("settings").filter(|v| !v.is_null()).unwrap_or(root);
        hydrate_settings(app, inner);
    }
    hydrate_chats(app, chats);
    app.ui.ai_settings.account_email = email.to_string();
    app.ui.ai_settings.account_name = name.to_string();
    app.ui.auth_gate.error = None;
    app.ui.auth_gate.authenticated = true;
}

fn apply_auth_success(app: &mut FigApp, ok: AuthSuccess) {
    hydrate_cloud_workspace(app, &ok.server_url, &ok.token, &ok.email, &ok.name, ok.settings.as_ref(), &ok.documents, &ok.chats);
    app.ui.home = !ok.documents.is_empty() && !app.has_files();
    app.toast(tr("Signed in to cloud workspace"));
}

fn hydrate_settings(app: &mut FigApp, settings: &Value) {
    if let Some(creds) = settings.get("credentials").and_then(Value::as_object) {
        for (k, v) in creds {
            if let Some(secret) = v.as_str()
                && let Some((integration, profile)) = k.split_once(':')
            {
                let _ = app.session.execute(
                    "ai.credential.set",
                    &serde_json::json!({"integration": integration, "profileId": profile, "field": "api-key", "value": secret}),
                );
            }
        }
    }
    if let Some(ai_json) = settings.get("aiModelSettings")
        && let Ok(models) = serde_json::from_value::<figcraft_ai::AIModelSettings>(ai_json.clone())
    {
        app.session.prefs.ai.models = models;
    }
    if let Some(skills_json) = settings.get("skills")
        && let Ok(skills) = serde_json::from_value::<figcraft_ai::PromptSkillStore>(skills_json.clone())
    {
        app.session.prefs.ai.skills = skills;
    }
    if let Some(prefs_json) = settings.get("prefs") {
        if let Some(lang) = prefs_json.get("language").and_then(Value::as_str) {
            app.session.prefs.language = lang.to_string();
        }
        if let Some(show_tools) = prefs_json.get("showTools").and_then(Value::as_bool) {
            app.session.prefs.ai.show_tools = show_tools;
        }
        if let Some(home) = prefs_json.get("startOnHome").and_then(Value::as_bool) {
            app.session.prefs.start_on_home = home;
        }
        if let Some(theme) = prefs_json.get("theme").and_then(Value::as_str) {
            app.session.prefs.theme = theme.to_string();
        }
    }
}

fn hydrate_chats(app: &mut FigApp, chats: &[(String, Value)]) {
    for (doc_id, payload) in chats {
        let Ok(uid) = doc_id.parse::<u64>() else { continue };
        let Some(chat_obj) = payload.get("chat") else { continue };
        let Ok(msgs) = serde_json::from_value::<Vec<figcraft_ai::ChatMessage>>(chat_obj.get("messages").cloned().unwrap_or(Value::Array(Vec::new())))
        else {
            continue;
        };
        let draft = chat_obj.get("draft").and_then(Value::as_str).unwrap_or("").to_string();
        let mut chat_state = figcraft_engine::chat::ChatState::new();
        for m in msgs {
            chat_state.messages.push(m);
        }
        let session = crate::chat::TabChatSession {
            chat_state,
            draft,
            attached_image: None,
            failure: None,
            reasoning: String::new(),
            resumable: false,
            empty_answers: 0,
            review_rounds: 0,
            tools_run_count: 0,
            tool_budget: crate::chat::ToolBudget::default(),
            touched_node_ids: Vec::new(),
            active_turn_skill: None,
        };
        if app.ui.chat.current_doc_uid == Some(uid) {
            app.session.chat = session.chat_state;
            app.ui.chat.draft = session.draft;
        } else {
            app.ui.chat.tab_sessions.insert(uid, session);
        }
    }
}

/// Draw the fullscreen Desktop Login Gate with editorial layout and deep procedural vector art.
pub fn show(app: &mut FigApp, ui: &mut Ui) {
    drain(app);
    let ctx = ui.ctx().clone();
    let t = Tokens::get(&ctx);
    let rect = ui.max_rect();

    paint_botanical_scene(ui, rect);
    draw_header_bar(app, ui, rect);
    draw_editorial_form(app, &ctx, rect, &t);

    ui.ctx().request_repaint();
}

const CANVAS_BG: Color32 = Color32::from_rgb(248, 250, 251);
const NAVY_WAVE: Color32 = Color32::from_rgb(29, 43, 54);
const INK_DARK: Color32 = Color32::from_rgb(23, 44, 59);
const TEAL_ACCENT: Color32 = Color32::from_rgb(27, 158, 150);
const FIELD_SLATE: Color32 = Color32::from_rgb(93, 135, 142);
const BTN_NAVY: Color32 = Color32::from_rgb(38, 72, 95);
const BTN_NAVY_HOVER: Color32 = Color32::from_rgb(48, 90, 118);

const FOREST_DEEP: Color32 = Color32::from_rgb(10, 94, 56);
const EMERALD: Color32 = Color32::from_rgb(13, 132, 74);
const MINT_BRIGHT: Color32 = Color32::from_rgb(25, 174, 166);
const AQUA_CYAN: Color32 = Color32::from_rgb(34, 186, 182);
const OCEAN_BLUE: Color32 = Color32::from_rgb(24, 65, 99);
const SLATE_BLUE: Color32 = Color32::from_rgb(56, 102, 128);
const SLATE_LIGHT: Color32 = Color32::from_rgb(94, 134, 145);
const MIDNIGHT_LEAF: Color32 = Color32::from_rgb(16, 46, 72);

fn pt(rect: Rect, nx: f32, ny: f32) -> Pos2 {
    pos2(rect.min.x + nx * rect.width(), rect.min.y + ny * rect.height())
}

fn draw_header_bar(app: &mut FigApp, ui: &mut Ui, rect: Rect) {
    let top_y = rect.min.y + (rect.height() * 0.055).clamp(24.0, 54.0);
    let left_x = rect.min.x + (rect.width() * 0.08).clamp(32.0, 120.0);
    let painter = ui.painter_at(rect);

    painter.text(pos2(left_x, top_y), egui::Align2::LEFT_CENTER, "SYCNUI", semibold(12.5), INK_DARK);

    let nav_rect = Rect::from_center_size(pos2(rect.center().x - rect.width() * 0.02, top_y), vec2(260.0, 28.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(nav_rect), |ui| {
        ui.horizontal_centered(|ui| {
            let sign_in_active = !app.ui.auth_gate.register_mode;
            if header_nav_btn(ui, tr("Sign in"), sign_in_active).clicked() {
                app.ui.auth_gate.register_mode = false;
                app.ui.auth_gate.error = None;
            }
            ui.add_space(14.0);
            if header_nav_btn(ui, tr("Register"), !sign_in_active).clicked() {
                app.ui.auth_gate.register_mode = true;
                app.ui.auth_gate.error = None;
            }
        });
    });

    let right_x = rect.max.x - (rect.width() * 0.08).clamp(32.0, 120.0);
    painter.text(pos2(right_x, top_y), egui::Align2::RIGHT_CENTER, "CLOUD STUDIO", regular(11.5), TEAL_ACCENT);
}

fn header_nav_btn(ui: &mut Ui, label: &str, active: bool) -> egui::Response {
    let col = if active { TEAL_ACCENT } else { Color32::from_rgb(76, 98, 112) };
    let text = egui::RichText::new(label.to_uppercase()).font(if active { semibold(11.5) } else { regular(11.5) }).color(col);
    ui.add(egui::Button::new(text).fill(Color32::TRANSPARENT).stroke(Stroke::NONE))
}

fn draw_editorial_form(app: &mut FigApp, ctx: &egui::Context, rect: Rect, t: &Tokens) {
    let origin = pt(rect, 0.245, 0.195);
    let form_w = 290.0_f32.min((rect.width() * 0.42).max(230.0));
    egui::Area::new(egui::Id::unique("auth_gate_card")).fixed_pos(origin).show(ctx, |ui| {
        ui.set_width(form_w);
        ui.vertical(|ui| {
            draw_card_contents(app, ui, t, form_w);
        });
    });
}

fn draw_card_contents(app: &mut FigApp, ui: &mut Ui, t: &Tokens, w: f32) {
    let mut headline = egui::text::LayoutJob::default();
    headline.append("WELCOME TO ", 0.0, egui::TextFormat { font_id: semibold(24.0), color: INK_DARK, ..Default::default() });
    headline.append("SYCNUI", 0.0, egui::TextFormat { font_id: semibold(24.0), color: TEAL_ACCENT, ..Default::default() });
    ui.label(headline);
    ui.add_space(16.0);

    let sub = if app.ui.auth_gate.register_mode { "CREATE ACCOUNT" } else { "USER LOGIN" };
    ui.label(egui::RichText::new(sub).font(regular(13.5)).color(INK_DARK));
    ui.add_space(12.0);

    let field_w = (w - 16.0).clamp(210.0, 260.0);
    if app.ui.auth_gate.register_mode {
        let mut typed = app.ui.auth_gate.name.clone();
        pill_input(ui, egui::Id::unique("auth_gate_name"), &mut typed, field_w, tr("Name"), false);
        app.ui.auth_gate.name = typed;
        ui.add_space(9.0);
    }

    let mut email = app.ui.auth_gate.email.clone();
    pill_input(ui, egui::Id::unique("auth_gate_email"), &mut email, field_w, tr("Email"), false);
    app.ui.auth_gate.email = email;
    ui.add_space(9.0);

    let mut pw = app.ui.auth_gate.password.clone();
    let pw_resp = pill_input(ui, egui::Id::unique("auth_gate_password"), &mut pw, field_w, tr("Password"), true);
    app.ui.auth_gate.password = pw;

    if app.ui.auth_gate.show_server {
        ui.add_space(9.0);
        let mut srv = app.ui.auth_gate.server_url.clone();
        pill_input(ui, egui::Id::unique("auth_gate_server"), &mut srv, field_w, tr("Server"), false);
        app.ui.auth_gate.server_url = srv;
    }

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let link_col = Color32::from_rgb(76, 102, 114);
        let toggle_label = if app.ui.auth_gate.register_mode { tr("Sign in") } else { tr("Register") };
        if ui
            .add(egui::Button::new(egui::RichText::new(toggle_label).size(11.0).color(link_col)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE))
            .clicked()
        {
            app.ui.auth_gate.register_mode = !app.ui.auth_gate.register_mode;
            app.ui.auth_gate.error = None;
        }
        ui.add_space(12.0);
        if ui
            .add(
                egui::Button::new(egui::RichText::new(tr("Server")).size(11.0).color(Color32::from_rgb(108, 134, 144)))
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE),
            )
            .clicked()
        {
            app.ui.auth_gate.show_server = !app.ui.auth_gate.show_server;
        }
    });

    if let Some(ref err) = app.ui.auth_gate.error {
        ui.add_space(6.0);
        ui.label(egui::RichText::new(err).size(11.5).color(t.danger));
    }

    ui.add_space(16.0);
    let can_submit = !app.ui.auth_gate.busy
        && !app.ui.auth_gate.email.trim().is_empty()
        && !app.ui.auth_gate.password.is_empty()
        && !app.ui.auth_gate.server_url.trim().is_empty();
    let cta_label = if app.ui.auth_gate.busy {
        tr("Working…")
    } else if app.ui.auth_gate.register_mode {
        tr("Register")
    } else {
        tr("Sign in")
    };
    let btn_fill = if can_submit { BTN_NAVY } else { Color32::from_rgb(138, 165, 176) };
    let (slot, _) = ui.allocate_exact_size(vec2(field_w, 36.0), Sense::hover());
    let btn_rect = Rect::from_center_size(slot.center(), vec2(148.0, 36.0));
    let btn_resp = ui.interact(btn_rect, egui::Id::unique("auth_gate_submit"), Sense::click());
    let fill = if btn_resp.hovered() && can_submit { BTN_NAVY_HOVER } else { btn_fill };
    ui.painter().rect_filled(btn_rect, CornerRadius::same(18), fill);
    ui.painter().text(btn_rect.center(), egui::Align2::CENTER_CENTER, cta_label.to_uppercase(), semibold(12.0), Color32::WHITE);
    let enter_submit = pw_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if can_submit && (btn_resp.clicked() || enter_submit) {
        start_auth_job(app);
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        ui.add_space(10.0);
        let (clerk_slot, _) = ui.allocate_exact_size(vec2(field_w, 32.0), Sense::hover());
        let clerk_rect = Rect::from_center_size(clerk_slot.center(), vec2(188.0, 32.0));
        let clerk_resp = ui.interact(clerk_rect, egui::Id::unique("auth_gate_clerk_sso"), Sense::click());
        let clerk_bg =
            if clerk_resp.hovered() && !app.ui.auth_gate.busy { Color32::from_rgb(214, 240, 238) } else { Color32::from_rgb(232, 246, 245) };
        ui.painter().rect_filled(clerk_rect, CornerRadius::same(16), clerk_bg);
        ui.painter().rect_stroke(clerk_rect, CornerRadius::same(16), Stroke::new(1.0, TEAL_ACCENT), egui::StrokeKind::Inside);
        ui.painter().text(
            clerk_rect.center(),
            egui::Align2::CENTER_CENTER,
            tr("Continue with Clerk"),
            semibold(11.5),
            Color32::from_rgb(17, 107, 102),
        );
        if !app.ui.auth_gate.busy && clerk_resp.clicked() {
            start_clerk_sso_job(app, ui.ctx());
        }
    }
}

fn pill_input(ui: &mut Ui, id: egui::Id, value: &mut String, width: f32, hint: &str, password: bool) -> egui::Response {
    let mut inner_resp = None;
    egui::Frame::NONE.fill(FIELD_SLATE).corner_radius(CornerRadius::same(17)).inner_margin(egui::Margin::symmetric(16, 7)).show(ui, |ui| {
        ui.set_width((width - 32.0).max(120.0));
        let hint_rich = egui::RichText::new(hint).size(12.5).color(Color32::from_rgb(219, 236, 238));
        let edit = egui::TextEdit::singleline(value)
            .id(id)
            .password(password)
            .frame(egui::Frame::NONE)
            .desired_width(f32::INFINITY)
            .font(regular(12.5))
            .text_color(Color32::WHITE)
            .hint_text(hint_rich);
        inner_resp = Some(ui.add(edit));
    });
    inner_resp.unwrap_or_else(|| ui.allocate_response(Vec2::ZERO, Sense::hover()))
}

#[cfg(not(target_arch = "wasm32"))]
fn hydrate_session_payload(session: &mut dyn figcraft_ai::CloudSession, url: String, token: String, email: String, name: String) -> AuthSuccess {
    let settings = session.get_settings().ok();
    let documents = session.list().unwrap_or_default();
    let mut chats = Vec::new();
    if let Ok(summaries) = session.list_chats() {
        for item in summaries {
            if let Some(doc_id) = item.get("documentId").and_then(Value::as_str)
                && let Ok(chat_val) = session.get_chat(doc_id)
            {
                chats.push((doc_id.to_string(), chat_val));
            }
        }
    }
    AuthSuccess { server_url: url, token, email, name, settings, documents, chats }
}

#[cfg(not(target_arch = "wasm32"))]
fn start_clerk_sso_job(app: &mut FigApp, ctx: &egui::Context) {
    let Ok(listener) = std::net::TcpListener::bind("127.0.0.1:0") else {
        app.ui.auth_gate.error = Some("Could not bind local Clerk callback port.".into());
        return;
    };
    let Ok(addr) = listener.local_addr() else {
        app.ui.auth_gate.error = Some("Could not read local Clerk callback address.".into());
        return;
    };
    let url = app.ui.auth_gate.server_url.trim().to_string();
    let web_base = std::env::var("SYCNUI_CLERK_WEB_URL").unwrap_or_else(|_| "http://127.0.0.1:8767".to_string());
    let callback = format!("http://127.0.0.1:{}/callback", addr.port());
    let launch_url = format!("{}/?desktop_callback={}&server={}", web_base.trim_end_matches('/'), pct_encode(&callback), pct_encode(&url));

    ctx.open_url(egui::OpenUrl::new_tab(launch_url));

    let factory = app.cloud_factory.clone();
    app.ui.auth_gate.busy = true;
    app.ui.auth_gate.error = None;
    let (tx, rx) = channel();
    let thread = std::thread::Builder::new()
        .name("figcraft-clerk-sso".into())
        .spawn(move || {
            let res = (|| -> Result<AuthSuccess, String> {
                let (jwt, email, name) = wait_for_clerk_callback(listener)?;
                let mut session = factory.make(url.clone(), None);
                let (tok, _uid, final_email, final_name) = session.exchange_clerk(&jwt, &email, &name).map_err(|e| e.message())?;
                Ok(hydrate_session_payload(&mut *session, url, tok, final_email, final_name))
            })();
            let _ = tx.send(res);
        })
        .ok();
    app.ui.auth_gate.job = Some(AuthJob { rx, _thread: thread });
}

#[cfg(not(target_arch = "wasm32"))]
fn wait_for_clerk_callback(listener: std::net::TcpListener) -> Result<(String, String, String), String> {
    use std::io::{Read as _, Write as _};

    let _ = listener.set_nonblocking(true);
    let started = std::time::Instant::now();
    loop {
        if started.elapsed() > std::time::Duration::from_secs(180) {
            return Err("Clerk sign-in timed out. Try again.".into());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                let mut buf = [0u8; 16384];
                let n = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(buf.get(..n).unwrap_or_default());
                let first_line = head.lines().next().unwrap_or_default();
                let target = first_line.split_whitespace().nth(1).unwrap_or_default();
                if let Some(query) = target.split_once('?').map(|(_, q)| q) {
                    let mut token = String::new();
                    let mut email = String::new();
                    let mut name = String::new();
                    for pair in query.split('&') {
                        if let Some((k, v)) = pair.split_once('=') {
                            let val = pct_decode(v);
                            match k {
                                "token" => token = val,
                                "email" => email = val,
                                "name" => name = val,
                                _ => {}
                            }
                        }
                    }
                    let html = "<!doctype html><html><body style=\"font-family:sans-serif;text-align:center;padding:48px;background:#090c14;color:#f1f5f9;\"><h2>Signed in to sycnUI via Clerk</h2><p>You can close this tab and return to the Desktop app.</p></body></html>";
                    let reply = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        html.len(),
                        html
                    );
                    let _ = stream.write_all(reply.as_bytes());
                    let _ = stream.flush();
                    if !token.is_empty() {
                        return Ok((token, email, name));
                    }
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
            Err(e) => return Err(format!("callback listener failed: {e}")),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn pct_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn pct_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex_str, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn start_auth_job(app: &mut FigApp) {
    let url = app.ui.auth_gate.server_url.trim().to_string();
    let email = app.ui.auth_gate.email.trim().to_string();
    let password = app.ui.auth_gate.password.clone();
    let name = app.ui.auth_gate.name.trim().to_string();
    let register = app.ui.auth_gate.register_mode;
    let factory = app.cloud_factory.clone();
    app.ui.auth_gate.busy = true;
    app.ui.auth_gate.error = None;

    #[cfg(not(target_arch = "wasm32"))]
    {
        let (tx, rx) = channel();
        let thread = std::thread::Builder::new()
            .name("figcraft-auth-gate".into())
            .spawn(move || {
                let mut session = factory.make(url.clone(), None);
                let res = (|| -> Result<AuthSuccess, String> {
                    if register {
                        session.register(&email, &password, &name).map_err(|e| e.message())?;
                    }
                    let token = session.login(&email, &password).map_err(|e| e.message())?;
                    Ok(hydrate_session_payload(&mut *session, url, token, email, name))
                })();
                let _ = tx.send(res);
            })
            .ok();
        app.ui.auth_gate.job = Some(AuthJob { rx, _thread: thread });
    }
    #[cfg(target_arch = "wasm32")]
    {
        let (tx, rx) = channel();
        app.ui.auth_gate.job = Some(AuthJob { rx });
        wasm_bindgen_futures::spawn_local(async move {
            let mut session = factory.make(url.clone(), None);
            let res = async {
                if register {
                    session.register_fut(email.clone(), password.clone(), name.clone()).await.map_err(|e| e.message())?;
                }
                let token = session.login_fut(email.clone(), password.clone()).await.map_err(|e| e.message())?;
                let settings = session.get_settings_fut().await.ok();
                let documents = session.list_fut().await.unwrap_or_default();
                let mut chats = Vec::new();
                if let Ok(summaries) = session.list_chats_fut().await {
                    for item in summaries {
                        if let Some(doc_id) = item.get("documentId").and_then(Value::as_str)
                            && let Ok(chat_val) = session.get_chat_fut(doc_id.to_string()).await
                        {
                            chats.push((doc_id.to_string(), chat_val));
                        }
                    }
                }
                Ok(AuthSuccess { server_url: url, token, email, name, settings, documents, chats })
            }
            .await;
            let _ = tx.send(res);
        });
    }
}

struct LeafSpec {
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    width: f32,
    wave_freq: f32,
    wave_amp: f32,
    asym: f32,
    fill: Color32,
    vein: Option<Color32>,
    stipple: Option<Color32>,
    sway: f32,
}

struct FrondSpec {
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    pairs: usize,
    leaf_len: f32,
    leaf_w: f32,
    fill: Color32,
    sway: f32,
}

fn eval_cubic(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    let uu = u * u;
    let tt = t * t;
    pos2(
        uu * u * p0.x + 3.0 * uu * t * p1.x + 3.0 * u * tt * p2.x + tt * t * p3.x,
        uu * u * p0.y + 3.0 * uu * t * p1.y + 3.0 * u * tt * p2.y + tt * t * p3.y,
    )
}

fn cubic_normal(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Vec2 {
    let u = 1.0 - t;
    let dx = 3.0 * u * u * (p1.x - p0.x) + 6.0 * u * t * (p2.x - p1.x) + 3.0 * t * t * (p3.x - p2.x);
    let dy = 3.0 * u * u * (p1.y - p0.y) + 6.0 * u * t * (p2.y - p1.y) + 3.0 * t * t * (p3.y - p2.y);
    let len = (dx * dx + dy * dy).sqrt().max(0.001);
    vec2(-dy / len, dx / len)
}

fn draw_wave_horizon(painter: &egui::Painter, rect: Rect, time: f32) {
    let steps = 140usize;
    let mut mesh = egui::Mesh::default();
    let bot_y = rect.max.y + 2.0;
    for i in 0..=steps {
        let u = i as f32 / steps as f32;
        let x = rect.min.x + u * rect.width();
        let breeze = (time * 0.45 + u * 5.2).sin() * 2.5;
        let y_norm = if u < 0.34 {
            let k = u / 0.34;
            0.35 + (0.70 - 0.35) * (k * k * (3.0 - 2.0 * k))
        } else if u < 0.67 {
            let k = (u - 0.34) / 0.33;
            0.70 + (0.28 - 0.70) * (k * k * (3.0 - 2.0 * k))
        } else {
            let k = (u - 0.67) / 0.33;
            0.28 + (0.45 - 0.28) * (k * k * (3.0 - 2.0 * k))
        };
        let top_y = rect.min.y + y_norm * rect.height() + breeze;
        mesh.colored_vertex(pos2(x, top_y), NAVY_WAVE);
        mesh.colored_vertex(pos2(x, bot_y), NAVY_WAVE);
    }
    for i in 0..steps {
        let a = (i * 2) as u32;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn draw_leaf(painter: &egui::Painter, rect: Rect, spec: &LeafSpec, time: f32) {
    let scale = rect.width().min(rect.height()).max(400.0);
    let swing = vec2((time * 0.8 + spec.sway).sin() * 4.5, (time * 0.65 + spec.sway * 1.4).cos() * 2.5);
    let p0 = pt(rect, spec.p0.0, spec.p0.1);
    let p1 = pt(rect, spec.p1.0, spec.p1.1) + swing * 0.3;
    let p2 = pt(rect, spec.p2.0, spec.p2.1) + swing * 0.7;
    let p3 = pt(rect, spec.p3.0, spec.p3.1) + swing;

    let steps = 42usize;
    let half_w = spec.width * scale;
    let mut mesh = egui::Mesh::default();
    let mut spine = Vec::with_capacity(steps + 1);
    let mut normals = Vec::with_capacity(steps + 1);
    let mut left_w = Vec::with_capacity(steps + 1);
    let mut right_w = Vec::with_capacity(steps + 1);

    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let c = eval_cubic(p0, p1, p2, p3, t);
        let n = cubic_normal(p0, p1, p2, p3, t);
        let env = (t * std::f32::consts::PI).sin().powf(0.62) * (1.0 - t * 0.14);
        let ripple_l = 1.0 + spec.wave_amp * (t * spec.wave_freq).sin();
        let ripple_r = 1.0 + spec.wave_amp * (t * spec.wave_freq + 1.4).sin();
        let mut notch = 1.0_f32;
        if spec.wave_freq > 15.0 && spec.wave_amp < 0.1 {
            let d1 = (t - 0.42).abs();
            let d2 = (t - 0.72).abs();
            if d1 < 0.035 {
                notch = 0.35 + (d1 / 0.035) * 0.65;
            } else if d2 < 0.035 {
                notch = 0.40 + (d2 / 0.035) * 0.60;
            }
        }
        let wl = half_w * env * ripple_l * (1.0 + spec.asym) * notch;
        let wr = half_w * env * ripple_r * (1.0 - spec.asym).max(0.25);

        mesh.colored_vertex(c + n * wl, spec.fill);
        mesh.colored_vertex(c - n * wr, spec.fill);
        spine.push(c);
        normals.push(n);
        left_w.push(wl);
        right_w.push(wr);
    }
    for i in 0..steps {
        let a = (i * 2) as u32;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    painter.add(egui::Shape::mesh(mesh));

    if let Some(vein_col) = spec.vein {
        painter.add(egui::Shape::line(spine.clone(), Stroke::new(1.3, vein_col)));
        for idx in (6..steps.saturating_sub(4)).step_by(6) {
            let c = spine[idx];
            let n = normals[idx];
            let tip_f = spine[(idx + 4).min(steps)];
            let l_pt = c + n * (left_w[idx] * 0.72) + (tip_f - c) * 0.45;
            let r_pt = c - n * (right_w[idx] * 0.72) + (tip_f - c) * 0.45;
            painter.line_segment([c, l_pt], Stroke::new(0.95, vein_col));
            painter.line_segment([c, r_pt], Stroke::new(0.95, vein_col));
        }
    }

    if let Some(dot_col) = spec.stipple {
        for j in 0..56usize {
            let t = 0.28 + ((j * 37 + 13) % 66) as f32 / 100.0;
            let idx = ((t * steps as f32) as usize).min(steps);
            let u = ((j * 53 + 7) % 100) as f32 / 100.0 * 2.0 - 1.0;
            let span = if u >= 0.0 { left_w[idx] } else { right_w[idx] };
            let pos = spine[idx] + normals[idx] * (u * span * 0.82);
            let rad = 1.1 + ((j * 19) % 5) as f32 * 0.3;
            painter.circle_filled(pos, rad, dot_col.gamma_multiply(0.72));
        }
    }
}

fn draw_pinnate_frond(painter: &egui::Painter, rect: Rect, spec: &FrondSpec, time: f32) {
    let scale = rect.width().min(rect.height()).max(400.0);
    let swing = vec2((time * 0.9 + spec.sway).sin() * 5.0, (time * 0.7 + spec.sway).cos() * 2.5);
    let p0 = pt(rect, spec.p0.0, spec.p0.1);
    let p1 = pt(rect, spec.p1.0, spec.p1.1) + swing * 0.3;
    let p2 = pt(rect, spec.p2.0, spec.p2.1) + swing * 0.7;
    let p3 = pt(rect, spec.p3.0, spec.p3.1) + swing;

    let mut stem = Vec::with_capacity(28);
    for i in 0..=27 {
        stem.push(eval_cubic(p0, p1, p2, p3, i as f32 / 27.0));
    }
    painter.add(egui::Shape::line(stem, Stroke::new(1.8, spec.fill)));

    for k in 1..=spec.pairs {
        let t = 0.14 + (k as f32 / spec.pairs as f32) * 0.82;
        let base = eval_cubic(p0, p1, p2, p3, t);
        let n = cubic_normal(p0, p1, p2, p3, t);
        let fwd = vec2(n.y, -n.x);
        let taper = (1.1 - t * 0.65).clamp(0.32, 1.0);
        let len = spec.leaf_len * scale * taper;
        let wid = spec.leaf_w * scale * taper;
        for dir in [-1.0_f32, 1.0_f32] {
            let tip = base + n * (dir * len * 0.88) + fwd * (len * 0.52);
            let axis = tip - base;
            let axis_len = axis.length().max(1.0);
            let u_dir = axis / axis_len;
            let v_dir = vec2(-u_dir.y, u_dir.x);
            let mid = base + axis * 0.52;
            let mut pts = Vec::with_capacity(12);
            for s in 0..12 {
                let a = s as f32 * std::f32::consts::TAU / 12.0;
                pts.push(mid + u_dir * (a.cos() * axis_len * 0.5) + v_dir * (a.sin() * wid));
            }
            painter.add(egui::Shape::convex_polygon(pts, spec.fill, Stroke::NONE));
        }
    }
    // Terminal apex leaflet.
    let tip_dir = vec2(p3.x - p2.x, p3.y - p2.y);
    let dlen = tip_dir.length().max(1.0);
    let fwd = tip_dir / dlen;
    let side = vec2(-fwd.y, fwd.x) * (spec.leaf_w * scale * 0.45);
    let tip = p3 + fwd * (spec.leaf_len * scale * 0.42);
    painter.add(egui::Shape::convex_polygon(vec![p3, p3 + (tip - p3) * 0.45 + side, tip, p3 + (tip - p3) * 0.45 - side], spec.fill, Stroke::NONE));
}

fn draw_berry_sprig(painter: &egui::Painter, rect: Rect, origin: (f32, f32), anchor: (f32, f32), sway: f32, time: f32) {
    let scale = rect.width().min(rect.height()).max(400.0);
    let swing = vec2((time * 1.1 + sway).sin() * 4.5, (time * 0.8 + sway).cos() * 2.5);
    let p0 = pt(rect, origin.0, origin.1);
    let p3 = pt(rect, anchor.0, anchor.1) + swing;
    let p1 = p0.lerp(p3, 0.35) + vec2(-18.0, 22.0);
    let p2 = p0.lerp(p3, 0.72) + vec2(14.0, -14.0);

    let mut stem = Vec::with_capacity(20);
    for i in 0..=19 {
        stem.push(eval_cubic(p0, p1, p2, p3, i as f32 / 19.0));
    }
    painter.add(egui::Shape::line(stem, Stroke::new(1.8, EMERALD)));

    let branches = [(0.52_f32, -0.55_f32, 0.06_f32), (0.68, 0.65, 0.055), (0.84, -0.35, 0.05), (1.0, 0.15, 0.055)];
    for (idx, (t, angle, reach)) in branches.into_iter().enumerate() {
        let base = eval_cubic(p0, p1, p2, p3, t);
        let dir = vec2((p3.x - p0.x) * 0.01 + angle.sin(), (p3.y - p0.y) * 0.01 - angle.cos()).normalized();
        let twig_tip = base + dir * (reach * scale);
        painter.line_segment([base, twig_tip], Stroke::new(1.2, MINT_BRIGHT));

        for b in 0..7usize {
            let a = b as f32 * 0.92 + idx as f32 * 1.1;
            let dist = (4.0 + ((b * 7) % 10) as f32) * (scale / 850.0).max(0.75);
            let center = twig_tip + vec2(a.cos() * dist, a.sin() * dist);
            let r = (2.6 + ((b * 3 + idx) % 4) as f32 * 1.1) * (scale / 850.0).max(0.75);
            let col = if b % 3 == 0 { AQUA_CYAN } else { MINT_BRIGHT };
            painter.circle_filled(center, r, col);
        }
    }
}

/// Deep layered procedural botanical vector scene with subtle organic breeze motion.
fn paint_botanical_scene(ui: &mut Ui, rect: Rect) {
    let painter = ui.painter_at(rect);
    let time = ui.input(|i| i.time) as f32;

    // 1. Crisp paper canvas upper region.
    painter.rect_filled(rect, CornerRadius::ZERO, CANVAS_BG);

    // 2. Top-right hanging botanical berry spray descending above header edge.
    draw_berry_sprig(&painter, rect, (0.71, -0.02), (0.715, 0.13), 0.7, time);

    // 3. Back foliage blades rising behind the horizon wave.
    let back_blades = [
        LeafSpec {
            p0: (0.04, 0.60),
            p1: (0.05, 0.42),
            p2: (0.08, 0.28),
            p3: (0.125, 0.19),
            width: 0.022,
            wave_freq: 0.0,
            wave_amp: 0.0,
            asym: 0.0,
            fill: SLATE_LIGHT,
            vein: None,
            stipple: None,
            sway: 0.2,
        },
        LeafSpec {
            p0: (0.85, 0.44),
            p1: (0.81, 0.27),
            p2: (0.73, 0.18),
            p3: (0.635, 0.145),
            width: 0.024,
            wave_freq: 0.0,
            wave_amp: 0.0,
            asym: 0.0,
            fill: SLATE_LIGHT,
            vein: None,
            stipple: None,
            sway: 1.1,
        },
        LeafSpec {
            p0: (0.81, 0.50),
            p1: (0.79, 0.34),
            p2: (0.74, 0.24),
            p3: (0.685, 0.21),
            width: 0.032,
            wave_freq: 6.0,
            wave_amp: 0.12,
            asym: 0.12,
            fill: FOREST_DEEP,
            vein: None,
            stipple: None,
            sway: 1.7,
        },
        LeafSpec {
            p0: (0.84, 0.56),
            p1: (0.86, 0.39),
            p2: (0.84, 0.29),
            p3: (0.77, 0.22),
            width: 0.036,
            wave_freq: 4.0,
            wave_amp: 0.08,
            asym: 0.1,
            fill: MIDNIGHT_LEAF,
            vein: None,
            stipple: Some(SLATE_LIGHT),
            sway: 2.3,
        },
    ];
    for blade in &back_blades {
        draw_leaf(&painter, rect, blade, time);
    }

    // Center-right upright pinnate branch behind horizon.
    draw_pinnate_frond(
        &painter,
        rect,
        &FrondSpec {
            p0: (0.86, 0.58),
            p1: (0.91, 0.42),
            p2: (0.93, 0.29),
            p3: (0.945, 0.175),
            pairs: 9,
            leaf_len: 0.055,
            leaf_w: 0.015,
            fill: EMERALD,
            sway: 0.9,
        },
        time,
    );

    // 4. Sweeping deep midnight-navy S-curve horizon.
    draw_wave_horizon(&painter, rect, time);

    // 5. Left botanical group & center-dip flora.
    draw_leaf(
        &painter,
        rect,
        &LeafSpec {
            p0: (0.04, 0.96),
            p1: (0.05, 0.72),
            p2: (0.09, 0.53),
            p3: (0.16, 0.39),
            width: 0.036,
            wave_freq: 8.0,
            wave_amp: 0.08,
            asym: 0.05,
            fill: FOREST_DEEP,
            vein: Some(EMERALD),
            stipple: None,
            sway: 0.5,
        },
        time,
    );
    draw_pinnate_frond(
        &painter,
        rect,
        &FrondSpec {
            p0: (0.05, 1.02),
            p1: (0.06, 0.80),
            p2: (0.08, 0.62),
            p3: (0.115, 0.47),
            pairs: 8,
            leaf_len: 0.052,
            leaf_w: 0.016,
            fill: SLATE_BLUE,
            sway: 1.4,
        },
        time,
    );
    draw_leaf(
        &painter,
        rect,
        &LeafSpec {
            p0: (0.08, 1.02),
            p1: (0.10, 0.81),
            p2: (0.14, 0.65),
            p3: (0.20, 0.50),
            width: 0.052,
            wave_freq: 14.0,
            wave_amp: 0.18,
            asym: -0.05,
            fill: EMERALD,
            vein: Some(FOREST_DEEP),
            stipple: Some(AQUA_CYAN),
            sway: 2.0,
        },
        time,
    );
    draw_berry_sprig(&painter, rect, (0.05, 0.92), (0.20, 0.54), 1.9, time);

    // Center-basin turquoise pinnate fern & scalloped foreground leaves.
    draw_pinnate_frond(
        &painter,
        rect,
        &FrondSpec {
            p0: (0.37, 0.98),
            p1: (0.36, 0.82),
            p2: (0.33, 0.69),
            p3: (0.305, 0.57),
            pairs: 9,
            leaf_len: 0.034,
            leaf_w: 0.011,
            fill: AQUA_CYAN,
            sway: 2.6,
        },
        time,
    );
    draw_leaf(
        &painter,
        rect,
        &LeafSpec {
            p0: (0.24, 1.02),
            p1: (0.26, 0.90),
            p2: (0.31, 0.82),
            p3: (0.36, 0.77),
            width: 0.044,
            wave_freq: 10.0,
            wave_amp: 0.10,
            asym: 0.05,
            fill: EMERALD,
            vein: None,
            stipple: Some(AQUA_CYAN),
            sway: 1.2,
        },
        time,
    );
    draw_leaf(
        &painter,
        rect,
        &LeafSpec {
            p0: (0.43, 1.02),
            p1: (0.46, 0.84),
            p2: (0.50, 0.70),
            p3: (0.53, 0.59),
            width: 0.054,
            wave_freq: 15.0,
            wave_amp: 0.18,
            asym: 0.04,
            fill: EMERALD,
            vein: Some(FOREST_DEEP),
            stipple: Some(AQUA_CYAN),
            sway: 0.8,
        },
        time,
    );
    draw_leaf(
        &painter,
        rect,
        &LeafSpec {
            p0: (0.48, 1.02),
            p1: (0.52, 0.86),
            p2: (0.57, 0.74),
            p3: (0.615, 0.65),
            width: 0.056,
            wave_freq: 6.0,
            wave_amp: 0.05,
            asym: 0.0,
            fill: OCEAN_BLUE,
            vein: Some(SLATE_BLUE),
            stipple: None,
            sway: 1.5,
        },
        time,
    );

    // 6. Right hero tropical banana leaves & foreground deep botanical foliage.
    draw_leaf(
        &painter,
        rect,
        &LeafSpec {
            p0: (0.89, 0.54),
            p1: (0.78, 0.49),
            p2: (0.68, 0.42),
            p3: (0.59, 0.345),
            width: 0.068,
            wave_freq: 18.0,
            wave_amp: 0.07,
            asym: 0.15,
            fill: OCEAN_BLUE,
            vein: Some(SLATE_BLUE),
            stipple: Some(SLATE_LIGHT),
            sway: 0.4,
        },
        time,
    );
    draw_leaf(
        &painter,
        rect,
        &LeafSpec {
            p0: (0.91, 0.63),
            p1: (0.78, 0.61),
            p2: (0.67, 0.56),
            p3: (0.585, 0.505),
            width: 0.062,
            wave_freq: 16.0,
            wave_amp: 0.08,
            asym: -0.10,
            fill: SLATE_BLUE,
            vein: Some(NAVY_WAVE),
            stipple: Some(MIDNIGHT_LEAF),
            sway: 1.0,
        },
        time,
    );
    draw_pinnate_frond(
        &painter,
        rect,
        &FrondSpec {
            p0: (0.74, 1.02),
            p1: (0.74, 0.83),
            p2: (0.72, 0.68),
            p3: (0.70, 0.55),
            pairs: 9,
            leaf_len: 0.036,
            leaf_w: 0.011,
            fill: AQUA_CYAN,
            sway: 2.1,
        },
        time,
    );
    draw_leaf(
        &painter,
        rect,
        &LeafSpec {
            p0: (0.98, 1.12),
            p1: (0.94, 0.84),
            p2: (0.87, 0.62),
            p3: (0.825, 0.445),
            width: 0.062,
            wave_freq: 16.0,
            wave_amp: 0.16,
            asym: 0.04,
            fill: EMERALD,
            vein: Some(AQUA_CYAN),
            stipple: Some(AQUA_CYAN),
            sway: 1.6,
        },
        time,
    );
    draw_leaf(
        &painter,
        rect,
        &LeafSpec {
            p0: (0.62, 1.02),
            p1: (0.66, 0.87),
            p2: (0.71, 0.78),
            p3: (0.77, 0.72),
            width: 0.052,
            wave_freq: 12.0,
            wave_amp: 0.14,
            asym: 0.08,
            fill: FOREST_DEEP,
            vein: Some(EMERALD),
            stipple: Some(SLATE_LIGHT),
            sway: 2.5,
        },
        time,
    );
    draw_berry_sprig(&painter, rect, (0.83, 1.02), (0.82, 0.73), 0.3, time);
    draw_berry_sprig(&painter, rect, (0.91, 1.02), (0.93, 0.76), 1.8, time);
    let _ = Sense::hover();
}
