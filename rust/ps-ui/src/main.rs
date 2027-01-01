mod app;
mod daemon;
mod theme;

use anyhow::Result;
use app::{Launcher, Outcome};
use daemon::Command;
use eframe::egui;
use raw_window_handle::HasWindowHandle;
use ps_core::{Actions, Index, UsageStats};
use std::io::Write;
use std::process::{Child, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use theme::Metrics;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        // The launch path. Kept first and trivial: this is what the hotkey runs.
        Some("show") => client(Command::Show),
        Some("hide") => client(Command::Hide),
        Some("toggle") => client(Command::Toggle),
        Some("reload") => client(Command::Reload),
        Some("quit") => client(Command::Quit),
        Some("screenshot") => client(Command::Screenshot),
        Some("daemon") if cfg!(target_os = "macos") => run(true, load_index()?),
        Some("daemon") => window_daemon(),
        Some("ui") if args.get(1).map(String::as_str) == Some("--entries-stdin") => {
            STARTED_BY_LINUX_DAEMON.store(true, std::sync::atomic::Ordering::Relaxed);
            run(false, read_index_from_stdin()?)
        }
        Some("ui") | None => run(false, load_index()?),
        Some("search") => search(&args[1..].join(" ")),
        Some(other) => {
            eprintln!("unknown command: {other}");
            eprintln!("usage: ps [daemon|show|hide|toggle|reload|quit|ui|search <query>]");
            std::process::exit(2);
        }
    }
}

/// Poke a running daemon and exit. Deliberately does no other work: this process is on the
/// critical path between the hotkey and the window appearing.
fn client(command: Command) -> Result<()> {
    daemon::send(command)
}

fn load_index() -> Result<Index> {
    Ok(Index::from_entries(Actions::resolve().load_entries()?))
}

/// Entries for a window started by the Linux daemon arrive on stdin, already loaded.
fn read_index_from_stdin() -> Result<Index> {
    let mut json = Vec::new();
    std::io::Read::read_to_end(&mut std::io::stdin(), &mut json)?;
    Ok(Index::from_entries(ps_core::actions::parse_entries(&json)?))
}

/// Set in windows started by the Linux daemon, which must refresh its copy of the entries on reload
/// and hear about focus changes.
static STARTED_BY_LINUX_DAEMON: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn run(as_daemon: bool, index: Index) -> Result<()> {
    // Entries are loaded once, before this, into memory. Nothing on the search path ever reads a
    // file or spawns a process.
    if std::env::var("PS_DEBUG").is_ok() {
        eprintln!("loaded {} entries", index.len());
    }

    let (command_sender, command_receiver) = channel::<Command>();
    let pending_index: Arc<Mutex<Option<Index>>> = Arc::new(Mutex::new(None));
    let wake_handle: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));

    if as_daemon {
        let wake = wake_handle.clone();
        daemon::listen(command_sender.clone(), move || {
            if let Some(ctx) = wake.lock().unwrap().as_ref() {
                ctx.request_repaint();
            }
        })?;
    }

    // Open at the height of the empty-query listing. On Wayland a resize sent on the first frame,
    // before the compositor has configured the surface, is dropped, which left only the search row
    // on screen with the results cut off below it.
    let initial_height = Metrics::window_height(index.len().min(Metrics::MAX_VISIBLE_ROWS));

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([Metrics::WINDOW_WIDTH, initial_height])
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_visible(!as_daemon),
        // AppKit places the panel itself; elsewhere ask the platform to centre it.
        centered: cfg!(not(target_os = "macos")),
        ..Default::default()
    };

    let pending_for_app = pending_index.clone();
    let wake_for_app = wake_handle.clone();

    eframe::run_native(
        "PythonSearch",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            *wake_for_app.lock().unwrap() = Some(cc.egui_ctx.clone());

            ps_mac::hide_from_dock();

            let mut index = index;
            // Usage history is ~19 MB across thousands of small files; loading it inline would
            // delay the first frame for no good reason.
            let usage_ctx = cc.egui_ctx.clone();
            let usage_slot: Arc<Mutex<Option<UsageStats>>> = Arc::new(Mutex::new(None));
            let usage_writer = usage_slot.clone();
            std::thread::spawn(move || {
                let stats = UsageStats::load();
                *usage_writer.lock().unwrap() = Some(stats);
                usage_ctx.request_repaint();
            });
            index.refresh_boosts();

            Ok(Box::new(App {
                launcher: Launcher::new(index, Actions::resolve(), theme::dark_mode_now()),
                commands: command_receiver,
                pending_index: pending_for_app,
                pending_usage: usage_slot,
                focus_guard: None,
                visible: !as_daemon,
                as_daemon,
                chrome_applied: false,
                last_key_state: None,
                reported_focus: None,
                focus_settled: false,
                // In direct UI mode the window starts visible without going through `show`, so
                // the activation that grants keyboard focus has to be queued here instead.
                pending_front: !as_daemon,
                pending_out: false,
                last_height: initial_height,
            }))
        }),
    )
    .map_err(|error| anyhow::anyhow!("{error}"))
}

/// The daemon outside macOS.
///
/// winit cannot hide or re-show a window on Wayland, and eframe does not reliably return from
/// `run_native` there once its window is closed, so a resident hidden window does not work. Instead
/// each `show` runs the window in its own `ps_ui ui --entries-stdin` process. The entries are
/// loaded here once, at startup and on reload, and piped to it: opening a window never runs Python.
fn window_daemon() -> Result<()> {
    let mut entries = Actions::resolve().load_entries_json()?;

    let (command_sender, commands) = channel::<Command>();
    daemon::listen(command_sender, || {})?;

    let exe = std::env::current_exe()?;
    let mut window: Option<Child> = None;
    let mut state = WindowState::default();

    for command in commands {
        // A window closed with Esc, or by running an entry, has exited on its own; forget it so
        // the next toggle opens one instead of trying to close a window that is already gone.
        if let Some(child) = &mut window {
            if !matches!(child.try_wait(), Ok(None)) {
                window = None;
                state.closed();
            }
        }

        match state.action(command) {
            WindowAction::Open => {
                if let Some(child) = window.take() {
                    close_window(child);
                }
                window = spawn_window(&exe, &entries);
                state.opened(window.as_ref().map(Child::id));
            }
            WindowAction::Close => {
                if let Some(child) = window.take() {
                    close_window(child);
                }
                state.closed();
            }
            WindowAction::Reload => match Actions::resolve().load_entries_json() {
                Ok(fresh) => entries = fresh,
                Err(error) => eprintln!("reload failed: {error}"),
            },
            WindowAction::Exit => {
                if let Some(child) = window.take() {
                    close_window(child);
                }
                return Ok(());
            }
            WindowAction::Nothing => {}
        }
    }
    Ok(())
}

/// What `window_daemon` does in response to a command.
#[derive(Debug, PartialEq, Eq)]
enum WindowAction {
    /// Open a window, replacing one that is already open.
    Open,
    Close,
    Reload,
    Exit,
    Nothing,
}

/// The Linux daemon's view of its launcher window: which process it is, and whether it has focus.
///
/// Focus matters for `toggle` (Caps Lock). A window that lost focus may sit behind other windows,
/// where the user cannot see it. Closing it there would make the key look dead, and only the next
/// press would show the launcher. So `toggle` only hides a focused window and otherwise opens one.
#[derive(Debug, Default)]
struct WindowState {
    /// Process id of the running window, if any.
    pid: Option<u32>,
    /// Last focus the window reported. False until it reports, so a window that never got focus
    /// is brought back rather than closed.
    focused: bool,
}

impl WindowState {
    fn opened(&mut self, pid: Option<u32>) {
        self.pid = pid;
        self.focused = false;
    }

    fn closed(&mut self) {
        self.pid = None;
        self.focused = false;
    }

    fn action(&mut self, command: Command) -> WindowAction {
        let open = self.pid.is_some();
        match command {
            // A window still running may have lost focus and sit behind others, and Wayland does
            // not let it raise itself. So show always opens a new one, which comes up on top.
            Command::Show => WindowAction::Open,
            Command::Toggle if open && self.focused => WindowAction::Close,
            Command::Toggle => WindowAction::Open,
            Command::Hide if open => WindowAction::Close,
            Command::Hide => WindowAction::Nothing,
            Command::Reload => WindowAction::Reload,
            Command::Quit => WindowAction::Exit,
            // The framebuffer capture belongs to the window process, which the daemon does not reach.
            Command::Screenshot => WindowAction::Nothing,
            Command::Focus { pid, focused } => {
                // A report from a window already replaced or killed says nothing about this one.
                if self.pid == Some(pid) {
                    self.focused = focused;
                }
                WindowAction::Nothing
            }
        }
    }
}

fn spawn_window(exe: &std::path::Path, entries: &[u8]) -> Option<Child> {
    let spawned = std::process::Command::new(exe)
        .args(["ui", "--entries-stdin"])
        .stdin(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => {
            eprintln!("could not open the launcher window: {error}");
            return None;
        }
    };
    // Dropping the pipe after writing closes it, which ends the child's read.
    if let Some(mut stdin) = child.stdin.take() {
        if let Err(error) = stdin.write_all(entries) {
            eprintln!("could not send entries to the launcher window: {error}");
        }
    }
    Some(child)
}

fn close_window(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Reload the entries from Python, off the UI thread.
///
/// Loading costs ~150 ms of Python, so doing it inline would freeze the window — including the
/// spinner that is supposed to show it is working.
fn reload_in_background(
    pending: Arc<Mutex<Option<Index>>>,
    ctx: egui::Context,
) {
    std::thread::spawn(move || {
        match load_index() {
            Ok(fresh) => {
                *pending.lock().unwrap() = Some(fresh);
                if STARTED_BY_LINUX_DAEMON.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = daemon::send(Command::Reload);
                }
            }
            Err(error) => eprintln!("reload failed: {error}"),
        }
        ctx.request_repaint();
    });
}

struct App {
    launcher: Launcher,
    commands: Receiver<Command>,
    pending_index: Arc<Mutex<Option<Index>>>,
    pending_usage: Arc<Mutex<Option<UsageStats>>>,
    focus_guard: Option<ps_mac::FocusGuard>,
    visible: bool,
    as_daemon: bool,
    chrome_applied: bool,
    last_key_state: Option<bool>,
    /// Focus last reported to the Linux daemon, so it is only sent when it changes.
    reported_focus: Option<bool>,
    /// False between issuing a show and the panel actually becoming key.
    ///
    /// Activation is dispatched to the main queue, so for the first frames after a show the window
    /// is not key yet. Without this the panel would paint its unfocused (grey) styling on open and
    /// immediately drop its window level, fighting the activation still in flight.
    focus_settled: bool,
    /// Set by `show`, consumed in `ui` once the window handle is reachable. Taking key focus needs
    /// AppKit; eframe's `ViewportCommand::Focus` alone does not make an accessory-policy app key.
    pending_front: bool,
    pending_out: bool,
    /// Last height pushed to the window. Re-sending it every frame makes the resize echo back as a
    /// new frame, which spins the event loop at full tilt for no visual change.
    last_height: f32,
}

impl App {
    fn show(&mut self, ctx: &egui::Context) {
        if std::env::var("PS_DEBUG").is_ok() {
            eprintln!("show() called, visible was {}", self.visible);
        }
        // Deliberately no early return when already visible. The panel can be on screen without
        // being focused — the user clicked elsewhere, or another app stole activation — and in that
        // state the hotkey has to bring it back rather than do nothing. This mirrors the old
        // `focus_or_open` behaviour.
        if !self.visible {
            // Only capture the focus target when coming from hidden, so repeated shows do not
            // record the panel itself as the app to return to.
            self.focus_guard = Some(ps_mac::FocusGuard::capture());
        }
        self.launcher.reset();
        self.visible = true;
        // Not key until `order_front` lands; see `focus_settled`.
        self.focus_settled = false;
        // Force a reposition on the next frame: the panel follows the mouse's screen.
        self.last_height = 0.0;
        self.pending_front = true;
        self.pending_out = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        // `order_front` is AppKit only; elsewhere ask the compositor to focus the window.
        #[cfg(not(target_os = "macos"))]
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn hide(&mut self, ctx: &egui::Context) {
        if std::env::var("PS_DEBUG").is_ok() {
            eprintln!("hide() called, visible was {}", self.visible);
        }
        if !self.visible {
            return;
        }
        self.visible = false;
        self.pending_front = false;
        self.pending_out = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        ctx.request_repaint();
    }

    fn drain_commands(&mut self, ctx: &egui::Context, focused: bool) {
        while let Ok(command) = self.commands.try_recv() {
            match command {
                Command::Show => self.show(ctx),
                Command::Hide => self.hide(ctx),
                Command::Toggle => {
                    // Visible but unfocused means it sits behind another window: bring it back.
                    if self.visible && focused {
                        self.hide(ctx);
                    } else {
                        self.show(ctx);
                    }
                }
                Command::Reload => {
                    self.launcher.set_reloading(true);
                    reload_in_background(self.pending_index.clone(), ctx.clone());
                }
                Command::Quit => std::process::exit(0),
                // Only the Linux daemon tracks a child window's focus; here the window is our own.
                Command::Focus { .. } => {}
                Command::Screenshot => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                        egui::UserData::default(),
                    ));
                    ctx.request_repaint();
                }
            }
        }
    }

    /// Tell the Linux daemon that started this window when its focus changes; see `WindowState`.
    fn report_focus_to_daemon(&mut self, ctx: &egui::Context) {
        if !STARTED_BY_LINUX_DAEMON.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let Some(focused) = ctx.input(|i| i.viewport().focused) else {
            return;
        };
        if self.reported_focus == Some(focused) {
            return;
        }
        self.reported_focus = Some(focused);
        let _ = daemon::send(Command::Focus { pid: std::process::id(), focused });
    }

    fn apply_pending(&mut self, ctx: &egui::Context) {
        if let Some(fresh) = self.pending_index.lock().unwrap().take() {
            let count = fresh.len();
            self.launcher.replace_index(fresh);
            self.launcher.index_mut().refresh_boosts();
            let now = ctx.input(|i| i.time);
            self.launcher
                .show_toast(format!("Reloaded {count} entries"), now);
        }
        if let Some(mut usage) = self.pending_usage.lock().unwrap().take() {
            self.launcher.set_query_history(usage.take_recent_queries());
            self.launcher.index_mut().set_usage(usage);
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Fully transparent so the window's vibrancy layer shows through.
        [0.0, 0.0, 0.0, 0.0]
    }

    /// All window manipulation lives here rather than in `ui`.
    ///
    /// eframe runs no egui pass while the window is hidden — it calls `logic` instead — so any
    /// show/hide work driven from `ui` would never run once the panel was hidden, leaving it stuck
    /// on screen. `logic` is also outside the egui pass, which is where AppKit calls belong.
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // Closed from outside (window manager, Alt+F4): exit for the same reason as on Esc.
        if !self.as_daemon && ctx.input(|i| i.viewport().close_requested()) {
            std::process::exit(0);
        }
        let handle = frame.window_handle().ok().map(|handle| handle.as_raw());
        self.drain_commands(ctx, handle.is_some_and(ps_mac::is_key_window));
        self.apply_pending(ctx);
        self.report_focus_to_daemon(ctx);

        let Some(handle) = handle else {
            return;
        };

        if !self.chrome_applied {
            ps_mac::apply_panel_chrome(handle, Metrics::CORNER_RADIUS as f64);
            self.chrome_applied = true;
        }

        if self.pending_out {
            self.pending_out = false;
            ps_mac::order_out(handle);
            // Hand focus back only after the panel is off screen, otherwise macOS bounces it back.
            if let Some(guard) = self.focus_guard.take() {
                guard.restore();
            }
        }

        if self.pending_front {
            self.pending_front = false;
            ps_mac::order_front(handle);
        }

        if self.visible {
            #[cfg(target_os = "macos")]
            let is_key = ps_mac::is_key_window(handle);
            // The AppKit query has no equivalent elsewhere; egui tracks focus from winit events.
            #[cfg(not(target_os = "macos"))]
            let is_key = ctx.input(|i| i.viewport().focused.unwrap_or(true));

            if !self.focus_settled {
                // Still waiting for the activation to take effect. Keep rendering as focused, and
                // do not touch the window level, until the panel really is key.
                if is_key {
                    self.focus_settled = true;
                } else {
                    ctx.request_repaint();
                    return;
                }
            }

            self.launcher.set_focused(is_key);
            if self.last_key_state != Some(is_key) {
                self.last_key_state = Some(is_key);
                // Only stay above other windows while focused. Clicking another window should put
                // the panel behind it rather than leave it obstructing whatever the user moved to.
                ps_mac::set_floating(handle, is_key);
                ctx.request_repaint();
                if std::env::var("PS_DEBUG").is_ok() {
                    eprintln!("key status changed: isKey={is_key}");
                }
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Deliver any framebuffer capture requested through `ps_ui screenshot`.
        let shots: Vec<_> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
                .collect()
        });
        for shot in shots {
            save_screenshot(&shot);
        }

        if !self.visible {
            return;
        }

        // An idle window gets no frames, so a focus change elsewhere would leave the styling
        // stale. Four ticks a second is enough to keep it honest and costs nothing measurable.
        ctx.request_repaint_after(std::time::Duration::from_millis(250));

        self.launcher.set_dark_mode(theme::dark_mode_now());

        let outcome = self.launcher.ui(ui);

        if self.launcher.reload_requested {
            self.launcher.reload_requested = false;
            self.launcher.set_reloading(true);
            reload_in_background(self.pending_index.clone(), ctx.clone());
        }

        // Grow and shrink with the result list, then re-centre so the panel stays put visually.
        let height = self.launcher.desired_height();
        if (height - self.last_height).abs() > 0.5 {
            self.last_height = height;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                Metrics::WINDOW_WIDTH,
                height,
            )));
            if let Ok(handle) = frame.window_handle() {
                ps_mac::center_on_active_screen(
                    handle.as_raw(),
                    Metrics::WINDOW_WIDTH as f64,
                    height as f64,
                );
            }
        }

        if let Outcome::Hide = outcome {
            if self.as_daemon {
                self.hide(&ctx);
            } else {
                // Exit rather than close: on Wayland eframe does not reliably return from a closed
                // window, and a lingering process would look like an open launcher to the daemon.
                std::process::exit(0);
            }
        }
    }
}

fn search(query: &str) -> Result<()> {
    let started = std::time::Instant::now();
    let mut index = load_index()?;
    let loaded = started.elapsed();

    let usage_started = std::time::Instant::now();
    index.set_usage(UsageStats::load());
    let usage_loaded = usage_started.elapsed();

    let search_started = std::time::Instant::now();
    let matches = index.search(query);
    let searched = search_started.elapsed();

    for m in matches.iter().take(10) {
        let entry = index.entry(m.index);
        println!(
            "{:>8.1}  [{:<4}] {:<50} {}",
            m.score,
            entry.entry_type.label(),
            truncate(&entry.key, 50),
            truncate(entry.display_content(), 60)
        );
    }

    eprintln!(
        "\n{} entries | load {:.1?} | usage {:.1?} | search {:.3?} | {} matches",
        index.len(),
        loaded,
        usage_loaded,
        searched,
        matches.len()
    );
    Ok(())
}

/// One line of at most `width` characters: a multi-line value's lines are run together first.
fn truncate(value: &str, width: usize) -> String {
    let value = value.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("  ");
    if value.chars().count() <= width {
        return value;
    }
    let kept: String = value.chars().take(width.saturating_sub(1)).collect();
    format!("{kept}…")
}

/// Write a captured framebuffer to `~/.python_search/screenshot.png`.
fn save_screenshot(image: &egui::ColorImage) {
    let path = dirs::home_dir()
        .map(|home| home.join(".python_search/screenshot.png"))
        .unwrap_or_else(|| std::path::PathBuf::from("screenshot.png"));

    let width = image.width() as u32;
    let height = image.height() as u32;
    let mut buffer = Vec::with_capacity((width * height * 4) as usize);
    for pixel in &image.pixels {
        let [r, g, b, a] = pixel.to_array();
        buffer.extend_from_slice(&[r, g, b, a]);
    }

    match image::RgbaImage::from_raw(width, height, buffer) {
        Some(rgba) => match rgba.save(&path) {
            Ok(()) => eprintln!("screenshot written to {}", path.display()),
            Err(error) => eprintln!("could not write screenshot: {error}"),
        },
        None => eprintln!("screenshot buffer had unexpected size"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(open: bool, focused: bool) -> WindowState {
        let mut state = WindowState::default();
        if open {
            state.opened(Some(1));
            state.action(Command::Focus { pid: 1, focused });
        }
        state
    }

    /// What the user sees on screen.
    #[derive(Debug, PartialEq, Eq, Clone, Copy)]
    enum Seen {
        /// The launcher is up, in front, with keyboard focus.
        Launcher,
        /// No launcher window is open.
        Nothing,
        /// A launcher window is open but buried behind another window.
        Buried,
    }

    /// Drives `WindowState` the way `window_daemon` does, with a fake window process whose focus
    /// the test moves around like a user clicking other windows.
    struct Desktop {
        state: WindowState,
        /// The running window: (pid, focused, exited).
        window: Option<(u32, bool, bool)>,
        next_pid: u32,
    }

    impl Desktop {
        fn new() -> Self {
            Desktop { state: WindowState::default(), window: None, next_pid: 100 }
        }

        fn seen(&self) -> Seen {
            match self.window {
                Some((_, true, false)) => Seen::Launcher,
                Some((_, false, false)) => Seen::Buried,
                _ => Seen::Nothing,
            }
        }

        fn send(&mut self, command: Command) {
            // Same reaping as the daemon loop.
            if matches!(self.window, Some((_, _, true))) {
                self.window = None;
                self.state.closed();
            }
            match self.state.action(command) {
                WindowAction::Open => {
                    self.next_pid += 1;
                    self.state.opened(Some(self.next_pid));
                    // A fresh window comes up in front and reports its focus.
                    self.window = Some((self.next_pid, true, false));
                    self.report_focus();
                }
                WindowAction::Close => {
                    self.window = None;
                    self.state.closed();
                }
                _ => {}
            }
        }

        fn report_focus(&mut self) {
            if let Some((pid, focused, false)) = self.window {
                self.state.action(Command::Focus { pid, focused });
            }
        }

        /// Caps Lock runs `ps_ui toggle`.
        fn caps_lock(&mut self) -> Seen {
            let before = self.seen();
            self.send(Command::Toggle);
            let after = self.seen();
            assert!(
                after == Seen::Launcher || after == Seen::Nothing,
                "Caps Lock left the launcher {after:?} (was {before:?})"
            );
            assert_ne!(
                (before, after),
                (Seen::Buried, Seen::Nothing),
                "Caps Lock closed a launcher the user could not see, so the press looked dead"
            );
            if before == Seen::Launcher {
                assert_eq!(after, Seen::Nothing, "Caps Lock on a focused launcher must hide it");
            } else {
                assert_eq!(after, Seen::Launcher, "Caps Lock must show the launcher");
            }
            after
        }

        fn click_another_window(&mut self) {
            if let Some(window) = &mut self.window {
                window.1 = false;
            }
            self.report_focus();
        }

        fn click_the_launcher(&mut self) {
            if let Some(window) = &mut self.window {
                window.1 = true;
            }
            self.report_focus();
        }

        /// Esc or running an entry: the window process exits on its own.
        fn window_exits(&mut self) {
            if let Some(window) = &mut self.window {
                window.2 = true;
            }
        }
    }

    #[test]
    fn every_caps_lock_press_shows_or_hides_the_launcher() {
        let mut desktop = Desktop::new();
        assert_eq!(desktop.caps_lock(), Seen::Launcher);
        assert_eq!(desktop.caps_lock(), Seen::Nothing);
        assert_eq!(desktop.caps_lock(), Seen::Launcher);

        // The bug: the launcher lost focus to another window, and Caps Lock closed it unseen.
        desktop.click_another_window();
        assert_eq!(desktop.caps_lock(), Seen::Launcher);
        assert_eq!(desktop.caps_lock(), Seen::Nothing);

        // Closed with Esc / by running an entry, then Caps Lock again.
        desktop.caps_lock();
        desktop.window_exits();
        assert_eq!(desktop.caps_lock(), Seen::Launcher);

        // Focus goes away and comes back before the press.
        desktop.click_another_window();
        desktop.click_the_launcher();
        assert_eq!(desktop.caps_lock(), Seen::Nothing);
    }

    #[test]
    fn caps_lock_works_through_every_sequence_of_user_actions() {
        // Every sequence of four user actions between presses, each followed by Caps Lock.
        #[derive(Clone, Copy, Debug)]
        enum Step {
            CapsLock,
            ClickAway,
            ClickLauncher,
            Exit,
        }
        let steps = [Step::CapsLock, Step::ClickAway, Step::ClickLauncher, Step::Exit];
        for a in steps {
            for b in steps {
                for c in steps {
                    for d in steps {
                        let mut desktop = Desktop::new();
                        for step in [a, b, c, d] {
                            match step {
                                Step::CapsLock => {}
                                Step::ClickAway => desktop.click_another_window(),
                                Step::ClickLauncher => desktop.click_the_launcher(),
                                Step::Exit => desktop.window_exits(),
                            }
                            desktop.caps_lock();
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_window_that_has_not_reported_focus_yet_is_brought_back() {
        let mut state = WindowState::default();
        state.opened(Some(5));
        assert_eq!(state.action(Command::Toggle), WindowAction::Open);
    }

    #[test]
    fn focus_reports_from_a_replaced_window_are_ignored() {
        let mut state = WindowState::default();
        state.opened(Some(1));
        state.opened(Some(2));
        state.action(Command::Focus { pid: 1, focused: true });
        assert_eq!(state.action(Command::Toggle), WindowAction::Open);
        state.action(Command::Focus { pid: 2, focused: true });
        assert_eq!(state.action(Command::Toggle), WindowAction::Close);
    }

    #[test]
    fn a_closed_window_forgets_its_focus() {
        let mut state = state(true, true);
        state.closed();
        assert_eq!(state.action(Command::Toggle), WindowAction::Open);
    }

    #[test]
    fn show_always_opens_a_new_window() {
        for (open, focused) in [(false, false), (true, false), (true, true)] {
            assert_eq!(state(open, focused).action(Command::Show), WindowAction::Open);
        }
    }

    #[test]
    fn toggle_closes_only_a_focused_window() {
        assert_eq!(state(true, true).action(Command::Toggle), WindowAction::Close);
        assert_eq!(state(true, false).action(Command::Toggle), WindowAction::Open);
        assert_eq!(state(false, false).action(Command::Toggle), WindowAction::Open);
    }

    #[test]
    fn hide_only_acts_on_an_open_window() {
        assert_eq!(state(true, true).action(Command::Hide), WindowAction::Close);
        assert_eq!(state(true, false).action(Command::Hide), WindowAction::Close);
        assert_eq!(state(false, false).action(Command::Hide), WindowAction::Nothing);
    }

    #[test]
    fn reload_quit_and_screenshot_do_not_depend_on_the_window() {
        for open in [true, false] {
            assert_eq!(state(open, true).action(Command::Reload), WindowAction::Reload);
            assert_eq!(state(open, true).action(Command::Quit), WindowAction::Exit);
            assert_eq!(state(open, true).action(Command::Screenshot), WindowAction::Nothing);
        }
    }
}
