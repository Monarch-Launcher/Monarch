use std::{path::PathBuf, sync::{Arc, RwLock}};
use iced::Task;
use std::fmt::Debug;

use monarch_core::monarch_utils::monarch_settings::Settings;

pub struct Webview {
    pub webview: wry::WebView,
    pub is_visible: bool,
    _context: Option<wry::WebContext>,
}

/// Margin around the centered webview modal as a fraction of the window size
/// (7.5% on each side, so the modal spans 85% of the window).
pub const MODAL_MARGIN_RATIO: f32 = 0.075;

/// Height of the toolbar the webview modal renders above the webview. The
/// native webview is positioned directly below it (see `modal_rect`).
pub const TOOLBAR_HEIGHT: f32 = 50.0;

impl Debug for Webview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Webview").field("webview", &"CANNOT DISPLAY").field("_context", &self._context).finish()
    }
}
unsafe impl Send for Webview {}
unsafe impl Sync for Webview {}

impl Webview {
    /// Creates a webview as a child of the given window.
    ///
    /// Returns `None` when the webview could not be created (e.g. the window
    /// is not an X11 window, which wry's WebKitGTK backend requires). The
    /// caller decides how to surface the failure.
    pub fn new(url: String, size: wry::Rect, app_id: iced::window::Id) -> Task<Option<Self>> {
        #[cfg(target_os = "linux")]
        init_platform();

        iced::window::run(app_id, move |window| {
            wry::WebViewBuilder::new()
                .with_url(url)
                .with_bounds(size)
                .with_visible(true)
                .with_on_page_load_handler(|event, url| {
                    // Report every page the webview starts loading to the GUI,
                    // so the modal toolbar always shows what is displayed.
                    if matches!(event, wry::PageLoadEvent::Started) {
                        if let Some(sender) = crate::gui::GUI_SENDER.lock().unwrap().as_mut() {
                            let _ = sender.unbounded_send(
                                crate::gui::AppMessage::WebViewModal(
                                    crate::gui::components::modal::webview_modal::Message::UrlChanged(
                                        url,
                                    ),
                                ),
                            );
                        }
                    }
                })
                .build_as_child(&window)
                .map(|webview| Self {
                    webview,
                    is_visible: true,
                    _context: None,
                })
                .ok()
        })
    }

    /// Calculates the wry::Rect the webview modal occupies, in **physical**
    /// pixels: a centered card spanning 85% of the window, sitting directly
    /// below a matching toolbar rendered by iced (see `WebviewModal::view`).
    ///
    /// Physical bounds bypass wry's internal logical->physical conversion,
    /// which guesses the scale factor from the monitor's EDID and frequently
    /// disagrees with the scale factor winit/iced actually render with,
    /// misplacing the webview. `scale` must be the window's real scale factor
    /// (see `iced::window::scale_factor`).
    pub fn modal_rect(window_size: iced::Size, scale: f32) -> wry::Rect {
        let scale = if scale > 0.0 { scale as f64 } else { 1.0 };
        let window_w = window_size.width as f64 * scale;
        let window_h = window_size.height as f64 * scale;

        let margin_x = (window_w * MODAL_MARGIN_RATIO as f64).round();
        let margin_y = (window_h * MODAL_MARGIN_RATIO as f64).round();
        let toolbar_h = (TOOLBAR_HEIGHT as f64 * scale).round();

        let modal_w = (window_w - margin_x * 2.0).max(1.0);
        let modal_h = (window_h - margin_y * 2.0 - toolbar_h).max(1.0);

        wry::Rect {
            position: wry::dpi::Position::Physical(wry::dpi::PhysicalPosition::new(
                margin_x as i32,
                (margin_y + toolbar_h) as i32,
            )),
            size: wry::dpi::Size::Physical(wry::dpi::PhysicalSize::new(
                modal_w as u32,
                modal_h as u32,
            )),
        }
    }

    pub fn resize(&self, window_size: iced::Size, scale: f32) {
        let _ = self.webview.set_bounds(Self::modal_rect(window_size, scale));
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.is_visible = visible;
        let _ = self.webview.set_visible(visible);
    }

    pub fn load_url(&self, url: &str) {
        let _ = self.webview.load_url(url);
    }

    pub fn back(&self) {
        let _ = self.webview.evaluate_script("window.history.back();");
    }

    pub fn forward(&self) {
        let _ = self.webview.evaluate_script("window.history.forward();");
    }

    pub fn reload(&self) {
        let _ = self.webview.reload();
    }
}

/// Returns path where Monarchs webview can store data, e.g. login cookies.
pub fn get_webview_data_path(settings_handle: Arc<RwLock<Settings>>) -> PathBuf {
    monarch_core::monarch_utils::monarch_fs::get_monarch_home(settings_handle).join("webview_data")
}

/// Call once at startup (idempotent).
///
/// winit 0.30 removed `WINIT_UNIX_BACKEND` and prefers Wayland whenever
/// `WAYLAND_DISPLAY` is set. wry's WebKitGTK backend can only embed into an
/// X11 window, so while an X display (XWayland) is available we strip the
/// Wayland selection variables, forcing winit *and* GTK onto the same X11
/// display. Must run before the iced event loop is created.
#[cfg(target_os = "linux")]
pub fn init_platform() {
    static INIT: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    if INIT.get().is_some() {
        return;
    }
    let _ = INIT.set(());

    let has_x11 = std::env::var("DISPLAY")
        .map(|display| !display.is_empty())
        .unwrap_or(false);

    if has_x11 {
        std::env::remove_var("WAYLAND_DISPLAY");
        std::env::remove_var("WAYLAND_SOCKET");
    } else {
        tracing::warn!(
            "DISPLAY is not set! WebKitGTK webviews require X11/XWayland and will not open."
        );
    }

    std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");

    let _ = gtk::init();
}

/// Call periodically (e.g. every 16ms in an Iced subscription while the webview is open)
#[cfg(target_os = "linux")]
pub fn tick() {
    while gtk::events_pending() {
        gtk::main_iteration_do(false);
    }
}
