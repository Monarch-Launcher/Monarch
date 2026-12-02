use crate::gui::components::common::{primary_button, secondary_button};
use crate::gui::components::modal::Modal;
use crate::gui::styles;
use crate::gui::styles::button::text as text_button;
use iced::widget::{button, column, container, radio, row, text, Space};
use iced::{Element, Length};

use monarch_core::monarch_games::stores::SearchFilter;

/// Single-choice store filter shown as dials. `All` searches without a store
/// filter; anything else restricts the search to exactly that store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreOption {
    All,
    Steam,
    EpicGames,
    Gog,
    Itch,
}

impl StoreOption {
    /// Derive the single-choice store option from the filter's store flags.
    /// Zero or partial multi-select states cannot be represented as one
    /// choice and fall back to `All`.
    fn from_filter(filter: &SearchFilter) -> Self {
        match (filter.steam, filter.epic, filter.gog, filter.itch) {
            (true, false, false, false) => Self::Steam,
            (false, true, false, false) => Self::EpicGames,
            (false, false, true, false) => Self::Gog,
            (false, false, false, true) => Self::Itch,
            _ => Self::All,
        }
    }

    /// Write the selection back into the filter's store flags: `All` enables
    /// every store, anything else enables exactly that store.
    fn apply_to_filter(self, filter: &mut SearchFilter) {
        filter.steam = matches!(self, Self::All | Self::Steam);
        filter.epic = matches!(self, Self::All | Self::EpicGames);
        filter.gog = matches!(self, Self::All | Self::Gog);
        filter.itch = matches!(self, Self::All | Self::Itch);
    }
}

/// Single-choice search source shown as dials. Steam is the only secondary
/// source offered: Epic Games search is not implemented yet and just queries
/// MONARCH_URL, duplicating the Monarch source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchSource {
    Monarch,
    Steam,
}

impl SearchSource {
    /// Derive the single-choice source from the filter's source flags.
    /// States that cannot be represented as one choice fall back to `Monarch`.
    fn from_filter(filter: &SearchFilter) -> Self {
        match (filter.monarch, filter.steam_powered) {
            (false, true) => Self::Steam,
            _ => Self::Monarch,
        }
    }

    /// Write the selection back into the filter's source flags. `egs` is
    /// always cleared: the source is not offered and enabling it would only
    /// duplicate the Monarch source.
    fn apply_to_filter(self, filter: &mut SearchFilter) {
        filter.monarch = self == Self::Monarch;
        filter.steam_powered = self == Self::Steam;
        filter.egs = false;
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    StoreSelected(StoreOption),
    SourceSelected(SearchSource),
    Reset,
    Apply,
    Cancel,
}

#[derive(Clone, Debug)]
pub struct FilterModal {
    pub filter: SearchFilter,
    store: StoreOption,
    source: SearchSource,
}

impl FilterModal {
    pub fn new(filter: SearchFilter) -> Self {
        let store = StoreOption::from_filter(&filter);
        let source = SearchSource::from_filter(&filter);
        Self {
            filter,
            store,
            source,
        }
    }

    pub fn update(&mut self, msg: Message) {
        match msg {
            Message::StoreSelected(option) => {
                self.store = option;
                option.apply_to_filter(&mut self.filter);
            }
            Message::SourceSelected(source) => {
                self.source = source;
                source.apply_to_filter(&mut self.filter);
            }
            Message::Reset => {
                self.filter = SearchFilter::default();
                self.store = StoreOption::All;
                self.source = SearchSource::Monarch;
            }
            Message::Apply | Message::Cancel => {}
        }
    }

    fn radio<'a, OptionT: Copy + Eq>(
        label: &'a str,
        value: OptionT,
        selected: OptionT,
        on_select: fn(OptionT) -> Message,
    ) -> container::Container<'a, Message> {
        container(
            radio(label, value, Some(selected), on_select)
                .text_size(16)
                .size(20),
        )
        .width(Length::Fill)
    }

    pub fn view(&self) -> Element<'_, Message> {
        let content = column![
            text("Stores").size(18).font(styles::fonts::BOLD),
            Self::radio("All", StoreOption::All, self.store, Message::StoreSelected),
            Self::radio("Steam", StoreOption::Steam, self.store, Message::StoreSelected),
            Self::radio("Epic Games", StoreOption::EpicGames, self.store, Message::StoreSelected),
            Self::radio("GOG", StoreOption::Gog, self.store, Message::StoreSelected),
            Self::radio("Itch.io", StoreOption::Itch, self.store, Message::StoreSelected),
            Space::new().height(Length::Fixed(10.0)),
            text("Search Sources").size(18).font(styles::fonts::BOLD),
            Self::radio("Monarch", SearchSource::Monarch, self.source, Message::SourceSelected),
            Self::radio("Steam", SearchSource::Steam, self.source, Message::SourceSelected),
            Space::new().height(Length::Fixed(10.0)),
            button(text("Reset"))
                .on_press(Message::Reset)
                .style(text_button),
            Space::new().height(Length::Fixed(10.0)),
            row![
                Space::new().width(Length::Fill),
                secondary_button("Cancel", Some(Message::Cancel)),
                primary_button("Apply", Some(Message::Apply)),
            ]
            .spacing(10)
        ]
        .spacing(10);

        Modal::new("Filter Search", content)
            .on_close(Message::Cancel)
            .width(Length::Fixed(400.0))
            .view()
    }
}
