use anyhow::Result;
use iced::widget::{column, container, row, svg, text, Space};
use iced::{alignment, window, Element, Length, Task, Theme};
use monarch_core::monarch_utils::monarch_settings::Settings;
use std::sync::{Arc, RwLock};
use tracing::error;

use crate::gui::components::webview;

#[derive(Clone, Debug)]
pub enum Message {
    Close,
    Back,
    Forward,
    Reload,
    UrlChanged(String),
    /// Copies the currently displayed URL to the clipboard.
    CopyUrl,
    /// The "Copied!" notification expires.
    CopiedHidden,
    /// Carries the real window scale factor used to create the webview, so
    /// resizes can recompute the physical bounds identically.
    WebviewCreated(Arc<Option<webview::Webview>>, f32),
    /// The main window was resized; keeps the native webview bounds in sync.
    WindowResized(window::Id, iced::Size),
    Tick, // Pumps GTK main iteration on Linux while open
}

pub struct WebviewModal {
    /// The main application window; only resizes reported for it are applied.
    app_id: window::Id,
    pub url: String,
    pub is_open: bool,
    pub window_size: iced::Size,
    /// The window's real scale factor (from `iced::window::scale_factor`),
    /// used to compute the webview's physical bounds.
    scale: f32,
    /// Whether the "Copied!" notification next to the URL is visible.
    copied: bool,
    pub active_webview: Arc<Option<webview::Webview>>,
    settings: Arc<RwLock<Settings>>,
}

impl WebviewModal {
    pub fn new(
        app_id: window::Id,
        settings_handle: Arc<RwLock<Settings>>,
    ) -> Result<(Self, Task<Message>)> {
        let modal = Self {
            app_id,
            url: String::new(),
            is_open: false,
            window_size: iced::Size { width: 0., height: 0. },
            scale: 1.0,
            copied: false,
            active_webview: Arc::new(None),
            settings: settings_handle.clone()
        };

        Ok((modal, Task::none()))
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Close => {
                self.close();
                Task::none()
            }
            Message::Back => {
                if let Some(active) = self.active_webview.as_ref() {
                    active.back();
                }
                Task::none()
            }
            Message::Forward => {
                if let Some(active) = self.active_webview.as_ref() {
                    active.forward();
                }
                Task::none()
            }
            Message::Reload => {
                if let Some(active) = self.active_webview.as_ref() {
                    active.reload();
                }
                Task::none()
            }
            Message::UrlChanged(url) => {
                self.url = url;
                // A new page is loading; the copied notice no longer applies.
                self.copied = false;
                Task::none()
            }
            Message::CopyUrl => {
                self.copied = true;

                // The clipboard write is an "effect" task: it performs the
                // write but never produces output, so it cannot be chained.
                // Batch it with an independent timer that hides the notice.
                iced::Task::batch(vec![
                    iced::clipboard::write::<Message>(self.url.clone()),
                    iced::Task::perform(
                        async { tokio::time::sleep(std::time::Duration::from_secs(1)).await },
                        |_| Message::CopiedHidden,
                    ),
                ])
            }
            Message::CopiedHidden => {
                self.copied = false;
                Task::none()
            }
            Message::WebviewCreated(webview, scale) => {
                self.scale = scale;

                // The modal may have been closed while the webview was still
                // being created; drop it in that case instead of adopting it.
                if self.is_open {
                    let opened = webview.is_some();
                    self.active_webview = webview;

                    if !opened {
                        self.is_open = false;
                        error!("WebviewModal::update() Failed to create webview! Webviews require an X11 window (XWayland).");
                        crate::gui::show_error("Failed to open the webview! Store pages require X11 (XWayland) to be available.");
                    }
                }

                Task::none()
            }
            Message::WindowResized(window_id, size) => {
                if window_id == self.app_id {
                    self.window_size = size;

                    if self.is_open {
                        if let Some(active) = self.active_webview.as_ref() {
                            active.resize(size, self.scale);
                        }
                    }
                }
                Task::none()
            }
            Message::Tick => {
                #[cfg(target_os = "linux")]
                webview::tick();
                Task::none()
            }
        }
    }

    /// The modal chrome: a dim overlay over the app plus a centered card
    /// containing the toolbar. The webview itself is a native child of the
    /// window sitting directly below the toolbar (see
    /// `webview::Webview::modal_rect`), so the card's content area stays
    /// empty here.
    ///
    /// The toolbar buttons mirror the app's header window controls: same
    /// 12px icons in 36x28 buttons using `styles::header::window_control`.
    pub fn view(&self) -> Element<'_, Message> {
        if !self.is_open {
            return Space::new().into();
        }

        let size = self.effective_window_size();

        fn toolbar_button(
            icon: &svg::Handle,
            msg: Message,
            rotation: f32,
            style: fn(&Theme, iced::widget::button::Status) -> iced::widget::button::Style,
        ) -> Element<'_, Message> {
            iced::widget::button(
                svg(icon.clone())
                    .width(Length::Fixed(12.0))
                    .height(Length::Fixed(12.0))
                    .rotation(iced::Rotation::Floating(iced::Radians(rotation)))
                    .style(move |_theme, status| iced::widget::svg::Style {
                        color: Some(match status {
                            iced::widget::svg::Status::Hovered => {
                                iced::Color::from_rgb8(255, 127, 0)
                            }
                            _ => iced::Color::from_rgba8(255, 127, 0, 0.7),
                        }),
                    }),
            )
            .on_press(msg)
            .width(Length::Fixed(36.0))
            .height(Length::Fixed(28.0))
            .padding(iced::Padding::from([8.0, 12.0]))
            .style(style)
            .into()
        }

        // Top-left: the URL of the page currently shown. Kept up to date
        // through `Message::UrlChanged` (wry's on_page_load handler). Clicking
        // it copies it to the clipboard; the "Copied!" notice appears right
        // after the URL text.
        let url_display = container(
            row![
                iced::widget::button(
                    text(if self.url.is_empty() {
                        "Store Page".to_string()
                    } else {
                        self.url.clone()
                    })
                    .size(13)
                    .color(iced::Color::from_rgb8(150, 150, 150)),
                )
                .on_press_maybe((!self.url.is_empty()).then_some(Message::CopyUrl))
                // Plain button: no hover highlight, the URL is just clickable.
                .style(|_theme: &Theme, _status| iced::widget::button::Style {
                    background: None,
                    ..Default::default()
                })
                .padding(iced::Padding::from([2.0, 4.0])),
                if self.copied {
                    Some(
                        text("Copied!")
                            .size(12)
                            .color(iced::Color::from_rgb8(255, 127, 0))
                            .font(crate::gui::styles::fonts::BOLD),
                    )
                } else {
                    None
                },
            ]
            .spacing(2)
            .align_y(alignment::Vertical::Center),
        )
        .width(Length::Fill)
        .clip(true);

        let toolbar = container(
            row![
                url_display,
                toolbar_button(
                    &crate::gui::resources::ARROW_BACK,
                    Message::Back,
                    0.0,
                    crate::gui::styles::header::window_control
                ),
                toolbar_button(
                    &crate::gui::resources::ARROW_BACK,
                    Message::Forward,
                    std::f32::consts::PI,
                    crate::gui::styles::header::window_control
                ),
                toolbar_button(
                    &crate::gui::resources::REFRESH,
                    Message::Reload,
                    0.0,
                    crate::gui::styles::header::window_control
                ),
                toolbar_button(
                    &crate::gui::resources::WINDOW_CLOSE,
                    Message::Close,
                    0.0,
                    crate::gui::styles::header::window_control_close
                ),
            ]
            .spacing(4)
            .align_y(alignment::Vertical::Center),
        )
        .width(Length::Fill)
        .height(Length::Fixed(webview::TOOLBAR_HEIGHT))
        .padding(iced::Padding::new(0.0).right(10.0).left(15.0))
        .align_y(alignment::Vertical::Center)
        .style(crate::gui::styles::header::container);
        // The modal card: toolbar on top, webview area below. The content
        // area is covered by the native webview; it is only visible while
        // the page loads (or if the webview is missing).
        let card = container(
            column![
                toolbar,
                container(Space::new().width(Length::Fill).height(Length::Fill))
                    .width(Length::Fill)
                    .height(Length::Fill),
            ]
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(crate::gui::styles::modal::content);

        // Center the card. The padding must match `Webview::modal_rect`
        // exactly, so the toolbar lines up with the native webview bounds.
        let centered = container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(
                iced::Padding::new((size.height * webview::MODAL_MARGIN_RATIO).round())
                    .right((size.width * webview::MODAL_MARGIN_RATIO).round())
                    .bottom((size.height * webview::MODAL_MARGIN_RATIO).round())
                    .left((size.width * webview::MODAL_MARGIN_RATIO).round()),
            );

        iced::widget::stack![
            container(Space::new().width(Length::Fill).height(Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(crate::gui::styles::modal::overlay),
            centered
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    /// The window size used for modal layout, falling back to the default
    /// launch size when no resize event has been processed yet.
    fn effective_window_size(&self) -> iced::Size {
        if self.window_size.width <= 0.0 || self.window_size.height <= 0.0 {
            iced::Size::new(1600.0, 900.0)
        } else {
            self.window_size
        }
    }

    pub fn open(&mut self, url: String) -> Task<Message> {
        self.url = url.clone();
        self.is_open = true;

        let app_id = self.app_id;
        let window_size = self.effective_window_size();

        // Query the real scale factor from winit so the webview's physical
        // bounds line up with what iced renders. wry would otherwise guess
        // the scale from the monitor's EDID and misplace the webview.
        iced::window::scale_factor(app_id).then(move |scale| {
            let rect = webview::Webview::modal_rect(window_size, scale);
            webview::Webview::new(url.clone(), rect, app_id)
                .map(move |w| Message::WebviewCreated(Arc::new(w), scale))
        })
    }

    pub fn close(&mut self) {
        self.is_open = false;

        // Hide the webview...
        if let Some(webview) = self.active_webview.as_ref() {
            let _ = webview.webview.set_visible(false);
        }
        // ...and drop it entirely: a fresh webview is created on every open,
        // so there is nothing to preserve. Dropping destroys the native X11
        // child window instead of leaving it hidden in the background.
        self.active_webview = Arc::new(None);

        // The GTK pump subscription stops as soon as `is_open` goes false, so
        // nothing else would push the X11 unmap out of GDK's output buffer —
        // without this flush the webview stays on screen after closing.
        #[cfg(target_os = "linux")]
        if let Some(display) = gtk::gdk::Display::default() {
            display.flush();
        }
    }

    pub fn resize(&mut self, size: &iced::Size) {
        self.window_size = *size;
    }
}
