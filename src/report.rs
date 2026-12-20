//! What the tunnel is doing, for the terminal and for the window.
//!
//! The host and join code report through a [`Report`]. In the terminal it
//! only logs; in the window it also updates a shared [`RoomView`] that the
//! window draws every frame.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Game connections currently flowing through the tunnel.
pub static ACTIVE_LINKS: AtomicUsize = AtomicUsize::new(0);

pub fn active_links() -> usize {
    ACTIVE_LINKS.load(Ordering::Relaxed)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Idle,
    /// Host: opening the room.
    Opening,
    /// Host: room is open.
    Open,
    /// Friend: dialling the host.
    Connecting,
    /// Friend: in the room.
    Joined,
    /// Friend: lost the host, trying again.
    Retrying(String),
    /// Stopped with an error that retrying won't fix.
    Failed(String),
    /// Closed by the user.
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Good,
    Warn,
    Bad,
}

#[derive(Clone, Debug)]
pub struct LogLine {
    pub tone: Tone,
    pub text: String,
    pub at: Instant,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameView {
    pub name: String,
    pub product: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayerView {
    pub name: String,
    /// Ping to the host; `None` for the host itself.
    pub ping_ms: Option<u16>,
}

impl PlayerView {
    pub fn new(name: &str, ping: u16) -> Self {
        PlayerView { name: name.to_string(), ping_ms: (ping != u16::MAX).then_some(ping) }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RoomView {
    pub phase: Phase,
    pub code: String,
    /// Invite for friends over the internet, when the public address is known.
    pub invite: Option<String>,
    /// Invite for friends on the same Wi-Fi.
    pub lan_invite: Option<String>,
    pub port: u16,
    pub router_opened: bool,
    pub host_name: String,
    pub players: Vec<PlayerView>,
    pub games: Vec<GameView>,
    /// Extra TCP ports as (host port, local port).
    pub tcp_ports: Vec<(u16, u16)>,
    pub log: VecDeque<LogLine>,
}

struct Shared {
    view: Mutex<RoomView>,
    repaint: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone, Default)]
pub struct Report(Option<Arc<Shared>>);

impl Report {
    /// Terminal mode: log only.
    pub fn terminal() -> Self {
        Report(None)
    }

    /// Window mode: keep a view up to date and ask for a redraw on changes.
    pub fn window(repaint: impl Fn() + Send + Sync + 'static) -> (Self, Arc<dyn Fn() -> RoomView + Send + Sync>) {
        let shared = Arc::new(Shared { view: Mutex::new(RoomView::default()), repaint: Box::new(repaint) });
        let reader = shared.clone();
        (Report(Some(shared)), Arc::new(move || reader.view.lock().unwrap().clone()))
    }

    pub fn is_window(&self) -> bool {
        self.0.is_some()
    }

    pub fn update(&self, f: impl FnOnce(&mut RoomView)) {
        if let Some(s) = &self.0 {
            f(&mut s.view.lock().unwrap());
            (s.repaint)();
        }
    }

    fn line(&self, tone: Tone, text: String) {
        match tone {
            Tone::Info | Tone::Good => tracing::info!("{text}"),
            Tone::Warn => tracing::warn!("{text}"),
            Tone::Bad => tracing::error!("{text}"),
        }
        self.update(|v| {
            v.log.push_back(LogLine { tone, text, at: Instant::now() });
            while v.log.len() > 40 {
                v.log.pop_front();
            }
        });
    }

    pub fn info(&self, text: impl Into<String>) {
        self.line(Tone::Info, text.into());
    }
    pub fn good(&self, text: impl Into<String>) {
        self.line(Tone::Good, text.into());
    }
    pub fn warn(&self, text: impl Into<String>) {
        self.line(Tone::Warn, text.into());
    }
    pub fn bad(&self, text: impl Into<String>) {
        self.line(Tone::Bad, text.into());
    }

    pub fn phase(&self, phase: Phase) {
        self.update(|v| v.phase = phase);
    }
}
