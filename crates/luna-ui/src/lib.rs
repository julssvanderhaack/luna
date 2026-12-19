//! Luna's window. Everything the user sees is drawn here; what it shows is
//! worked out in `luna-core` and asked of the system through `luna-platform`.

mod app;
mod draw;
mod fonts;
mod icons;
mod lineicons;
mod look;

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// ADM-04: `luna-rs --admin-helper`, the helper pkexec starts as root for
/// the administrator's folders. No window; the exit code.
pub fn admin_helper() -> i32 {
    luna_platform::admin::serve_stdio()
}

/// CHO-01: `luna-rs --chooser`, the desktop's file chooser on the session
/// bus, with no window of its own; each request opens a
/// `luna-rs --chooser-dialog`. The exit code.
pub fn chooser() -> i32 {
    #[cfg(all(target_os = "linux", feature = "chooser"))]
    {
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(e) => {
                eprintln!("luna-rs --chooser: {e}");
                return 1;
            }
        };
        luna_platform::chooser_bus::serve(Box::new(luna_platform::chooser::Children { exe }))
    }
    #[cfg(not(all(target_os = "linux", feature = "chooser")))]
    {
        eprintln!("luna-rs --chooser: this build has no file chooser");
        1
    }
}

/// CHO-07: the window of one request, read on the standard input; the
/// answer goes to the standard output (nothing if cancelled). The exit code.
pub fn chooser_dialog() -> i32 {
    use std::io::Read as _;
    let mut text = String::new();
    let _ = std::io::stdin().read_to_string(&mut text);
    let Some(request) = luna_core::chooser::Request::decode(&text) else {
        eprintln!("luna-rs --chooser-dialog: the request is not understood");
        return 1;
    };
    let viewport = egui::ViewportBuilder::default()
        .with_title(luna_core::chooser::title(request.kind, &request.title))
        .with_app_id("luna-rs")
        .with_inner_size([980.0, 640.0])
        .with_min_inner_size([480.0, 320.0]);
    let options = eframe::NativeOptions {
        viewport,
        clipboard_shortcuts: false,
        ..Default::default()
    };
    luna_core::kind::use_database(luna_core::mime::MimeDb::load(&luna_platform::mime_dirs()));
    let answer: Arc<std::sync::Mutex<Option<luna_core::chooser::Answer>>> = Arc::default();
    let slot = answer.clone();
    let shown = eframe::run_native(
        "luna-rs",
        options,
        Box::new(move |cc| {
            let mut app = app::App::with_settings(&cc.egui_ctx, None, luna_platform::config_file());
            app.ui_chooser_begin(&cc.egui_ctx, request, slot);
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = shown {
        eprintln!("luna-rs --chooser-dialog: {e}");
        return 1;
    }
    let answer = answer.lock().ok().and_then(|mut a| a.take());
    if let Some(answer) = answer {
        print!("{}", answer.encode());
    }
    0
}

/// Opens the window with a tab on each folder of `start` (with none, the
/// last session or the user's home) and returns when it closes.
pub fn run(start: Vec<PathBuf>) -> Result<(), String> {
    let viewport = egui::ViewportBuilder::default()
        .with_title("Luna")
        .with_app_id("luna-rs")
        .with_inner_size([1100.0, 700.0])
        .with_min_inner_size([480.0, 320.0]);
    let options = eframe::NativeOptions {
        viewport,
        // Ctrl+C, X and V come as keys, for Luna to decide: files in the
        // views, text in a text field (see `App::keys`). Left to the toolkit
        // they only work for text, and Ctrl+V with no text copied is lost.
        clipboard_shortcuts: false,
        ..Default::default()
    };
    // The event loop is ours, to hook up to the system's drag and drop
    // before the toolkit makes the window and its clipboard (see luna-dnd).
    let event_loop = winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    let slot: Arc<OnceLock<egui::Context>> = Arc::default();
    let wake = slot.clone();
    let dnd = luna_dnd::Dnd::listen(&event_loop, move || {
        if let Some(ctx) = wake.get() {
            ctx.request_repaint();
        }
    });
    // MOD-16: the system's own list of file types, where it has one.
    luna_core::kind::use_database(luna_core::mime::MimeDb::load(&luna_platform::mime_dirs()));
    let mut window = eframe::create_native(
        "luna-rs",
        options,
        Box::new(move |cc| {
            let _ = slot.set(cc.egui_ctx.clone());
            let mut app = app::App::new(&cc.egui_ctx, start);
            if let Some(dnd) = dnd {
                dnd.set_window(cc);
                app.dnd = Some(dnd);
            }
            Ok(Box::new(app))
        }),
        &event_loop,
    );
    event_loop.run_app(&mut window).map_err(|e| e.to_string())
}
