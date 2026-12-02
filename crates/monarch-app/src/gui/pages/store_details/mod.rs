use iced::widget::{container, text};
use iced::{alignment, Element, Length, Task};
use monarch_core::monarch_games::games::GameType as _;
use monarch_core::monarch_utils::monarch_game_downloader::MonarchDownloader;
use std::sync::{Arc, RwLock};
use tracing::error;

use monarch_core::monarch_games::monarchgame::MonarchGame;
use monarch_core::monarch_utils::monarch_state::MonarchState;

use crate::gui::components::modal::download_modal;
use crate::gui::{show_error, styles};

mod update;
mod view;

#[derive(Clone, Debug)]
pub enum Message {
    BackPressed,
    DownloadGame(Arc<RwLock<MonarchGame>>),
    DownloadModalMessage(download_modal::Message),
    OpenStorePage(String),
    ArtworkDownloaded,
    PropertiesLoaded,
    StoresLoaded,
}

pub struct StoreDetailsPage {
    game: Option<Arc<RwLock<MonarchGame>>>,
    pub artwork_loaded: bool,
    /// True while the available storefronts are being fetched from
    /// monarch-launcher.com.
    pub stores_loading: bool,
    pub download_modal: Option<download_modal::DownloadModal>,

    app_state: Arc<RwLock<MonarchState>>,
    downloader: Arc<RwLock<MonarchDownloader>>,
}

impl StoreDetailsPage {
    pub fn new(
        state_handle: Arc<RwLock<MonarchState>>,
        downloader_handle: Arc<RwLock<MonarchDownloader>>,
    ) -> Self {
        Self {
            game: None,
            artwork_loaded: false,
            stores_loading: false,
            download_modal: None,

            app_state: state_handle,
            downloader: downloader_handle,
        }
    }

    pub fn set_game(&mut self, game: Arc<RwLock<MonarchGame>>) -> iced::Task<Message> {
        self.game = Some(game.clone());
        self.artwork_loaded = false;
        self.download_modal = None;
        self.stores_loading = true;

        let game_handle_clone = game.clone();
        let state_handle_clone = self.app_state.clone();
        let props_task = iced::Task::perform(
            async move {
                let has_props = match game_handle_clone.read() {
                    Ok(game) => game.has_properties(),
                    Err(e) => {
                        error!("StoreDetailsPage::set_game() Failed to acquire read lock on game_handle! | Err: {e}");
                        false
                    }
                };

                if !has_props {
                    monarch_core::monarch_games::commands::get_game_properties(
                        state_handle_clone,
                        game_handle_clone,
                    )
                    .await;
                }
            },
            |_| Message::PropertiesLoaded,
        );

        // Fetch the storefronts the game is available at from
        // monarch-launcher.com every time the page is opened.
        let stores_handle_clone = game.clone();
        let stores_task = iced::Task::perform(
            async move {
                monarch_core::monarch_games::commands::get_game_stores(stores_handle_clone).await;
            },
            |_| Message::StoresLoaded,
        );

        iced::Task::batch(vec![props_task, stores_task])
    }

    pub fn update(&mut self, msg: Message) -> iced::Task<Message> {
        match msg {
            Message::BackPressed => {
                // Handled in parent
                iced::Task::none()
            }
            Message::DownloadGame(game_handle) => {
                let settings_handle = match self.app_state.read() {
                    Ok(state) => state.get_settings_ptr(),
                    Err(e) => {
                        error!("StoreDetailsPage::update() Failed to acquire read lock on state_handle! | Err: {e}");
                        show_error("Failed to download game!");
                        return Task::none();
                    }
                };

                match game_handle.read() {
                    Ok(game) => {
                        if !game.get_store().store_enabled(settings_handle.clone()) {
                            show_error("Monarch is not allowed to download from this source. Please check your enabled stores in the settings.");
                            return Task::none();
                        }
                    }
                    Err(e) => {
                        error!("GameDetailsPage::download_game() Failed to acquire read lock on game_handle! | Err: {e}");
                        show_error("Failed to check if Monarch is allowed to manage games from current source!");
                        return Task::none();
                    }
                }

                match download_modal::DownloadModal::new(settings_handle, game_handle) {
                    Ok((modal, task)) => {
                        self.download_modal = Some(modal);
                        task.map(Message::DownloadModalMessage)
                    }
                    Err(e) => {
                        error!("StoreDetailsPage::update() Failed to create new DownloadModal! | Err: {e}");
                        show_error("Failed to download new game!");
                        return Task::none();
                    }
                }
            }
            Message::DownloadModalMessage(m) => self.handle_download_modal_message(m),
            Message::OpenStorePage(url) => self.open_store_page(&url),
            Message::ArtworkDownloaded => {
                self.artwork_loaded = true;
                iced::Task::none()
            }
            Message::StoresLoaded => {
                self.stores_loading = false;
                iced::Task::none()
            }
            Message::PropertiesLoaded => {
                // Properties are updated in the background task because game is Arc<Mutex<MonarchGame>>
                iced::Task::none()
            }
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        if self.game.is_some() {
            self.view_store_details()
        } else {
            container(
                text("No game selected")
                    .size(32)
                    .font(styles::fonts::REGULAR),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(alignment::Horizontal::Center)
            .align_y(alignment::Vertical::Center)
            .into()
        }
    }
}
