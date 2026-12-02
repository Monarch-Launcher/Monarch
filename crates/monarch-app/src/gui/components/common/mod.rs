use crate::gui::resources::{DOWNLOAD, PLAY};
use crate::gui::styles;
use iced::widget::text::LineHeight;
use iced::widget::{button, pick_list, row, svg, text_editor, text_input, Text};
use iced::{alignment, Color, Element, Length, Theme};
use rfd::FileHandle;
use std::borrow::Cow;

pub mod artwork_background;

pub fn primary_button<'a, Message>(
    label: &str,
    on_press: Option<Message>,
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    // Text alignment in Iced 0.14 uses align_x
    button(Text::new(label.to_owned()).align_x(alignment::Horizontal::Center))
        .on_press_maybe(on_press)
        .style(styles::button::primary)
        .padding(10)
        .into()
}

pub fn other_primary_button<'a, Message>(
    label: &str,
    on_press: Option<Message>,
    icon: svg::Handle,
    rotation: f32, // Radians
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    button(
        row![
            svg(icon)
                .width(20)
                .height(20)
                .rotation(iced::Rotation::Floating(iced::Radians(rotation)))
                .style(|_theme: &Theme, status| iced::widget::svg::Style {
                    color: Some(if status == iced::widget::svg::Status::Hovered {
                        Color::BLACK
                    } else {
                        Color::from_rgb8(255, 127, 0)
                    }),
                }),
            Text::new(label.to_owned())
                .align_x(alignment::Horizontal::Center)
                .size(16)
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center),
    )
    .on_press_maybe(on_press)
    .style(styles::button::scanner)
    .padding(12)
    .into()
}

pub fn icon_button<'a, Message>(
    on_press: Option<Message>,
    icon: svg::Handle,
    rotation: f32, // Radians
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    // The SVG widget spans the entire button (glyph + the former padding), so
    // its `svg::Status::Hovered` hitbox matches the button's visual bounds.
    // `ContentFit::ScaleDown` keeps the ink at the handle's declared 20px
    // intrinsic size, centered in the larger widget.
    button(
        svg(icon)
            .width(44)
            .height(44)
            .rotation(iced::Rotation::Floating(iced::Radians(rotation)))
            .content_fit(iced::ContentFit::ScaleDown)
            .style(|_theme: &Theme, status| iced::widget::svg::Style {
                color: Some(if status == iced::widget::svg::Status::Hovered {
                    Color::BLACK
                } else {
                    Color::from_rgb8(255, 127, 0)
                }),
            }),
    )
    .on_press_maybe(on_press)
    .style(styles::button::transparent)
    .padding(0)
    .into()
}

pub fn secondary_button<'a, Message>(
    label: &str,
    on_press: Option<Message>,
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    button(Text::new(label.to_owned()).align_x(alignment::Horizontal::Center))
        .on_press_maybe(on_press)
        .style(styles::button::secondary)
        .padding(10)
        .into()
}

pub fn danger_button<'a, Message>(
    label: &str,
    on_press: Option<Message>,
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    button(Text::new(label.to_owned()).align_x(alignment::Horizontal::Center))
        .on_press_maybe(on_press)
        .style(styles::button::destructive)
        .padding(10)
        .into()
}

pub fn store_button<'a, Message>(
    label: &str,
    on_press: Option<Message>,
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    button(Text::new(label.to_owned()).align_x(alignment::Horizontal::Center))
        .on_press_maybe(on_press)
        .style(styles::button::scanner)
        .padding(10)
        .into()
}

/// Opens the store's own page: shows the store logo, its name and a redirect
/// icon. Uses the app's `secondary` button style (dark outlined button, like
/// "View on ProtonDB"), so it stands apart from the orange Download buttons:
/// icons render white and pick up the Monarch orange accent on hover.
pub fn store_page_button<'a, Message>(
    store_name: &str,
    logo: svg::Handle,
    on_press: Option<Message>,
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    button(
        row![
            svg(logo)
                .width(18)
                .height(18)
                .style(move |_theme: &Theme, status| iced::widget::svg::Style {
                    color: Some(if status == iced::widget::svg::Status::Hovered {
                        Color::from_rgb8(255, 127, 0)
                    } else {
                        Color::WHITE
                    }),
                }),
            Text::new(store_name.to_owned())
                .align_x(alignment::Horizontal::Center)
                .size(16),
            svg(crate::gui::resources::EXTERNAL_LINK.clone())
                .width(16)
                .height(16)
                .style(move |_theme: &Theme, status| iced::widget::svg::Style {
                    color: Some(if status == iced::widget::svg::Status::Hovered {
                        Color::from_rgb8(255, 127, 0)
                    } else {
                        Color::WHITE
                    }),
                }),
        ]
        .spacing(10)
        .align_y(alignment::Vertical::Center),
    )
    .on_press_maybe(on_press)
    .style(styles::button::secondary)
    .padding(10)
    .into()
}

pub fn _text_button<'a, Message>(
    label: &str,
    on_press: Option<Message>,
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    button(Text::new(label.to_owned()).align_x(alignment::Horizontal::Center))
        .on_press_maybe(on_press)
        .style(styles::button::text)
        .padding(5)
        .into()
}

pub fn launch_button<'a, Message>(
    label: &str,
    on_press: Option<Message>,
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    // Text alignment in Iced 0.14 uses align_x
    button(
        row![
            svg(PLAY.clone())
                .width(35)
                .height(35)
                .style(move |_theme: &Theme, _status| {
                    iced::widget::svg::Style {
                        color: Some(Color::WHITE),
                    }
                }),
            Text::new(label.to_owned())
                .align_x(alignment::Horizontal::Center)
                .size(30)
        ]
        .spacing(20)
        .align_y(alignment::Vertical::Center),
    )
    .on_press_maybe(on_press)
    .style(styles::button::primary)
    .padding(10)
    .width(300)
    .height(60)
    .into()
}

pub fn download_button<'a, Message>(
    label: &str,
    on_press: Option<Message>,
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    // Text alignment in Iced 0.14 uses align_x
    button(
        row![
            svg(DOWNLOAD.clone())
                .width(35)
                .height(35)
                .style(move |_theme: &Theme, _status| {
                    iced::widget::svg::Style {
                        color: Some(Color::WHITE),
                    }
                }),
            Text::new(label.to_owned())
                .align_x(alignment::Horizontal::Center)
                .size(30)
        ]
        .spacing(20)
        .align_y(alignment::Vertical::Center),
    )
    .on_press_maybe(on_press)
    .style(styles::button::primary)
    .padding(10)
    .width(300)
    .height(60)
    .into()
}

pub fn input_field<'a, Message>(
    placeholder: &str,
    value: &str,
    on_change: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    _text_input(placeholder, value, false, on_change)
}

pub fn secure_input_field<'a, Message>(
    placeholder: &str,
    value: &str,
    on_change: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    _text_input(placeholder, value, true, on_change)
}

fn _text_input<'a, Message>(
    placeholder: &str,
    value: &str,
    secure: bool,
    on_change: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    text_input(placeholder, value)
        .on_input(on_change)
        .secure(secure)
        .padding(10)
        .line_height(LineHeight::Relative(1.5))
        .width(Length::Fill)
        .into()
}

pub fn _text_area<'a, Message>(
    content: &'a text_editor::Content,
    on_action: impl Fn(text_editor::Action) -> Message + 'a,
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    text_editor(content)
        .on_action(on_action)
        .style(styles::editor::default)
        .padding(10)
        .height(Length::Fixed(150.0)) // Default height
        .into()
}

pub fn _dropdown<'a, Message, T>(
    options: impl Into<Cow<'a, [T]>>,
    selected: Option<T>,
    on_selected: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message, Theme>
where
    T: ToString + Eq + Clone + 'static,
    Message: Clone + 'a,
    [T]: ToOwned<Owned = Vec<T>>,
{
    let options: Cow<'a, [T]> = options.into();
    pick_list(options, selected, on_selected)
        .style(styles::pick_list::default)
        .padding(10)
        .width(Length::Fill)
        .into()
}

pub fn error_view<'a, Message>(
    title: &'a str,
    message: &'a str,
    retry_msg: Option<Message>,
) -> Element<'a, Message, Theme>
where
    Message: Clone + 'a,
{
    use iced::widget::{column, container, text, Space};

    container(
        column![
            text(title).size(32).color(Color::from_rgb(0.9, 0.3, 0.3)), // Soft red
            Space::new().height(15),
            text(message)
                .size(18)
                .color(Color::from_rgb(0.6, 0.6, 0.6))
                .align_x(alignment::Horizontal::Center),
            Space::new().height(30),
            if let Some(msg) = retry_msg {
                primary_button("Try Again", Some(msg))
            } else {
                Element::from(Space::new())
            }
        ]
        .spacing(10)
        .align_x(alignment::Horizontal::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .center_y(Length::Fill)
    .padding(40)
    .into()
}

pub async fn open_file_dialog(filter_name: &str, filter_extensions: &[&str]) -> Option<FileHandle> {
    rfd::AsyncFileDialog::new()
        .add_filter(filter_name, filter_extensions)
        .pick_file()
        .await
}

pub async fn open_folder_dialog() -> Option<FileHandle> {
    rfd::AsyncFileDialog::new().pick_folder().await
}

/// Format a speed given in MB/s (decimal). In bits mode the value is converted
/// to megabits per second (Mb/s); otherwise it is shown as MB/s.
pub fn format_speed(speed_mbps: f64, in_bits: bool) -> String {
    if in_bits {
        format!("{:.1} Mb/s", speed_mbps * 8.0)
    } else {
        format!("{:.1} MB/s", speed_mbps)
    }
}
