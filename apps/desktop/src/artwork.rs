//! Keep the visible shelf and player, then fill the remaining space with
//! recently used covers. The account-scoped file cache stays independent.
use crate::material::{Moment, Palette};
use gpui::{
    App, AppContext, Asset, Entity, Global, ImageAssetLoader, ImageCache, ImageCacheError, Img,
    RenderImage, Resource, Styled, WeakEntity, Window, img,
};
use image::{DynamicImage, Frame, ImageDecoder, ImageFormat, ImageReader, Limits};
use music_core::{COVER_SIZE, MAX_COVER_BYTES, MAX_COVER_EDGE};
use std::{
    collections::HashMap,
    fs::File,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

const BUDGET: usize = 32 * 1024 * 1024;
const PENDING: usize = COVER_SIZE as usize * COVER_SIZE as usize * 4;
// Tiny thumbnails and failed reads still hold a resource, a task and a slot.
const MIN_COST: usize = BUDGET / 256;

type Loaded = Result<Arc<RenderImage>, ImageCacheError>;
struct Thumbnail;

impl Asset for Thumbnail {
    type Source = Arc<Path>;
    type Output = Loaded;

    fn load(path: Arc<Path>, _: &mut App) -> impl Future<Output = Loaded> + Send + 'static {
        read_thumbnail(path)
    }
}

async fn read_thumbnail(path: Arc<Path>) -> Loaded {
    // An uncooperative server may ignore getCoverArt's size. Bound the
    // number of full-resolution buffers, even on many-core desktops.
    static DECODERS: async_lock::Semaphore = async_lock::Semaphore::new(2);
    let _permit = DECODERS.acquire().await;
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_COVER_BYTES as u64 {
        return Err(ImageCacheError::Asset("Invalid cover file".into()));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_COVER_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    decode(&bytes)
}

fn decode(bytes: &[u8]) -> Loaded {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    if bytes.len() > MAX_COVER_BYTES
        || !matches!(
            reader.format(),
            Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP)
        )
    {
        return Err(ImageCacheError::Asset("Invalid cover image".into()));
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_COVER_EDGE as u32);
    limits.max_image_height = Some(MAX_COVER_EDGE as u32);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    if image.width().max(image.height()) > COVER_SIZE {
        image = image.thumbnail(COVER_SIZE, COVER_SIZE);
    }
    image.apply_orientation(orientation);
    let mut pixels = image.into_rgba8();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2); // GPUI expects BGRA.
    }
    Ok(Arc::new(RenderImage::new([Frame::new(pixels)])))
}

/// Give the system a small, orientation-correct thumbnail in a format
/// AppKit understands, using the same decode limits as the player.
#[cfg(target_os = "macos")]
pub(super) async fn system_cover(path: Arc<Path>) -> Option<Vec<u8>> {
    use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
    let image = read_thumbnail(path).await.ok()?;
    let size = image.size(0);
    let mut rgba = image.as_bytes(0)?.to_vec();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(
            &rgba,
            size.width.0 as u32,
            size.height.0 as u32,
            ExtendedColorType::Rgba8,
        )
        .ok()?;
    Some(bytes)
}

/// Colors for the player, from the cover it shows. Shares the decoder limit
/// with the thumbnails and works on roughly 100 × 100 samples.
pub(super) async fn read_palette(path: Arc<Path>) -> Option<Palette> {
    let image = read_thumbnail(path).await.ok()?;
    let size = image.size(0);
    let step = (size.width.0.max(size.height.0) / 100).max(1) as usize;
    let width = (size.width.0 as usize).max(1);
    let (pixels, _) = image.as_bytes(0)?.as_chunks::<4>();
    let samples = pixels
        .chunks(width)
        .step_by(step)
        .flat_map(|line| line.iter().step_by(step))
        // Stored as BGRA. Transparent pixels show no color of their own.
        .filter(|pixel| pixel[3] > 127)
        .map(|pixel| [pixel[2], pixel[1], pixel[0]]);
    Some(Palette::from_pixels(samples))
}

#[derive(Default)]
struct Entry {
    cost: usize,
    last_used: u64,
    appeared: Option<Moment>,
    failed: bool,
}

/// Lets every view that draws a cover ask how far it has faded in.
struct Shelf(WeakEntity<Covers>);

impl Global for Shelf {}

#[derive(Default)]
pub(super) struct Covers {
    images: HashMap<Arc<Path>, Entry>,
    serial: u64,
}

fn release(path: &Arc<Path>, window: Option<&mut Window>, cx: &mut App) {
    let result = cx.fetch_asset::<Thumbnail>(path);
    cx.remove_asset::<Thumbnail>(path);
    if let Some(Ok(image)) = result {
        cx.drop_image(image, window);
    }
}

impl Covers {
    pub fn new(cx: &mut App) -> Entity<Self> {
        let cache = cx.new(|_| Self::default());
        cx.observe_release(&cache, |cache, cx| {
            for path in cache.images.keys() {
                release(path, None, cx);
            }
        })
        .detach();
        cx.set_global(Shelf(cache.downgrade()));
        cache
    }

    /// A cover that fades in once it is decoded. One that is still in memory
    /// is simply there. It names its cache, as the one around it is out of
    /// reach for anything drawn on top of the page.
    pub fn image(path: &str, cx: &App) -> Img {
        let image = img(PathBuf::from(path));
        let Some(cache) = cx.try_global::<Shelf>().and_then(|shelf| shelf.0.upgrade()) else {
            return image;
        };
        let shown = cache
            .read(cx)
            .images
            .get(Path::new(path))
            .map_or(1., |entry| entry.appeared.map_or(0., |at| at.fade(0., cx)));
        image.image_cache(&cache).opacity(shown)
    }

    /// Sweep once after a page render. Player clock ticks reuse the page and
    /// don't schedule a sweep. A large window may need more than the budget
    /// for its visible rows, which must never evict each other mid-frame.
    pub fn begin_frame(cache: &Entity<Self>, window: &Window, cx: &mut App) {
        let before = cache.read(cx).serial;
        let cache = cache.downgrade();
        window.defer(cx, move |window, cx| {
            let _ = cache.update(cx, |this, cx| {
                let entries = this
                    .images
                    .iter()
                    .map(|(key, entry)| (key, entry.last_used, entry.cost));
                let mut gone = evictions(entries, before, BUDGET);
                // The file may have been cleared and downloaded again since.
                let failed = this.images.iter();
                gone.extend(
                    failed
                        .filter(|(_, entry)| entry.failed && entry.last_used <= before)
                        .map(|(key, _)| key.clone()),
                );
                for key in gone {
                    if this.images.remove(&key).is_some() {
                        release(&key, Some(window), cx);
                    }
                }
            });
        });
    }
}

impl ImageCache for Covers {
    fn load(&mut self, resource: &Resource, window: &mut Window, cx: &mut App) -> Option<Loaded> {
        let path = match resource {
            Resource::Path(path) => path,
            Resource::Embedded(_) => return window.use_asset::<ImageAssetLoader>(resource, cx),
            Resource::Uri(_) => {
                return Some(Err(ImageCacheError::Asset("Expected local artwork".into())));
            }
        };
        self.serial += 1;
        let image = window.use_asset::<Thumbnail>(path, cx);
        let known = self.images.contains_key(path);
        let entry = self.images.entry(path.clone()).or_default();
        entry.last_used = self.serial;
        if image.is_some() {
            let appeared = entry.appeared.get_or_insert_with(|| {
                if known {
                    Moment::now(cx)
                } else {
                    Moment::default()
                }
            });
            if appeared.fade(0., cx) < 1. {
                window.request_animation_frame();
            }
        }
        entry.failed = matches!(image, Some(Err(_)));
        entry.cost = match &image {
            Some(Ok(image)) => image
                .as_bytes(0)
                .map_or(MIN_COST, <[u8]>::len)
                .max(MIN_COST),
            Some(Err(_)) => MIN_COST,
            None => PENDING,
        };
        image
    }
}

fn evictions<'a, K: Clone + 'a>(
    entries: impl Iterator<Item = (&'a K, u64, usize)>,
    before: u64,
    budget: usize,
) -> Vec<K> {
    let mut idle = Vec::new();
    let mut total = 0;
    for (key, last_used, bytes) in entries {
        total += bytes;
        if last_used <= before {
            idle.push((last_used, key, bytes));
        }
    }
    if total <= budget {
        return Vec::new();
    }
    idle.sort_unstable_by_key(|entry| entry.0);
    let mut remove = Vec::new();
    for (_, key, bytes) in idle {
        remove.push(key.clone());
        total -= bytes;
        if total <= budget {
            break;
        }
    }
    remove
}

#[cfg(test)]
mod tests {
    use super::{BUDGET, COVER_SIZE, MAX_COVER_EDGE, MIN_COST, PENDING, decode, evictions};
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    fn cover(width: u32, height: u32) -> Vec<u8> {
        let pixels = RgbaImage::from_pixel(width, height, Rgba([27, 69, 153, 242]));
        let mut bytes = Cursor::new(Vec::new());
        pixels.write_to(&mut bytes, ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn thumbnails_maintain_aspect_ratio_and_gpu_channel_order() {
        for (width, height, expected) in [
            (5, 9, (5, 9)),
            (1680, 840, (COVER_SIZE, COVER_SIZE / 2)),
            (600, 1200, (COVER_SIZE / 2, COVER_SIZE)),
        ] {
            let image = decode(&cover(width, height)).unwrap();
            let size = image.size(0);
            assert_eq!((size.width.0 as u32, size.height.0 as u32), expected);
            assert_eq!(&image.as_bytes(0).unwrap()[..4], &[153, 69, 27, 242]);
            assert_eq!(image.frame_count(), 1);
        }
        assert!(decode(&cover(1, MAX_COVER_EDGE as u32 + 1)).is_err());
        assert!(decode(b"<svg/>").is_err());
    }

    #[test]
    fn artwork_budget_counts_bytes_and_protects_visible_rows() {
        let entries = [(&'c', 3, 8), (&'b', 2, 4), (&'d', 4, 5), (&'a', 1, 3)];
        assert!(evictions(entries.into_iter(), 3, 20).is_empty());
        assert_eq!(evictions(entries.into_iter(), 3, 15), ['a', 'b']);
        assert_eq!(evictions(entries.into_iter(), 2, 4), ['a', 'b']);
        assert!(evictions(entries.into_iter(), 0, 0).is_empty());
    }

    #[test]
    fn long_scroll_releases_inactive_covers_and_missing_files() {
        let rows: Vec<_> = (1..=500).collect();
        for cost in [PENDING, MIN_COST] {
            let entries = rows.iter().map(|key| (key, *key, cost));
            let evicted = evictions(entries, 490, BUDGET);
            assert_eq!(evicted.len(), rows.len() - BUDGET / cost);
            assert_eq!(evicted, rows[..evicted.len()]);
        }
    }
}
