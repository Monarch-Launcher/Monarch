use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use iced::widget::{image, stack};
use iced::{ContentFit, Element, Length};

/// Height of the artwork band shown at the top of the details pages.
pub const ARTWORK_HEIGHT: f32 = 800.0;

/// How many artworks to keep decoded in memory. Each entry holds a full-size
/// faded copy plus a small blurred copy, so this bounds memory usage while
/// browsing through many games.
const MAX_CACHE_ENTRIES: usize = 4;

/// The derived images for one artwork: the blurred backdrop and a copy of the
/// original whose edges fade to transparent.
#[derive(Clone)]
struct ArtworkImages {
    blurred: image::Handle,
    faded: image::Handle,
}

#[derive(Default)]
struct Cache {
    entries: HashMap<PathBuf, ArtworkImages>,
    order: VecDeque<PathBuf>,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Cache::default()))
}

/// Returns the derived images for the artwork at `path`, generating them on
/// first use.
fn artwork_images(path: &Path) -> Option<ArtworkImages> {
    if let Ok(cache) = cache().lock() {
        if let Some(images) = cache.entries.get(path) {
            return Some(images.clone());
        }
    }

    let source = ::image::open(path).ok()?;
    let (width, height) = (source.width(), source.height());
    if width == 0 || height == 0 {
        return None;
    }

    // Downscale before blurring so the work stays cheap; stretching the result
    // across the page is what makes it read as a blurred backdrop.
    let small = source.thumbnail(320, 320);
    let blurred = small.blur(6.0).to_rgba8();
    let (blurred_width, blurred_height) = blurred.dimensions();

    let (faded_width, faded_height, faded_pixels) = fade_edges(source.to_rgba8());

    let images = ArtworkImages {
        blurred: image::Handle::from_rgba(blurred_width, blurred_height, blurred.into_raw()),
        faded: image::Handle::from_rgba(faded_width, faded_height, faded_pixels),
    };

    if let Ok(mut cache) = cache().lock() {
        while cache.entries.len() >= MAX_CACHE_ENTRIES {
            let Some(oldest) = cache.order.pop_front() else {
                break;
            };
            cache.entries.remove(&oldest);
        }

        cache.entries.insert(path.to_path_buf(), images.clone());
        cache.order.push_back(path.to_path_buf());
    }

    Some(images)
}

/// Fades the edges of `image` to transparent so it blends into the blurred
/// backdrop instead of ending on a hard line.
fn fade_edges(image: ::image::RgbaImage) -> (u32, u32, Vec<u8>) {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return (width, height, image.into_raw());
    }

    // Fade over a fraction of each dimension, with sane bounds for tiny and
    // very large artworks.
    let fade_x = (width as f32 * 0.08).clamp(16.0, 256.0);
    let fade_y = (height as f32 * 0.08).clamp(16.0, 256.0);

    let alpha = |length: u32, fade: f32| -> Vec<u8> {
        (0..length)
            .map(|i| {
                let distance = i.min(length - 1 - i) as f32;
                let t = (distance / fade).min(1.0);
                let eased = t * t * (3.0 - 2.0 * t); // smoothstep
                (eased * 255.0).round() as u8
            })
            .collect()
    };

    let alpha_x = alpha(width, fade_x);
    let alpha_y = alpha(height, fade_y);

    let mut pixels = image.into_raw();
    let row_len = width as usize * 4;
    for (y, row) in pixels.chunks_exact_mut(row_len).enumerate() {
        let alpha_y = alpha_y[y] as u16;

        for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
            let alpha = (alpha_x[x] as u16 * alpha_y) / 255;
            pixel[3] = ((pixel[3] as u16 * alpha) / 255) as u8;
        }
    }

    (width, height, pixels)
}

/// Builds the artwork backdrop used by the store and game details pages.
///
/// The artwork is always fitted to the height of the band and centered, while a
/// blurred copy of it stretches behind to fill the entire area. The artwork's
/// edges fade into that backdrop so the transition is soft.
pub fn artwork_backdrop<'a, Message: 'a>(path: &str) -> Element<'a, Message> {
    let path = PathBuf::from(path);

    let Some(images) = artwork_images(&path) else {
        return iced::widget::container(
            image(path)
                .width(Length::Fill)
                .height(Length::Fixed(ARTWORK_HEIGHT))
                .content_fit(ContentFit::Cover),
        )
        .width(Length::Fill)
        .into();
    };

    let backdrop = image(images.blurred.clone())
        .width(Length::Fill)
        .height(Length::Fill)
        .content_fit(ContentFit::Fill);

    let foreground = image(images.faded.clone())
        .width(Length::Fill)
        .height(Length::Fill)
        .content_fit(ContentFit::Contain);

    stack![backdrop, foreground]
        .width(Length::Fill)
        .height(Length::Fixed(ARTWORK_HEIGHT))
        .into()
}
