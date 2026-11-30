use std::sync::atomic::Ordering;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use iced::Task;
use tracing::error;
use tracing::debug;

use crate::gui::{
    components::gamecard,
    pages::search::{Message, SearchPage},
    show_error,
};
use monarch_core::{
    monarch_games::{
        self,
        monarchgame::{GameImageType, MonarchGame},
        stores::SearchFilter,
    },
    monarch_utils::monarch_fs::generate_cache_image_path,
};

impl SearchPage {
    pub fn perform_search(&mut self, search_filter: SearchFilter) -> Task<Message> {
        self.is_searching = true;
        self.dot_count = 3;
        self.tick_counter = 0;

        // Hide the suggestions under the search bar and invalidate any
        // suggestion request still in flight.
        self.suggestions.clear();
        self.suggestion_request_id.fetch_add(1, Ordering::SeqCst);

        let search_term = self.search_value.clone();
        let settins_handle = match self.app_state.read() {
            Ok(state) => state.get_settings_ptr(),
            Err(e) => {
                error!("SearchPage::perform_search() Failed to acquire lock on state_handle! | Err: {e}");
                show_error(format!("Failed to search for: {search_term}"));
                return Task::none();
            }
        };
        iced::Task::perform(
            async move {
                monarch_games::commands::search_games(settins_handle, search_term, search_filter)
                    .await
            },
            Message::UpdateGames,
        )
    }

    /// Queries the top 3 search suggestions for the given text, mirroring the
    /// web client: keystrokes are debounced (150 ms) and stale responses are
    /// dropped, so only the suggestions for the newest input are shown.
    pub fn fetch_suggestions(&mut self, query: String) -> Task<Message> {
        if query.trim().is_empty() {
            self.suggestions.clear();
            return Task::none();
        }

        let request_id = self.suggestion_request_id.fetch_add(1, Ordering::SeqCst) + 1;
        let request_counter = Arc::clone(&self.suggestion_request_id);

        Task::perform(
            async move {
                // Debounce: only fire the request if no newer keystroke arrived
                // while we were waiting.
                tokio::time::sleep(Duration::from_millis(150)).await;
                if request_counter.load(Ordering::SeqCst) != request_id {
                    return Vec::new();
                }

                monarch_games::commands::search_suggestions(query, 3).await
            },
            move |suggestions| Message::SuggestionsLoaded {
                request_id,
                suggestions,
            },
        )
    }

    pub fn update_games(&mut self, games: Vec<MonarchGame>) -> iced::Task<Message> {
        self.is_searching = false;

        debug!("Search returned: ");
        for game in &games {
            debug!("Name: {}, ID: {}", game.name, game.id);
        }

        let processed_games: Vec<MonarchGame> = games
            .iter()
            .cloned()
            .map(|mut game| {
                if let Ok(state) = self.app_state.read() {
                    game.cover_path = generate_cache_image_path(
                        state.get_settings_ptr(),
                        &game.name,
                        GameImageType::Cover,
                    )
                    .to_string_lossy()
                    .to_string();
                }
                game
            })
            .collect();

        let processed_game_handles: Vec<Arc<RwLock<MonarchGame>>> = processed_games
            .into_iter()
            .map(|g| Arc::new(RwLock::new(g)))
            .collect();

        // Trigger download tasks
        let download_tasks =
            iced::Task::batch(processed_game_handles.iter().cloned().map(|game| {
                let settings_handle = match self.app_state.read() {
                    Ok(state) => state.get_settings_ptr(),
                    Err(e) => {
                        error!("SearchPage::update_games() Failed to acquire read lock on state_handle! | Err: {e}");
                        show_error("Failed to search for games!");
                        return Task::none();
                    }
                };

                iced::Task::perform(
                    async move {
                        if let Err(e) = monarch_games::commands::download_cover(
                            settings_handle.clone(),
                            game.clone(),
                        )
                        .await
                        {
                            error!(
                                "Failed to download cover for game {}: {}",
                                game.read().unwrap().id,
                                e
                            );
                        }
                    },
                    |_| Message::GameImgLoaded,
                )
            }));

        // Update browser games
        let _ = self.browser.update(gamecard::GameCardMessage::UpdateGames(
            processed_game_handles,
        ));

        download_tasks
    }

    pub fn tick(&mut self) -> iced::Task<Message> {
        if self.is_searching {
            self.tick_counter = self.tick_counter.wrapping_add(1);
            if self.tick_counter % 60 == 0 {
                self.dot_count = (self.dot_count % 3) + 1;
            }
        }
        self.browser
            .update(gamecard::GameCardMessage::Tick)
            .map(Message::GameCard)
    }
}
