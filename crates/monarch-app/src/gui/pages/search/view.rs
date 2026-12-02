use iced::widget::text_input;
use iced::widget::{button, column, container, row, text};
use iced::Element;
use iced::{alignment, Length};

use crate::gui::pages::search::{Message, SearchPage};

impl SearchPage {
    pub fn content_view(&self) -> Element<'_, Message> {
        let modal_active = self.filter_modal.is_some();

        let search_input = text_input("Search for games ...", &self.search_value)
            .on_input(Message::SearchChanged)
            .on_submit(Message::PerformSearch)
            .style(crate::gui::styles::text_input::search)
            .padding(15)
            .width(Length::Fixed(600.0))
            .size(20);

        let filters_button = if modal_active {
            button(text("Filters").align_x(alignment::Horizontal::Center))
                .padding(10)
                .style(crate::gui::styles::header::button)
        } else {
            button(text("Filters").align_x(alignment::Horizontal::Center))
                .on_press(Message::FiltersPressed)
                .padding(10)
                .style(crate::gui::styles::header::button)
        };

        let search_bar = row![search_input, filters_button]
            .spacing(15)
            .align_y(alignment::Vertical::Center);

        // Suggestions under the search bar, in the order the API ranked them
        // (best match first). Empty while there is nothing to suggest.
        let mut search_area = column![search_bar]
            .spacing(6)
            .align_x(alignment::Horizontal::Left);

        if !self.suggestions.is_empty() {
            let mut suggestion_list =
                column![].spacing(2).width(Length::Fixed(600.0));
            for suggestion in &self.suggestions {
                suggestion_list = suggestion_list.push(
                    button(
                        container(
                            text(suggestion.name.clone())
                                .font(crate::gui::styles::fonts::REGULAR)
                                .size(16),
                        )
                        .width(Length::Fill)
                        .align_x(alignment::Horizontal::Left),
                    )
                    .width(Length::Fill)
                    .padding([8, 12])
                    .on_press(Message::SuggestionPressed(suggestion.name.clone()))
                    .style(crate::gui::styles::button::text),
                );
            }
            search_area = search_area.push(suggestion_list);
        }

        let games_content: Element<'_, Message> = if self.is_searching {
            let dots = ".".repeat(self.dot_count as usize);
            container(
                column![text(format!("Searching for games{dots}"))
                    .size(32)
                    .font(crate::gui::styles::fonts::REGULAR)]
                .spacing(20)
                .align_x(alignment::Horizontal::Center),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(100)
            .align_x(alignment::Horizontal::Center)
            .align_y(alignment::Vertical::Center)
            .into()
        } else {
            self.browser.view(!modal_active).map(Message::GameCard)
        };

        let base_content = container(
            column![
                container(search_area)
                    .padding(30)
                    .width(Length::Fill)
                    .align_x(alignment::Horizontal::Center),
                games_content,
            ]
            .align_x(alignment::Horizontal::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill);

        if let Some(modal) = &self.filter_modal {
            iced::widget::stack![base_content, modal.view().map(Message::FilterModal)].into()
        } else {
            base_content.into()
        }
    }
}
