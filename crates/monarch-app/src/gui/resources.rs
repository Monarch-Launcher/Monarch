use iced::widget::{image, svg};
use std::sync::LazyLock;

/// An SVG handle whose root element declares `size`px as its intrinsic size.
///
/// The declared size only sets the SVG's *intrinsic* size. Everywhere the icon
/// is drawn with the default `ContentFit::Contain` (action items, store
/// badges, ...) the ink still scales to the widget's bounds, so this is
/// visually a no-op there. It matters for `icon_button`, which draws the SVG
/// with `ContentFit::ScaleDown` inside a larger widget: `ScaleDown` never
/// scales up, so a small declared size keeps the ink at 20px while the
/// widget's bounds — and therefore its `svg::Status::Hovered` hitbox — span
/// the whole button.
fn svg_with_intrinsic_size(bytes: &[u8], size: u32) -> svg::Handle {
    match std::str::from_utf8(bytes) {
        Ok(src) => svg::Handle::from_memory(svg_source_with_intrinsic_size(src, size).into_bytes()),
        Err(_) => svg::Handle::from_memory(bytes.to_vec()),
    }
}

/// Rewrite the root `<svg ...>` tag of an SVG document so its declared
/// `width`/`height` are `size`px. Falls back to the original source when the
/// document has no recognizable root tag.
fn svg_source_with_intrinsic_size(src: &str, size: u32) -> String {
    let Some(tag_start) = src.find("<svg") else {
        return src.to_string();
    };
    let Some(tag_len) = src[tag_start..].find('>') else {
        return src.to_string();
    };

    let value = format!("{size}px");
    let mut tag = src[tag_start..tag_start + tag_len].to_string();

    for name in ["width", "height"] {
        let pattern = format!("{name}=\"");
        // Only rewrite an actual attribute of the root tag: the match must
        // start at a word boundary, otherwise `width="` also matches inside
        // `stroke-width="..."` and rewrites that instead (which blotted the
        // external-link icon into a filled square). Nested element attributes
        // (e.g. a child's `width="2"`) live outside the root tag and are
        // untouched either way.
        let idx = tag.match_indices(&pattern).find_map(|(idx, _)| {
            if idx == 0 || tag.as_bytes()[idx - 1].is_ascii_whitespace() {
                Some(idx)
            } else {
                None
            }
        });
        if let Some(idx) = idx {
            let rest = &tag[idx + pattern.len()..];
            if let Some(end) = rest.find('"') {
                tag = format!("{}{name}=\"{value}\"{}", &tag[..idx], &rest[end + 1..]);
            }
        } else {
            // No declared size: append one at the end of the root tag.
            tag.insert_str(tag.len(), &format!(" {name}=\"{value}\""));
        }
    }

    format!("{}{tag}{}", &src[..tag_start], &src[tag_start + tag_len..])
}

pub static LOGO: LazyLock<image::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Logo/Square71x71Logo.png");
    image::Handle::from_bytes(bytes.to_vec())
});

pub static LOGO_LARGE: LazyLock<image::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Logo/Square310x310Logo.png");
    image::Handle::from_bytes(bytes.to_vec())
});

pub static MONARCH: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Logo/monarch.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static STEAM: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Stores/steam_icon_135152.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static EPIC: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Stores/epic_games_logo_icon_145306.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static GOG: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Stores/gog_icon_135545.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static ITCH: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Stores/itch_io_icon_198115.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static PLAY: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Actions/play_icon.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static REFRESH: LazyLock<svg::Handle> = LazyLock::new(|| {
    svg_with_intrinsic_size(include_bytes!("../../icons/Actions/refresh.svg"), 20)
});

/// Spinner shown while a background load is in flight (rotated by code).
pub static LOADER: LazyLock<svg::Handle> = LazyLock::new(|| {
    svg_with_intrinsic_size(include_bytes!("../../icons/Other/Loading-Spinner.svg"), 18)
});

pub static ADD_FOLDER: LazyLock<svg::Handle> = LazyLock::new(|| {
    svg_with_intrinsic_size(
        include_bytes!("../../icons/Actions/folder-plus-svgrepo-com.svg"),
        20,
    )
});

pub static _SEARCH_FOLDER: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Actions/folder-search-svgrepo-com.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static FOLDER: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Actions/folder-svgrepo-com.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static VIEW: LazyLock<svg::Handle> =
    LazyLock::new(|| svg_with_intrinsic_size(include_bytes!("../../icons/Actions/view.svg"), 20));

pub static HIDE: LazyLock<svg::Handle> =
    LazyLock::new(|| svg_with_intrinsic_size(include_bytes!("../../icons/Actions/hide.svg"), 20));

pub static DOWNLOAD: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Actions/download-svgrepo-com.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static PAUSE: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Actions/pause-svgrepo-com.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static TRASH: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!(
        "../../icons/Actions/bin-cancel-delete-remove-trash-garbage-svgrepo-com.svg"
    );
    svg::Handle::from_memory(bytes.to_vec())
});

pub static FAVORITE: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Actions/star-alt-3-svgrepo-com.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static FAVORITE_OUTLINE: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Actions/star-svgrepo-com.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static UPDATE: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Actions/update-svgrepo-com.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static FILTER: LazyLock<svg::Handle> = LazyLock::new(|| {
    svg_with_intrinsic_size(
        include_bytes!("../../icons/Actions/filter-svgrepo-com.svg"),
        20,
    )
});

pub static ARROW_BACK: LazyLock<svg::Handle> = LazyLock::new(|| {
    svg_with_intrinsic_size(
        include_bytes!("../../icons/Actions/arrow-back-long-svgrepo-com.svg"),
        20,
    )
});

/// External link / redirect icon, shown on "open store page" buttons and in
/// the webview modal toolbar.
pub static EXTERNAL_LINK: LazyLock<svg::Handle> = LazyLock::new(|| {
    svg_with_intrinsic_size(include_bytes!("../../icons/Actions/external-link.svg"), 20)
});

pub static EDIT: LazyLock<svg::Handle> = LazyLock::new(|| {
    svg_with_intrinsic_size(
        include_bytes!("../../icons/Actions/edit-pencil-svgrepo-com.svg"),
        20,
    )
});

pub static WINDOW_MINIMIZE: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Actions/window-minimize.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static WINDOW_MAXIMIZE: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Actions/window-maximize.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static WINDOW_RESTORE: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Actions/window-restore.svg");
    svg::Handle::from_memory(bytes.to_vec())
});

pub static WINDOW_CLOSE: LazyLock<svg::Handle> = LazyLock::new(|| {
    let bytes = include_bytes!("../../icons/Actions/window-close.svg");
    svg::Handle::from_memory(bytes.to_vec())
});
