//! Strict cloud authentication entry gate for Desktop.
//!
//! Renders a high-density procedural pixel/vector animation filling the window,
//! with a centered welcome prompt and Login / Create Account card overlay.

use std::sync::mpsc::{Receiver, channel};

use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use serde_json::Value;

use crate::i18n::tr;
use crate::theme::{Tokens, regular, semibold};
use crate::{FigApp, widgets};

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

/// Draw the fullscreen animated Desktop Login Gate and centered authentication card.
pub fn show(app: &mut FigApp, ui: &mut Ui) {
    drain(app);
    let ctx = ui.ctx().clone();
    let t = Tokens::get(&ctx);
    let rect = ui.max_rect();

    paint_massive_animation(ui, rect, &t);

    let card_w = 380.0_f32.min((rect.width() - 40.0).max(260.0));
    let inner_w = (card_w - 48.0).max(200.0);
    egui::Area::new(egui::Id::unique("auth_gate_card")).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(&ctx, |ui| {
        egui::Frame::NONE
            .fill(t.panel.gamma_multiply(0.94))
            .stroke(Stroke::new(1.0, t.border))
            .corner_radius(CornerRadius::same(16))
            .inner_margin(24.0)
            .show(ui, |ui| {
                ui.set_width(inner_w);
                draw_card_contents(app, ui, &t, inner_w);
            });
    });

    ui.ctx().request_repaint();
}

fn draw_card_contents(app: &mut FigApp, ui: &mut Ui, t: &Tokens, w: f32) {
    ui.label(egui::RichText::new("sycnUI").font(semibold(20.0)).color(t.text));
    ui.add_space(4.0);
    ui.label(egui::RichText::new("Collaborative design & AI studio synced to your cloud workspace.").font(regular(12.0)).color(t.text_secondary));
    ui.label(egui::RichText::new("Sign in to unlock the editor, cloud files, and project chats.").font(regular(11.5)).color(t.text_tertiary));
    ui.add_space(12.0);

    ui.horizontal(|ui| {
        let sign_in_active = !app.ui.auth_gate.register_mode;
        if mode_tab_btn(ui, tr("Sign in"), sign_in_active, t).clicked() {
            app.ui.auth_gate.register_mode = false;
            app.ui.auth_gate.error = None;
        }
        ui.add_space(6.0);
        if mode_tab_btn(ui, tr("Register"), !sign_in_active, t).clicked() {
            app.ui.auth_gate.register_mode = true;
            app.ui.auth_gate.error = None;
        }
    });
    ui.add_space(10.0);

    if app.ui.auth_gate.register_mode {
        ui.label(egui::RichText::new(tr("Name")).size(11.0).color(t.text_secondary));
        let mut typed = app.ui.auth_gate.name.clone();
        widgets::text_input(ui, egui::Id::unique("auth_gate_name"), &mut typed, w, tr("Name"));
        app.ui.auth_gate.name = typed;
        ui.add_space(6.0);
    }

    ui.label(egui::RichText::new(tr("Email")).size(11.0).color(t.text_secondary));
    let mut email = app.ui.auth_gate.email.clone();
    widgets::text_input(ui, egui::Id::unique("auth_gate_email"), &mut email, w, "you@example.com");
    app.ui.auth_gate.email = email;
    ui.add_space(6.0);

    ui.label(egui::RichText::new(tr("Password")).size(11.0).color(t.text_secondary));
    let mut pw = app.ui.auth_gate.password.clone();
    let pw_edit = egui::TextEdit::singleline(&mut pw).password(true).desired_width(w).hint_text(tr("Password"));
    let pw_resp = ui.add_sized([w, 28.0], pw_edit);
    app.ui.auth_gate.password = pw;

    ui.add_space(6.0);
    ui.label(egui::RichText::new(tr("Server")).size(11.0).color(t.text_secondary));
    let mut srv = app.ui.auth_gate.server_url.clone();
    widgets::text_input(ui, egui::Id::unique("auth_gate_server"), &mut srv, w, DEFAULT_SERVER);
    app.ui.auth_gate.server_url = srv;

    if let Some(ref err) = app.ui.auth_gate.error {
        ui.add_space(6.0);
        ui.label(egui::RichText::new(err).size(11.5).color(t.danger));
    }

    ui.add_space(12.0);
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
    let btn_fg = if can_submit { t.accent_on } else { t.text_secondary };
    let btn_bg = if can_submit { t.accent } else { t.hover };
    let btn = egui::Button::new(egui::RichText::new(cta_label).font(semibold(13.0)).color(btn_fg))
        .fill(btn_bg)
        .stroke(Stroke::new(1.0, if can_submit { t.accent } else { t.border }))
        .corner_radius(CornerRadius::same(8))
        .min_size(vec2(w, 34.0));
    let enter_submit = pw_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let resp = ui.add(btn);
    if can_submit && (resp.clicked() || enter_submit) {
        start_auth_job(app);
    }
}

fn mode_tab_btn(ui: &mut Ui, label: &str, active: bool, t: &Tokens) -> egui::Response {
    let fill = if active { t.hover } else { Color32::TRANSPARENT };
    let fg = if active { t.text } else { t.text_secondary };
    ui.add(egui::Button::new(egui::RichText::new(label).size(12.0).color(fg)).fill(fill).corner_radius(CornerRadius::same(6)))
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
                    Ok(AuthSuccess { server_url: url, token, email, name, settings, documents, chats })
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

/// High-density procedural pixel & parametric vector field rendered behind the Desktop Login card.
fn paint_massive_animation(ui: &mut Ui, rect: Rect, t: &Tokens) {
    let painter = ui.painter_at(rect);
    let time = ui.input(|i| i.time) as f32;
    let center = rect.center();

    // Base deep studio gradient-like layered backdrop.
    painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(9, 12, 20));
    painter.circle_filled(
        center + vec2((time * 0.35).cos() * 110.0, (time * 0.27).sin() * 70.0),
        (rect.width().min(rect.height()) * 0.42).max(160.0),
        t.accent.gamma_multiply(0.065),
    );
    painter.circle_filled(
        center - vec2((time * 0.31).sin() * 130.0, (time * 0.23).cos() * 80.0),
        (rect.width().min(rect.height()) * 0.32).max(120.0),
        Color32::from_rgb(99, 102, 241).gamma_multiply(0.06),
    );

    // Parametric twin flowing vector ribbons across the viewport.
    for ribbon in 0..3 {
        let phase = ribbon as f32 * 2.1;
        let mut pts = Vec::with_capacity(64);
        for i in 0..64 {
            let u = i as f32 / 63.0;
            let x = rect.min.x + u * rect.width();
            let y = center.y + (u * 5.0 + time * 0.9 + phase).sin() * (48.0 + ribbon as f32 * 22.0) + (u * 9.0 - time * 0.6).cos() * 18.0;
            pts.push(pos2(x, y));
        }
        let col = if ribbon % 2 == 0 { t.accent.gamma_multiply(0.22) } else { Color32::from_rgb(139, 92, 246).gamma_multiply(0.18) };
        painter.add(egui::Shape::line(pts, Stroke::new(1.4, col)));
    }

    // High-density kinetic pixel matrix (14x9 lattice morphing continuously).
    let cols = 14usize;
    let rows = 9usize;
    let mut nodes: Vec<Pos2> = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            let fx = (c as f32 + 0.5) / cols as f32;
            let fy = (r as f32 + 0.5) / rows as f32;
            let seed = (r * cols + c) as f32 * 0.47;
            let dx = (time * 1.15 + seed).sin() * 22.0 + (time * 0.6 + fy * 4.0).cos() * 12.0;
            let dy = (time * 0.95 + seed * 1.3).cos() * 20.0 + (time * 0.5 + fx * 4.0).sin() * 12.0;
            let p = pos2(rect.min.x + fx * rect.width() + dx, rect.min.y + fy * rect.height() + dy);
            nodes.push(p);

            let pulse = 0.25 + 0.55 * (time * 1.8 + seed).sin().abs();
            let sz = 1.6 + 1.8 * pulse;
            painter.rect_filled(Rect::from_center_size(p, Vec2::splat(sz)), CornerRadius::same(1), t.accent.gamma_multiply(pulse * 0.75));
        }
    }

    // Subtle proximity vector mesh links between neighboring animated pixels.
    for r in 0..rows {
        for c in 0..cols {
            let idx = r * cols + c;
            let p = nodes[idx];
            if c + 1 < cols {
                let q = nodes[idx + 1];
                painter.line_segment([p, q], Stroke::new(0.6, t.accent.gamma_multiply(0.12)));
            }
            if r + 1 < rows {
                let q = nodes[idx + cols];
                painter.line_segment([p, q], Stroke::new(0.6, Color32::from_rgb(129, 140, 248).gamma_multiply(0.10)));
            }
        }
    }

    // Center rotating geometric craft reticle framing the Login card.
    let radius = (rect.width().min(rect.height()) * 0.34).max(200.0);
    for ring in 0..2 {
        let rr = radius + ring as f32 * 38.0;
        let rot = time * if ring == 0 { 0.25 } else { -0.18 };
        for seg in 0..12 {
            let a = rot + seg as f32 * std::f32::consts::TAU / 12.0;
            let b = a + 0.22;
            let p1 = center + vec2(a.cos() * rr, a.sin() * rr);
            let p2 = center + vec2(b.cos() * rr, b.sin() * rr);
            painter.line_segment([p1, p2], Stroke::new(1.0, t.accent.gamma_multiply(0.16)));
        }
    }
    let _ = Sense::hover();
}
