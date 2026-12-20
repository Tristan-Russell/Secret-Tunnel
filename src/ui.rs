//! The Secret Tunnel window: a cosy pixel-art dungeon.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Painter, Pos2, Rect,
    Sense, Stroke, TextEdit, Vec2,
};
use tokio::sync::watch;

use crate::report::{self, Phase, Report, RoomView, Tone};
use crate::sprites as sp;
use crate::{client, host};

const W: f32 = 800.0;
const H: f32 = 600.0;

// Dungeon colours.
const BG: Color32 = Color32::from_rgb(0x1c, 0x15, 0x29);
const STONE: [Color32; 3] = [
    Color32::from_rgb(0x34, 0x28, 0x4a),
    Color32::from_rgb(0x3a, 0x2d, 0x52),
    Color32::from_rgb(0x2f, 0x24, 0x44),
];
const MORTAR: Color32 = Color32::from_rgb(0x22, 0x1a, 0x31);
const PANEL: Color32 = Color32::from_rgb(0x2a, 0x20, 0x3d);
const PANEL_LIGHT: Color32 = Color32::from_rgb(0x55, 0x45, 0x78);
const PANEL_DARK: Color32 = Color32::from_rgb(0x15, 0x10, 0x1f);
const PARCHMENT: Color32 = Color32::from_rgb(0xf1, 0xdf, 0xb6);
const PARCHMENT_DARK: Color32 = Color32::from_rgb(0xc8, 0xa8, 0x72);
const INK: Color32 = Color32::from_rgb(0x4a, 0x2e, 0x1f);
const TEXT: Color32 = Color32::from_rgb(0xec, 0xe4, 0xff);
const MUTED: Color32 = Color32::from_rgb(0xa8, 0x9c, 0xc8);

pub fn run() -> eframe::Result {
    let (rgba, w, h) = sp::to_rgba(sp::SLIME, 4, sp::MINT, sp::MINT);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Secret Tunnel")
            .with_inner_size([W, H])
            .with_min_inner_size([W, H])
            .with_resizable(false)
            .with_icon(egui::IconData {
                rgba,
                width: w,
                height: h,
            }),
        ..Default::default()
    };
    eframe::run_native(
        "Secret Tunnel",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Home,
    Join,
    Room,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Host,
    Friend,
}

struct Session {
    role: Role,
    stop: watch::Sender<bool>,
    view: Arc<dyn Fn() -> RoomView + Send + Sync>,
}

pub struct App {
    rt: tokio::runtime::Runtime,
    screen: Screen,
    screen_since: f64,
    name: String,
    invite: String,
    session: Option<Session>,
    copied_at: f64,
    /// Lets a test or screenshot open straight onto a screen.
    demo: Option<String>,
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "pixel".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/PixelifySans.ttf"
        ))),
    );
    fonts.font_data.insert(
        "title".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/PressStart2P-Regular.ttf"
        ))),
    );
    for fam in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(fam)
            .or_default()
            .insert(0, "pixel".into());
    }
    fonts.families.insert(
        FontFamily::Name("title".into()),
        vec!["title".into(), "pixel".into()],
    );
    ctx.set_fonts(fonts);
}

fn setup_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        s.visuals = egui::Visuals::dark();
        let v = &mut s.visuals;
        v.extreme_bg_color = PANEL_DARK;
        v.selection.bg_fill = Color32::from_rgb(0x6b, 0x4f, 0xb8);
        v.selection.stroke = Stroke::new(1.0, sp::GOLD);
        v.text_cursor.stroke = Stroke::new(2.0, sp::GOLD);
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.noninteractive,
        ] {
            w.corner_radius = 0.into();
            w.fg_stroke = Stroke::new(1.0, TEXT);
        }
        v.widgets.inactive.bg_stroke = Stroke::new(2.0, PANEL_LIGHT);
        v.widgets.hovered.bg_stroke = Stroke::new(2.0, sp::GOLD_DARK);
        v.widgets.active.bg_stroke = Stroke::new(2.0, sp::GOLD);
        s.text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(20.0));
    });
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_fonts(&cc.egui_ctx);
        setup_style(&cc.egui_ctx);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("start runtime");
        let mut app = App {
            rt,
            screen: Screen::Home,
            screen_since: 0.0,
            name: crate::default_name(),
            invite: String::new(),
            session: None,
            copied_at: -10.0,
            demo: std::env::var("SECRET_TUNNEL_DEMO").ok(),
        };
        if let Some(demo) = app.demo.clone() {
            app.start_demo(&demo, &cc.egui_ctx);
        }
        app
    }

    fn go(&mut self, screen: Screen, now: f64) {
        self.screen = screen;
        self.screen_since = now;
    }

    fn start_host(&mut self, ctx: &egui::Context, now: f64) {
        let opts = crate::host_opts(None, Some(self.name.clone()));
        self.start_host_with(opts, ctx, now);
    }

    fn start_host_with(&mut self, opts: host::HostOpts, ctx: &egui::Context, now: f64) {
        let (report, view, stop_tx, stop_rx) = new_session(ctx);
        self.rt.spawn(async move {
            if let Err(e) = host::run(opts, report.clone(), stop_rx).await {
                report.bad(format!("{e:#}"));
                report.phase(Phase::Failed(format!("{e:#}")));
            }
        });
        self.session = Some(Session {
            role: Role::Host,
            stop: stop_tx,
            view,
        });
        self.go(Screen::Room, now);
    }

    fn start_join(&mut self, ctx: &egui::Context, now: f64) {
        let (server, code) = client::parse_invite(&self.invite);
        let opts = client::JoinOpts {
            server,
            code: code.unwrap_or_default(),
            name: self.name.clone(),
            wc3_port: 6112,
        };
        let (report, view, stop_tx, stop_rx) = new_session(ctx);
        self.rt.spawn(async move {
            let _ = client::run(opts, report, stop_rx).await;
        });
        self.session = Some(Session {
            role: Role::Friend,
            stop: stop_tx,
            view,
        });
        self.go(Screen::Room, now);
    }

    fn leave(&mut self, now: f64) {
        if let Some(s) = self.session.take() {
            let _ = s.stop.send(true);
        }
        self.go(Screen::Home, now);
    }

    /// For screenshots and tests: SECRET_TUNNEL_DEMO=host|friend|join show
    /// made-up rooms; live-host:CODE and live-join:INVITE start real ones.
    fn start_demo(&mut self, demo: &str, ctx: &egui::Context) {
        if let Some(code) = demo.strip_prefix("live-host:") {
            let opts = crate::host_opts(Some(code.to_string()), Some(self.name.clone()));
            self.start_host_with(opts, ctx, 0.0);
            return;
        }
        if let Some(invite) = demo.strip_prefix("live-join:") {
            self.invite = invite.to_string();
            self.start_join(ctx, 0.0);
            return;
        }
        if demo == "join" {
            self.screen = Screen::Join;
            self.invite = "203.0.113.7:6200/K7PX9Q".into();
            return;
        }
        let role = if demo == "friend" {
            Role::Friend
        } else {
            Role::Host
        };
        let (report, view, stop_tx, _rx) = new_session(ctx);
        report.update(|v| {
            v.phase = if role == Role::Host {
                Phase::Open
            } else {
                Phase::Joined
            };
            v.code = "K7PX9Q".into();
            v.port = 6200;
            v.invite = Some("203.0.113.7:6200/K7PX9Q".into());
            v.lan_invite = Some("192.168.1.20:6200/K7PX9Q".into());
            v.router_opened = true;
            v.host_name = "Tristan".into();
            v.players = vec![
                "Tristan (host)".into(),
                "Bongani".into(),
                "Lerato".into(),
                "Sam".into(),
            ];
            v.games = vec![report::GameView {
                name: "Tristan's DotA 6.83".into(),
                product: "Frozen Throne".into(),
            }];
        });
        report.good("Your router opened port 6200 by itself.");
        report.good("The room is open. Room code: K7PX9Q");
        report.good("Found your game \"Tristan's DotA 6.83\" (Frozen Throne, patch version 26).");
        report.good("Bongani joined the party!");
        report.good("Lerato joined the party!");
        report.good("Sam joined the party!");
        report::ACTIVE_LINKS.store(3, std::sync::atomic::Ordering::Relaxed);
        self.session = Some(Session {
            role,
            stop: stop_tx,
            view,
        });
        self.screen = Screen::Room;
    }
}

type NewSession = (
    Report,
    Arc<dyn Fn() -> RoomView + Send + Sync>,
    watch::Sender<bool>,
    watch::Receiver<bool>,
);

fn new_session(ctx: &egui::Context) -> NewSession {
    let c = ctx.clone();
    let (report, view) = Report::window(move || c.request_repaint());
    let (stop_tx, stop_rx) = watch::channel(false);
    (report, view, stop_tx, stop_rx)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        ctx.request_repaint_after(Duration::from_millis(33));
        let full = ui.max_rect();
        let p = ui.painter().clone();

        draw_wall(&p, full, now);
        draw_motes(&p, full, now);
        draw_torch(
            &p,
            Pos2::new(full.left() + 36.0, full.top() + 34.0),
            now,
            0.0,
        );
        draw_torch(
            &p,
            Pos2::new(full.right() - 68.0, full.top() + 34.0),
            now,
            1.7,
        );
        draw_title(&p, Pos2::new(full.center().x, full.top() + 58.0), now);

        let body = Rect::from_min_max(
            Pos2::new(full.left() + 24.0, full.top() + 110.0),
            full.max - Vec2::new(24.0, 18.0),
        );
        match self.screen {
            Screen::Home => self.home(ui, &p, body, now),
            Screen::Join => self.join(ui, &p, body, now),
            Screen::Room => self.room(ui, &p, body, now),
        }

        // Fade in each new screen from the dark.
        let fade = 1.0 - ((now - self.screen_since) / 0.35).clamp(0.0, 1.0) as f32;
        if fade > 0.0 {
            p.rect_filled(full, 0.0, BG.gamma_multiply(fade));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(s) = self.session.take() {
            let _ = s.stop.send(true);
            // Give the host a moment to close the router port.
            std::thread::sleep(Duration::from_millis(300));
        }
    }
}

// ---------------------------------------------------------------- screens

impl App {
    fn home(&mut self, ui: &mut egui::Ui, p: &Painter, body: Rect, now: f64) {
        let ctx = ui.ctx().clone();
        text(
            p,
            Pos2::new(body.center().x, body.top() + 8.0),
            "Choose your path, adventurer",
            22.0,
            MUTED,
            Align2::CENTER_TOP,
        );

        let card_w = 330.0;
        let gap = 40.0;
        let top = body.top() + 52.0;
        let left = Rect::from_min_size(
            Pos2::new(body.center().x - card_w - gap / 2.0, top),
            Vec2::new(card_w, 250.0),
        );
        let right = Rect::from_min_size(
            Pos2::new(body.center().x + gap / 2.0, top),
            Vec2::new(card_w, 250.0),
        );

        if path_card(
            ui,
            p,
            left,
            now,
            "host",
            "HOST A ROOM",
            "Open a secret tunnel from your castle. Friends see your LAN game.",
            |p, c, t| {
                let bob = (t * 3.0).sin() as f32 * 3.0;
                sp::draw(
                    p,
                    sp::CHEST,
                    c + Vec2::new(-30.0 - 24.0, -26.0 + bob),
                    5.0,
                    sp::GOLD,
                    sp::GOLD,
                );
                sp::draw(
                    p,
                    sp::KEY,
                    c + Vec2::new(24.0, -6.0 - bob),
                    4.0,
                    sp::GOLD,
                    sp::GOLD,
                );
            },
        ) {
            self.start_host(&ctx, now);
        }
        if path_card(
            ui,
            p,
            right,
            now,
            "join",
            "JOIN A FRIEND",
            "Sneak into a friend's tunnel with the invite they sent you.",
            |p, c, t| {
                let step = (t * 4.0) as i64 % 2 == 0;
                let x = ((t * 1.5).sin() as f32) * 30.0;
                let sprite = if step { sp::HERO } else { sp::HERO_STEP };
                sp::draw(
                    p,
                    sprite,
                    c + Vec2::new(x - 25.0, -36.0),
                    5.0,
                    sp::LILAC,
                    sp::GOLD,
                );
            },
        ) {
            self.go(Screen::Join, now);
        }

        // Hero name.
        let y = top + 282.0;
        text(
            p,
            Pos2::new(body.center().x - 150.0, y + 16.0),
            "Hero name",
            20.0,
            MUTED,
            Align2::RIGHT_CENTER,
        );
        let field = Rect::from_min_size(
            Pos2::new(body.center().x - 136.0, y),
            Vec2::new(290.0, 32.0),
        );
        bevel(p, field.expand(4.0), PANEL_DARK, PANEL_DARK, PANEL_LIGHT);
        ui.put(
            field,
            TextEdit::singleline(&mut self.name)
                .font(FontId::proportional(20.0))
                .frame(egui::Frame::NONE)
                .char_limit(24),
        );

        text(
            p,
            Pos2::new(body.center().x, body.bottom() - 6.0),
            "Works with classic Warcraft III (Reign of Chaos and Frozen Throne) LAN games",
            16.0,
            MUTED.gamma_multiply(0.8),
            Align2::CENTER_BOTTOM,
        );
    }

    fn join(&mut self, ui: &mut egui::Ui, p: &Painter, body: Rect, now: f64) {
        let ctx = ui.ctx().clone();
        let scroll = Rect::from_min_size(
            Pos2::new(body.center().x - 300.0, body.top() + 20.0),
            Vec2::new(600.0, 250.0),
        );
        parchment(p, scroll);
        text(
            p,
            Pos2::new(scroll.center().x, scroll.top() + 36.0),
            "THE SECRET PASSWORD",
            15.0,
            INK,
            Align2::CENTER_CENTER,
        );
        text(
            p,
            Pos2::new(scroll.center().x, scroll.top() + 72.0),
            "Paste the invite your host sent (Ctrl+V)",
            20.0,
            INK.gamma_multiply(0.8),
            Align2::CENTER_CENTER,
        );
        let field = Rect::from_min_size(
            Pos2::new(scroll.left() + 60.0, scroll.top() + 104.0),
            Vec2::new(480.0, 40.0),
        );
        bevel(p, field.expand(4.0), PANEL_DARK, PANEL_DARK, PANEL_LIGHT);
        let edit = ui.put(
            field,
            TextEdit::singleline(&mut self.invite)
                .font(FontId::proportional(24.0))
                .hint_text("203.0.113.7:6200/K7PX9Q")
                .frame(egui::Frame::NONE)
                .align(egui::Align2::CENTER_CENTER),
        );
        let (server, code) = client::parse_invite(&self.invite);
        let ready = !server.is_empty() && code.is_some();
        let hint = if self.invite.trim().is_empty() {
            "It looks like address/CODE"
        } else if ready {
            "Looks good. The door is ready."
        } else {
            "That invite is missing the room code after the /"
        };
        text(
            p,
            Pos2::new(scroll.center().x, scroll.top() + 172.0),
            hint,
            18.0,
            INK.gamma_multiply(0.75),
            Align2::CENTER_CENTER,
        );
        sp::draw(
            p,
            sp::KEY,
            Pos2::new(scroll.left() + 20.0, scroll.top() + 196.0 + bob(now, 2.0)),
            4.0,
            sp::GOLD,
            sp::GOLD,
        );

        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let btn = Rect::from_center_size(
            Pos2::new(body.center().x + 90.0, scroll.bottom() + 60.0),
            Vec2::new(300.0, 56.0),
        );
        if (pixel_button(ui, p, btn, "ENTER THE TUNNEL", ready, now) || (enter && ready)) && ready {
            self.start_join(&ctx, now);
        }
        let back = Rect::from_center_size(
            Pos2::new(body.center().x - 160.0, scroll.bottom() + 60.0),
            Vec2::new(150.0, 56.0),
        );
        if pixel_button(ui, p, back, "BACK", true, now) {
            self.go(Screen::Home, now);
        }
    }

    fn room(&mut self, ui: &mut egui::Ui, p: &Painter, body: Rect, now: f64) {
        let Some(session) = &self.session else {
            self.go(Screen::Home, now);
            return;
        };
        let role = session.role;
        let v = (session.view)();
        let ctx = ui.ctx().clone();

        // Left: the room scroll.
        let left = Rect::from_min_size(body.min, Vec2::new(372.0, 250.0));
        parchment(p, left);
        let (title, line) = match (&v.phase, role) {
            (Phase::Idle | Phase::Opening, _) => {
                ("OPENING THE ROOM", "Lighting the torches...".to_string())
            }
            (Phase::Open, _) => ("ROOM CODE", String::new()),
            (Phase::Connecting, _) => ("DIGGING...", "Finding your friend's tunnel".to_string()),
            (Phase::Joined, _) => ("YOU'RE IN!", format!("{}'s room", v.host_name)),
            (Phase::Retrying(_), _) => ("TUNNEL CAVED IN", "Digging again in a moment".to_string()),
            (Phase::Failed(_), _) => ("THE DOOR IS SHUT", String::new()),
            (Phase::Closed, _) => ("ROOM CLOSED", String::new()),
        };
        text(
            p,
            Pos2::new(left.center().x, left.top() + 30.0),
            title,
            14.0,
            INK,
            Align2::CENTER_CENTER,
        );

        match (&v.phase, role) {
            (Phase::Open, Role::Host) => {
                wavy_code(
                    p,
                    Pos2::new(left.center().x, left.top() + 74.0),
                    &v.code,
                    now,
                );
                let (invite, label, ready) = match (&v.invite, &v.lan_invite) {
                    (Some(i), _) => (i.clone(), "COPY INVITE", true),
                    (None, Some(l)) => (l.clone(), "COPY WI-FI INVITE", true),
                    (None, None) => (
                        format!("<your IP>:{}/{}", v.port, v.code),
                        "COPY INVITE",
                        false,
                    ),
                };
                let heading = if v.invite.is_some() {
                    "Send friends this invite:"
                } else {
                    "Couldn't find your public address."
                };
                text(
                    p,
                    Pos2::new(left.center().x, left.top() + 116.0),
                    heading,
                    17.0,
                    INK.gamma_multiply(0.8),
                    Align2::CENTER_CENTER,
                );
                let shown = if v.invite.is_some() {
                    invite.clone()
                } else {
                    "Try Tailscale, or forward the port".to_string()
                };
                text(
                    p,
                    Pos2::new(left.center().x, left.top() + 142.0),
                    &shown,
                    20.0,
                    INK,
                    Align2::CENTER_CENTER,
                );
                let copy = Rect::from_center_size(
                    Pos2::new(left.center().x, left.top() + 186.0),
                    Vec2::new(230.0, 40.0),
                );
                let label = if now - self.copied_at < 1.5 {
                    "COPIED!"
                } else {
                    label
                };
                if pixel_button(ui, p, copy, label, ready, now) {
                    ctx.copy_text(invite.clone());
                    self.copied_at = now;
                }
                if let Some(lan) = &v.lan_invite {
                    text(
                        p,
                        Pos2::new(left.center().x, left.bottom() - 20.0),
                        format!("Same Wi-Fi: {lan}"),
                        16.0,
                        INK.gamma_multiply(0.65),
                        Align2::CENTER_CENTER,
                    );
                }
            }
            (Phase::Failed(why) | Phase::Retrying(why), _) => {
                wrapped(
                    p,
                    Rect::from_min_size(
                        left.min + Vec2::new(24.0, 56.0),
                        Vec2::new(left.width() - 48.0, 150.0),
                    ),
                    why,
                    18.0,
                    INK,
                );
            }
            _ => {
                text(
                    p,
                    Pos2::new(left.center().x, left.top() + 66.0),
                    &line,
                    22.0,
                    INK,
                    Align2::CENTER_CENTER,
                );
                if role == Role::Friend && v.phase == Phase::Joined {
                    let tip = "Open Warcraft III, go to Local Area Network, and the host's game appears in the list.";
                    wrapped(
                        p,
                        Rect::from_min_size(
                            left.min + Vec2::new(28.0, 96.0),
                            Vec2::new(left.width() - 56.0, 120.0),
                        ),
                        tip,
                        18.0,
                        INK.gamma_multiply(0.85),
                    );
                }
                if matches!(v.phase, Phase::Connecting | Phase::Opening | Phase::Idle) {
                    spinner(p, Pos2::new(left.center().x, left.top() + 150.0), now);
                }
            }
        }

        // Right: party and loot.
        let right = Rect::from_min_max(
            Pos2::new(left.right() + 20.0, body.top()),
            Pos2::new(body.right(), body.top() + 250.0),
        );
        bevel(p, right, PANEL, PANEL_LIGHT, PANEL_DARK);
        text(
            p,
            right.min + Vec2::new(16.0, 14.0),
            "PARTY",
            12.0,
            sp::GOLD,
            Align2::LEFT_TOP,
        );
        let mut y = right.top() + 40.0;
        let shown = v.players.len().min(5);
        for (i, name) in v.players.iter().take(shown).enumerate() {
            let (a, b) = hero_colours(name);
            let walk = ((now * 3.0 + i as f64) as i64) % 2 == 0;
            let sprite = if walk { sp::HERO } else { sp::HERO_STEP };
            sp::draw(
                p,
                sprite,
                Pos2::new(right.left() + 18.0, y + bob(now + i as f64, 1.5) - 4.0),
                2.0,
                a,
                b,
            );
            text(
                p,
                Pos2::new(right.left() + 48.0, y + 10.0),
                name,
                19.0,
                TEXT,
                Align2::LEFT_CENTER,
            );
            y += 28.0;
        }
        if v.players.len() > shown {
            text(
                p,
                Pos2::new(right.left() + 48.0, y + 6.0),
                format!("and {} more", v.players.len() - shown),
                16.0,
                MUTED,
                Align2::LEFT_CENTER,
            );
        }
        if v.players.is_empty() {
            text(
                p,
                Pos2::new(right.left() + 18.0, y + 8.0),
                "Nobody here yet",
                18.0,
                MUTED,
                Align2::LEFT_CENTER,
            );
        }

        let loot_top = right.top() + 186.0;
        p.rect_filled(
            Rect::from_min_size(
                Pos2::new(right.left() + 12.0, loot_top - 8.0),
                Vec2::new(right.width() - 24.0, 2.0),
            ),
            0.0,
            PANEL_LIGHT,
        );
        text(
            p,
            Pos2::new(right.left() + 16.0, loot_top),
            "LOOT",
            12.0,
            sp::GOLD,
            Align2::LEFT_TOP,
        );
        match v.games.first() {
            Some(g) => {
                sp::draw(
                    p,
                    sp::CHEST,
                    Pos2::new(right.left() + 16.0, loot_top + 20.0 + bob(now, 1.0)),
                    2.5,
                    sp::GOLD,
                    sp::GOLD,
                );
                let more = if v.games.len() > 1 {
                    format!(" (+{} more)", v.games.len() - 1)
                } else {
                    String::new()
                };
                text(
                    p,
                    Pos2::new(right.left() + 54.0, loot_top + 32.0),
                    format!("{}{more}", g.name),
                    19.0,
                    TEXT,
                    Align2::LEFT_CENTER,
                );
            }
            None => {
                let msg = match role {
                    Role::Host => "Host a LAN game in Warcraft III",
                    Role::Friend => "Waiting for the host's game",
                };
                text(
                    p,
                    Pos2::new(right.left() + 16.0, loot_top + 32.0),
                    msg,
                    18.0,
                    MUTED,
                    Align2::LEFT_CENTER,
                );
            }
        }

        // The tunnel itself.
        let tunnel = Rect::from_min_size(
            Pos2::new(body.left(), body.top() + 266.0),
            Vec2::new(body.width(), 78.0),
        );
        let live = matches!(v.phase, Phase::Open | Phase::Joined);
        draw_tunnel(
            p,
            tunnel,
            now,
            live,
            report::active_links(),
            v.players.len(),
        );

        // Quest log.
        let log = Rect::from_min_size(
            Pos2::new(body.left(), tunnel.bottom() + 12.0),
            Vec2::new(body.width() - 190.0, body.bottom() - tunnel.bottom() - 12.0),
        );
        bevel(p, log, PANEL_DARK, PANEL, PANEL_LIGHT);
        text(
            p,
            log.min + Vec2::new(12.0, 10.0),
            "QUEST LOG",
            10.0,
            MUTED,
            Align2::LEFT_TOP,
        );
        let lines: Vec<_> = v.log.iter().rev().take(4).collect();
        for (i, l) in lines.iter().enumerate() {
            let age = l.at.elapsed().as_secs_f32();
            let slide = (1.0 - (age / 0.3).min(1.0)) * 30.0;
            let col = match l.tone {
                Tone::Good => sp::MINT,
                Tone::Info => TEXT,
                Tone::Warn => sp::ORANGE,
                Tone::Bad => sp::RED,
            };
            let y = log.bottom() - 18.0 - i as f32 * 22.0;
            let alpha = 1.0 - i as f32 * 0.2;
            let max_w = log.width() - 40.0;
            let shown = ellipsize(p, &l.text, 17.0, max_w);
            text(
                p,
                Pos2::new(log.left() + 14.0 + slide, y),
                "*",
                17.0,
                sp::GOLD.gamma_multiply(alpha),
                Align2::LEFT_CENTER,
            );
            text(
                p,
                Pos2::new(log.left() + 28.0 + slide, y),
                shown,
                17.0,
                col.gamma_multiply(alpha),
                Align2::LEFT_CENTER,
            );
        }

        let leave_label = match (role, &v.phase) {
            (_, Phase::Failed(_) | Phase::Closed) => "BACK",
            (Role::Host, _) => "CLOSE ROOM",
            (Role::Friend, _) => "LEAVE",
        };
        let leave = Rect::from_min_max(
            Pos2::new(log.right() + 16.0, log.top() + 24.0),
            Pos2::new(body.right(), log.bottom() - 24.0),
        );
        if pixel_button(ui, p, leave, leave_label, true, now) {
            self.leave(now);
        }
    }
}

// ---------------------------------------------------------------- drawing

/// Draw text. Sizes under 16 use the chunky title font.
fn text(p: &Painter, pos: Pos2, s: impl ToString, size: f32, col: Color32, align: Align2) -> Rect {
    let font = if size < 16.0 {
        FontId::new(size, FontFamily::Name("title".into()))
    } else {
        FontId::proportional(size)
    };
    p.text(
        pos + Vec2::new(0.0, 2.0),
        align,
        s.to_string(),
        font.clone(),
        Color32::from_black_alpha(90),
    );
    p.text(pos, align, s.to_string(), font, col)
}

fn wrapped(p: &Painter, rect: Rect, s: &str, size: f32, col: Color32) {
    let galley = p.layout(s.to_string(), FontId::proportional(size), col, rect.width());
    p.galley(rect.min, galley, col);
}

fn ellipsize(p: &Painter, s: &str, size: f32, max_w: f32) -> String {
    let fits = |t: &str| {
        p.layout_no_wrap(t.to_string(), FontId::proportional(size), TEXT)
            .size()
            .x
            <= max_w
    };
    if fits(s) {
        return s.to_string();
    }
    let mut chars: Vec<char> = s.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let t: String = chars.iter().collect::<String>() + "...";
        if fits(&t) {
            return t;
        }
    }
    String::new()
}

fn bob(now: f64, amount: f32) -> f32 {
    ((now * 2.5).sin() as f32 * amount).round()
}

/// Cheap repeatable noise for the wall.
fn hash(a: i64, b: i64) -> u32 {
    let mut x = (a.wrapping_mul(374_761_393) ^ b.wrapping_mul(668_265_263)) as u64;
    x = (x ^ (x >> 13)).wrapping_mul(1_274_126_177);
    (x ^ (x >> 16)) as u32
}

fn draw_wall(p: &Painter, r: Rect, _now: f64) {
    p.rect_filled(r, 0.0, BG);
    let (bw, bh) = (40.0, 20.0);
    let rows = (r.height() / bh) as i64 + 1;
    let cols = (r.width() / bw) as i64 + 2;
    for row in 0..rows {
        let off = if row % 2 == 0 { 0.0 } else { -bw / 2.0 };
        for col in 0..cols {
            let h = hash(row, col);
            let min = Pos2::new(r.left() + off + col as f32 * bw, r.top() + row as f32 * bh);
            let brick = Rect::from_min_size(min, Vec2::new(bw - 4.0, bh - 4.0));
            p.rect_filled(brick, 0.0, STONE[(h % 3) as usize]);
            p.rect_filled(
                Rect::from_min_size(brick.min, Vec2::new(brick.width(), 4.0)),
                0.0,
                Color32::from_white_alpha(10),
            );
            p.rect_filled(
                Rect::from_min_size(
                    Pos2::new(brick.left(), brick.bottom() - 4.0),
                    Vec2::new(brick.width(), 4.0),
                ),
                0.0,
                MORTAR.gamma_multiply(0.6),
            );
            if h.is_multiple_of(11) {
                // A tuft of moss.
                let m = Pos2::new(brick.left() + (h % 7) as f32 * 4.0, brick.bottom() - 4.0);
                for (dx, dy) in [(0.0, 0.0), (4.0, 0.0), (4.0, -4.0), (8.0, 0.0)] {
                    p.rect_filled(
                        Rect::from_min_size(m + Vec2::new(dx, dy), Vec2::splat(4.0)),
                        0.0,
                        Color32::from_rgb(0x3f, 0x6e, 0x4f),
                    );
                }
            }
        }
    }
    // Darken the edges like torchlight falling off.
    for i in 0..6 {
        let a = 40 - i * 6;
        let inset = i as f32 * 8.0;
        p.rect_stroke(
            r.shrink(inset),
            0.0,
            Stroke::new(8.0, Color32::from_black_alpha(a as u8)),
            egui::StrokeKind::Inside,
        );
    }
}

/// Dust and fireflies drifting up.
fn draw_motes(p: &Painter, r: Rect, now: f64) {
    for i in 0..18i64 {
        let h = hash(i, 99);
        let speed = 12.0 + (h % 20) as f64;
        let x = r.left()
            + (h % 1000) as f32 / 1000.0 * r.width()
            + ((now * 0.8 + i as f64).sin() as f32) * 6.0;
        let travel = (now * speed + (h % 600) as f64) % (r.height() as f64 + 40.0);
        let y = r.bottom() + 20.0 - travel as f32;
        let twinkle = ((now * 3.0 + i as f64).sin() * 0.5 + 0.5) as f32;
        let col = if i % 3 == 0 { sp::GOLD } else { sp::SKY };
        let size = if i % 5 == 0 { 4.0 } else { 2.0 };
        p.rect_filled(
            Rect::from_center_size(Pos2::new(x.round(), y.round()), Vec2::splat(size)),
            0.0,
            col.gamma_multiply(0.25 + twinkle * 0.5),
        );
    }
}

fn draw_torch(p: &Painter, pos: Pos2, now: f64, phase: f64) {
    let scale = 4.0;
    // Warm glow.
    let flicker = ((now * 9.0 + phase).sin() * 0.5 + 0.5) as f32;
    for i in 0..5 {
        let radius = 30.0 + i as f32 * 14.0 + flicker * 4.0;
        p.circle_filled(
            pos + Vec2::new(16.0, 14.0),
            radius,
            Color32::from_rgba_unmultiplied(0xf3, 0x9b, 0x3a, 9),
        );
    }
    let frame = ((now * 8.0 + phase * 3.0) as usize) % 3;
    sp::draw(p, sp::FLAMES[frame], pos, scale, sp::ORANGE, sp::ORANGE);
    sp::draw(
        p,
        sp::TORCH,
        pos + Vec2::new(0.0, 7.0 * scale),
        scale,
        sp::ORANGE,
        sp::ORANGE,
    );
}

fn draw_title(p: &Painter, c: Pos2, now: f64) {
    let title = "SECRET TUNNEL";
    let font = FontId::new(30.0, FontFamily::Name("title".into()));
    let full = p
        .layout_no_wrap(title.into(), font.clone(), sp::GOLD)
        .size()
        .x;
    let mut x = c.x - full / 2.0;
    for (i, ch) in title.chars().enumerate() {
        let s = ch.to_string();
        let w = p.layout_no_wrap(s.clone(), font.clone(), sp::GOLD).size().x;
        let y = c.y + ((now * 3.0 - i as f64 * 0.35).sin() as f32 * 3.0).round();
        let pos = Pos2::new(x, y);
        p.text(
            pos + Vec2::new(3.0, 4.0),
            Align2::LEFT_CENTER,
            &s,
            font.clone(),
            OUTLINE_SHADOW,
        );
        p.text(
            pos + Vec2::new(0.0, 2.0),
            Align2::LEFT_CENTER,
            &s,
            font.clone(),
            sp::GOLD_DARK,
        );
        p.text(pos, Align2::LEFT_CENTER, &s, font.clone(), sp::GOLD);
        x += w;
    }
    // Mascot slime peeking over the title.
    let hop = (((now * 2.0).sin()).max(0.0) * 8.0) as f32;
    sp::draw(
        p,
        sp::SLIME,
        Pos2::new(c.x + full / 2.0 + 12.0, c.y - 30.0 - hop.round()),
        3.0,
        sp::MINT,
        sp::MINT,
    );
    // Sparkles around the title.
    for i in 0..3 {
        let t = now * 1.3 + i as f64 * 2.1;
        let a = (t.sin() * 0.5 + 0.5) as f32;
        let x = c.x - full / 2.0 + (hash(i, 7) % 1000) as f32 / 1000.0 * full;
        sp::draw_alpha(
            p,
            sp::SPARKLE,
            Pos2::new(x, c.y - 36.0 + (i as f32) * 4.0),
            2.0,
            sp::SKY,
            sp::SKY,
            a,
        );
    }
}

const OUTLINE_SHADOW: Color32 = Color32::from_rgb(0x0e, 0x0a, 0x14);

/// A chunky bevelled pixel panel.
fn bevel(p: &Painter, r: Rect, fill: Color32, light: Color32, dark: Color32) {
    p.rect_filled(r.expand(4.0), 0.0, sp::OUTLINE);
    p.rect_filled(r, 0.0, dark);
    p.rect_filled(
        Rect::from_min_max(r.min, r.max - Vec2::splat(4.0)),
        0.0,
        light,
    );
    p.rect_filled(r.shrink(4.0), 0.0, fill);
}

fn parchment(p: &Painter, r: Rect) {
    bevel(
        p,
        r,
        PARCHMENT,
        Color32::from_rgb(0xff, 0xf3, 0xd4),
        PARCHMENT_DARK,
    );
    // Rolled ends.
    for y in [r.top() - 6.0, r.bottom() - 6.0] {
        let roll = Rect::from_min_max(
            Pos2::new(r.left() - 10.0, y),
            Pos2::new(r.right() + 10.0, y + 12.0),
        );
        p.rect_filled(roll.expand(4.0), 0.0, sp::OUTLINE);
        p.rect_filled(roll, 0.0, PARCHMENT_DARK);
        p.rect_filled(
            Rect::from_min_size(roll.min, Vec2::new(roll.width(), 4.0)),
            0.0,
            PARCHMENT,
        );
    }
}

fn spinner(p: &Painter, c: Pos2, now: f64) {
    for i in 0..8 {
        let ang = i as f32 / 8.0 * std::f32::consts::TAU;
        let lit = ((now * 8.0) as i64 % 8) == i;
        let pos = c + Vec2::new(ang.cos(), ang.sin()) * 18.0;
        let col = if lit { sp::GOLD } else { PARCHMENT_DARK };
        p.rect_filled(
            Rect::from_center_size(Pos2::new(pos.x.round(), pos.y.round()), Vec2::splat(6.0)),
            0.0,
            col,
        );
    }
}

fn wavy_code(p: &Painter, c: Pos2, code: &str, now: f64) {
    let font = FontId::new(32.0, FontFamily::Name("title".into()));
    let cell = 40.0;
    let start = c.x - cell * code.chars().count() as f32 / 2.0 + cell / 2.0;
    for (i, ch) in code.chars().enumerate() {
        let y = c.y + ((now * 4.0 - i as f64 * 0.6).sin() as f32 * 3.0).round();
        let pos = Pos2::new(start + i as f32 * cell, y);
        p.text(
            pos + Vec2::new(2.0, 3.0),
            Align2::CENTER_CENTER,
            ch,
            font.clone(),
            PARCHMENT_DARK,
        );
        p.text(pos, Align2::CENTER_CENTER, ch, font.clone(), INK);
    }
}

/// A big clickable card on the home screen.
#[allow(clippy::too_many_arguments)]
fn path_card(
    ui: &mut egui::Ui,
    p: &Painter,
    r: Rect,
    now: f64,
    id: &str,
    title: &str,
    blurb: &str,
    art: impl Fn(&Painter, Pos2, f64),
) -> bool {
    let resp = ui.interact(r, ui.scope_id().with(id), Sense::click());
    let hovered = resp.hovered();
    let clicked = resp.clicked();
    let lift = if resp.is_pointer_button_down_on() {
        0.0
    } else if hovered {
        -6.0
    } else {
        0.0
    };
    let r = r.translate(Vec2::new(0.0, lift));
    let (fill, light) = if hovered {
        (Color32::from_rgb(0x36, 0x2a, 0x50), sp::GOLD)
    } else {
        (PANEL, PANEL_LIGHT)
    };
    bevel(p, r, fill, light, PANEL_DARK);
    if hovered {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let a = ((now * 6.0).sin() * 0.5 + 0.5) as f32;
        sp::draw_alpha(
            p,
            sp::SPARKLE,
            r.min + Vec2::new(12.0, 12.0),
            3.0,
            sp::GOLD,
            sp::GOLD,
            a,
        );
        sp::draw_alpha(
            p,
            sp::SPARKLE,
            Pos2::new(r.right() - 27.0, r.top() + 12.0),
            3.0,
            sp::GOLD,
            sp::GOLD,
            1.0 - a,
        );
    }
    art(p, Pos2::new(r.center().x, r.top() + 90.0), now);
    text(
        p,
        Pos2::new(r.center().x, r.top() + 158.0),
        title,
        14.0,
        if hovered { sp::GOLD } else { TEXT },
        Align2::CENTER_CENTER,
    );
    wrapped(
        p,
        Rect::from_min_size(
            Pos2::new(r.left() + 26.0, r.top() + 182.0),
            Vec2::new(r.width() - 52.0, 60.0),
        ),
        blurb,
        18.0,
        MUTED,
    );
    clicked
}

/// A chunky pixel button. Returns true when clicked.
fn pixel_button(
    ui: &mut egui::Ui,
    p: &Painter,
    r: Rect,
    label: &str,
    enabled: bool,
    now: f64,
) -> bool {
    let resp = ui.interact(
        r,
        ui.scope_id()
            .with(("btn", label, r.min.x as i32, r.min.y as i32)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && resp.hovered();
    let down = enabled && resp.is_pointer_button_down_on();
    let r = if down {
        r.translate(Vec2::new(0.0, 3.0))
    } else {
        r
    };
    let (fill, light, dark) = if !enabled {
        (
            Color32::from_rgb(0x3a, 0x33, 0x4a),
            Color32::from_rgb(0x4a, 0x43, 0x5c),
            PANEL_DARK,
        )
    } else if hovered {
        (
            Color32::from_rgb(0xff, 0xd8, 0x66),
            Color32::from_rgb(0xff, 0xf0, 0xb0),
            sp::GOLD_DARK,
        )
    } else {
        (sp::GOLD, Color32::from_rgb(0xff, 0xe8, 0x9a), sp::GOLD_DARK)
    };
    if !down && enabled {
        p.rect_filled(
            r.translate(Vec2::new(0.0, 4.0)).expand(4.0),
            0.0,
            Color32::from_black_alpha(120),
        );
    }
    bevel(p, r, fill, light, dark);
    let col = if enabled { INK } else { MUTED };
    let wiggle = if hovered {
        ((now * 10.0).sin() as f32).round()
    } else {
        0.0
    };
    text(
        p,
        r.center() + Vec2::new(0.0, wiggle),
        label,
        12.0,
        col,
        Align2::CENTER_CENTER,
    );
    if hovered {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn hero_colours(name: &str) -> (Color32, Color32) {
    const HOODS: [Color32; 6] = [sp::LILAC, sp::SKY, sp::PINK, sp::MINT, sp::ORANGE, sp::RED];
    let h = name
        .bytes()
        .fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    (HOODS[(h % 6) as usize], HOODS[((h / 7) % 6) as usize])
}

/// The tunnel between you and the host, with glowing packets travelling it.
fn draw_tunnel(p: &Painter, r: Rect, now: f64, live: bool, links: usize, party: usize) {
    // Earth around the tunnel.
    p.rect_filled(r.expand(4.0), 0.0, sp::OUTLINE);
    p.rect_filled(r, 0.0, Color32::from_rgb(0x4a, 0x33, 0x26));
    for i in 0..(r.width() / 8.0) as i64 {
        for j in 0..(r.height() / 8.0) as i64 {
            if hash(i, j + 500).is_multiple_of(9) {
                let m = Pos2::new(r.left() + i as f32 * 8.0, r.top() + j as f32 * 8.0);
                p.rect_filled(
                    Rect::from_min_size(m, Vec2::splat(4.0)),
                    0.0,
                    Color32::from_rgb(0x5e, 0x42, 0x30),
                );
            }
        }
    }
    let hole = Rect::from_min_max(
        Pos2::new(r.left() + 70.0, r.top() + 18.0),
        Pos2::new(r.right() - 70.0, r.bottom() - 18.0),
    );
    let dug = if live {
        1.0
    } else {
        ((now * 0.6) % 1.0) as f32
    };
    let hole = Rect::from_min_max(
        hole.min,
        Pos2::new(hole.left() + hole.width() * dug, hole.bottom()),
    );
    p.rect_filled(hole, 0.0, Color32::from_rgb(0x14, 0x0f, 0x1c));
    p.rect_filled(
        Rect::from_min_size(hole.min, Vec2::new(hole.width(), 4.0)),
        0.0,
        Color32::from_rgb(0x2b, 0x1f, 0x18),
    );

    // Your door on the left, the host's castle gate on the right.
    for (x, label) in [(r.left() + 14.0, "YOU"), (r.right() - 58.0, "HOST")] {
        let door = Rect::from_min_size(
            Pos2::new(x, r.top() + 10.0),
            Vec2::new(44.0, r.height() - 20.0),
        );
        bevel(
            p,
            door,
            Color32::from_rgb(0x7a, 0x4b, 0x2a),
            Color32::from_rgb(0x9a, 0x5e, 0x34),
            Color32::from_rgb(0x4e, 0x2e, 0x1b),
        );
        p.rect_filled(
            Rect::from_min_size(door.center() + Vec2::new(10.0, 0.0), Vec2::splat(4.0)),
            0.0,
            sp::GOLD,
        );
        text(
            p,
            Pos2::new(door.center().x, door.top() + 12.0),
            label,
            8.0,
            sp::GOLD,
            Align2::CENTER_CENTER,
        );
    }

    if !live {
        // A little hero digging.
        let x = hole.right() - 16.0;
        let frame = if (now * 6.0) as i64 % 2 == 0 {
            sp::HERO
        } else {
            sp::HERO_STEP
        };
        sp::draw(
            p,
            frame,
            Pos2::new(x, hole.center().y - 13.0),
            2.0,
            sp::LILAC,
            sp::GOLD,
        );
        return;
    }

    // Packets: more when games are talking.
    let count = 3 + links.min(6) * 2;
    let speed = if links > 0 { 0.45 } else { 0.15 };
    for i in 0..count {
        let dir = if i % 2 == 0 { 1.0 } else { -1.0 };
        let t = ((now * speed + i as f64 / count as f64) % 1.0) as f32;
        let t = if dir > 0.0 { t } else { 1.0 - t };
        let x = hole.left() + 8.0 + t * (hole.width() - 16.0);
        let lane = if dir > 0.0 { -10.0 } else { 10.0 };
        let c = Pos2::new(x.round(), hole.center().y + lane);
        let col = if dir > 0.0 { sp::SKY } else { sp::MINT };
        p.rect_filled(
            Rect::from_center_size(c, Vec2::splat(14.0)),
            0.0,
            col.gamma_multiply(0.18),
        );
        p.rect_filled(Rect::from_center_size(c, Vec2::splat(6.0)), 0.0, col);
        p.rect_filled(
            Rect::from_center_size(c - Vec2::new(dir * 8.0, 0.0), Vec2::splat(4.0)),
            0.0,
            col.gamma_multiply(0.5),
        );
    }
    // Party members strolling through.
    for i in 0..party.min(4) {
        let t = ((now * 0.08 + i as f64 * 0.27) % 1.0) as f32;
        let x = hole.left() + t * (hole.width() - 20.0);
        let frame = if (now * 5.0 + i as f64) as i64 % 2 == 0 {
            sp::HERO
        } else {
            sp::HERO_STEP
        };
        let (a, b) = hero_colours(&i.to_string());
        sp::draw(
            p,
            frame,
            Pos2::new(x.round(), hole.bottom() - 26.0),
            2.0,
            a,
            b,
        );
    }
}
