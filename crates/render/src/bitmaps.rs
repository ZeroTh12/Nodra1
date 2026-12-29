//! GPU bitmap cache: CPU `Image`s uploaded once per D2D device and reused across frames.
//!
//! The cache is **bounded**. It used to be an unbounded `HashMap`, and a long session grew the
//! device's local memory without limit (a logged session reached 370 MB of GPU-local memory):
//! every icon size / DPI / tab the user had ever visited kept its texture resident, and the app
//! only got the memory back by rebuilding the whole D3D + D2D + Composition stack — which froze
//! the desktop for up to 1965 ms. Evicting the least recently drawn entries keeps the working
//! set at what the fences actually show, so the rebuild path stops being routine.

use crate::backdrop::{Image, MonitorBackdrop};
use crate::stack::RenderStack;
use std::collections::HashMap;
use std::rc::Rc;
use windows_canvas::{Bitmap, DrawingSession};
use windows_core::{Interface, Result};

/// Byte budget for the icon/crop textures this cache keeps resident on a machine with room
/// to spare.
///
/// Sized well above a realistic working set so eviction never touches something a fence is
/// about to draw: 109 desktop items × a 96 px icon (37 KB) is ~4 MB, and even keeping three
/// sizes and the shortcut-arrow variants of every item stays under 20 MB. The budget exists to
/// stop unbounded growth across a long session, not to squeeze the cache.
///
/// A low-end machine gets [`pecofence_core::tier::Tier::LOW`]'s smaller budget instead: there a
/// cache that grows past 30 MB is memory the foreground app has to page for, and re-uploading a
/// few icons costs one icon extraction each.
const BYTE_BUDGET: usize = 96 << 20;

/// One cached texture with what the budget and the LRU need.
///
/// `bitmap` is `Option` so the accounting tests can build entries without a D3D device
/// (`windows_canvas::Bitmap` has no device-free constructor). Production inserts only `Some`.
struct Entry {
    bitmap: Option<Bitmap>,
    bytes: usize,
    /// Draw generation of the last use; the lowest values are evicted first.
    used: u64,
}

pub struct BitmapCache {
    map: HashMap<String, Entry>,
    /// Sum of `Entry::bytes`; kept exact so the budget check costs no scan.
    bytes: usize,
    /// Monotonic draw generation, advanced on every upload (see `get_or_upload`).
    generation: u64,
    /// How much this cache may hold, in bytes. Set from the machine's tier at startup
    /// (`pecofence_core::tier::Tier::bitmap_budget_mb`); the default suits a machine with room.
    budget: usize,
    pub(crate) glass_wallpaper: crate::gpu_glass::WallpaperCache,
}

impl Default for BitmapCache {
    fn default() -> Self {
        Self::new()
    }
}

impl BitmapCache {
    pub fn new() -> Self {
        Self::with_budget(BYTE_BUDGET >> 20)
    }

    /// A cache that keeps at most `budget_mb` megabytes of textures (0 means the default).
    ///
    /// Every place that reads `BYTE_BUDGET` must read [`Self::budget`] instead, or an
    /// eviction test would pass while production kept the old limit.
    pub fn with_budget(budget_mb: usize) -> Self {
        Self {
            map: HashMap::new(),
            bytes: 0,
            generation: 0,
            budget: if budget_mb == 0 {
                BYTE_BUDGET
            } else {
                budget_mb << 20
            },
            glass_wallpaper: Default::default(),
        }
    }

    /// The budget in bytes this cache evicts against.
    pub fn budget(&self) -> usize {
        self.budget
    }

    pub fn get(&mut self, key: &str) -> Option<Bitmap> {
        let generation = self.generation;
        let entry = self.map.get_mut(key)?;
        entry.used = generation;
        entry.bitmap.clone()
    }

    /// Returns the cached bitmap for `key`, uploading `image` on first use.
    pub fn get_or_upload(
        &mut self,
        session: &DrawingSession<'_>,
        key: &str,
        image: &Image,
    ) -> Result<Bitmap> {
        if let Some(bitmap) = self.get(key) {
            return Ok(bitmap);
        }
        // An upload means a new draw pass is materialising. Bumping the generation here (rather
        // than requiring every call site to announce a frame) makes the entries this pass is
        // about to fetch count as "current", so `evict_over_budget` cannot drop one of them
        // between two lookups of the same draw.
        self.generation = self.generation.wrapping_add(1);
        let bitmap = session.create_bitmap(&image.bgra, image.width, image.height)?;
        // What the upload costs on the device: four bytes per pixel, BGRA.
        let bytes = image.width as usize * image.height as usize * 4;
        self.bytes = self.bytes.saturating_add(bytes);
        self.map.insert(
            key.to_string(),
            Entry {
                bitmap: Some(bitmap.clone()),
                bytes,
                used: self.generation,
            },
        );
        self.evict_over_budget();
        Ok(bitmap)
    }

    /// Drops the least recently drawn entries until the budget holds again. Entries used in the
    /// current draw pass are never evicted: they are the ones being composited right now, and a
    /// failed lookup there would blank a fence. Callers hold `Bitmap` clones, so an entry that
    /// does go stays alive until the frame that uses it is done — only its key is forgotten.
    fn evict_over_budget(&mut self) {
        if self.bytes <= self.budget {
            return;
        }
        let current = self.generation;
        // Victim candidates in eviction order. `select_nth_unstable_by_key` would avoid the
        // sort, but the cache holds hundreds of entries, not millions.
        let mut candidates: Vec<(u64, String)> = self
            .map
            .iter()
            .filter(|(_, e)| e.used != current)
            .map(|(k, e)| (e.used, k.clone()))
            .collect();
        candidates.sort_unstable_by_key(|(used, _)| *used);
        for (_, key) in candidates {
            if self.bytes <= self.budget {
                break;
            }
            if let Some(entry) = self.map.remove(&key) {
                self.bytes = self.bytes.saturating_sub(entry.bytes);
            }
        }
    }

    /// Bytes currently held by the keyed textures (diagnostics, `--dump-stats`).
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Removes one key and keeps the byte total exact. Every removal path goes through here:
    /// `retain`/`clear` touching the map directly would leave `bytes` overstating the cache and
    /// make the budget start evicting live entries.
    fn take(&mut self, key: &str) -> Option<Entry> {
        let entry = self.map.remove(key)?;
        self.bytes = self.bytes.saturating_sub(entry.bytes);
        Some(entry)
    }

    /// Drops every bitmap whose key starts with `prefix` (an icon key at any size / variant).
    pub fn remove_prefix(&mut self, prefix: &str) {
        let victims: Vec<String> = self
            .map
            .keys()
            .filter(|k| k.starts_with(prefix))
            .cloned()
            .collect();
        for key in victims {
            self.take(&key);
        }
    }

    pub fn remove(&mut self, key: &str) {
        self.take(key);
    }

    /// Keeps the keyed bitmaps `keep` accepts (wallpaper uploads are not keyed).
    pub fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        let victims: Vec<String> = self
            .map
            .iter()
            .filter(|(k, _)| !keep(k))
            .map(|(k, _)| k.clone())
            .collect();
        for key in victims {
            self.take(&key);
        }
    }

    /// Drops the keyed bitmaps (icons, crops) but keeps wallpaper uploads: those are keyed
    /// by their backdrop set and cost a full decode to redo once their pixels are released.
    pub fn clear_keyed(&mut self) {
        self.map.clear();
        self.bytes = 0;
    }

    /// Releases wallpaper textures whose backdrop set is gone (see `WallpaperCache::prune`).
    pub fn prune_wallpapers(&mut self) {
        self.glass_wallpaper.prune();
    }

    /// Uploads a Liquid Glass wallpaper set no fence draws yet (another virtual desktop's,
    /// prepared in advance), so its full-resolution pixels leave process memory now rather
    /// than at the first draw. The upload goes through a 1x1 surface of the stack's device.
    pub fn preload_wallpaper(
        &mut self,
        stack: &RenderStack,
        sources: &Rc<Vec<MonitorBackdrop>>,
    ) -> Result<()> {
        let surface = stack.graphics().create_drawing_surface(1.0, 1.0)?;
        let (context, _) = surface.begin_draw::<windows_canvas::ID2D1DeviceContext>()?;
        let result = context
            .cast()
            .and_then(|context| self.glass_wallpaper.preload(&context, sources));
        let ended = surface.end_draw();
        // The upload leaves driver staging memory behind, like a panel draw: schedule the trim.
        crate::stack::note_draw();
        result.and(ended)
    }

    /// Drops everything (e.g. after device loss).
    pub fn clear(&mut self) {
        self.map.clear();
        self.bytes = 0;
        self.glass_wallpaper.clear();
    }

    pub fn glass_wallpaper_uploads(&self) -> u64 {
        self.glass_wallpaper.uploads
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in `Entry` for the accounting tests below. Eviction and removal only read
    /// `bytes`/`used`; `Bitmap` has no device-free constructor, so the tests exercise the byte
    /// bookkeeping and the eviction order rather than a real upload.
    fn entry(bytes: usize, used: u64) -> Entry {
        Entry {
            bitmap: None,
            bytes,
            used,
        }
    }

    #[test]
    fn retention_paths_keep_the_byte_total_exact() {
        // The byte total must never overstate: an overstated total makes the budget evict live
        // entries. Removing a key twice, by prefix and by retain, all must land on zero.
        let mut cache = BitmapCache::new();
        cache.bytes = 4096;
        cache.map.insert("file:a@96".into(), entry(1024, 0));
        cache.map.insert("file:a@48".into(), entry(1024, 0));
        cache.map.insert("ext:b@96".into(), entry(1024, 0));
        cache.map.insert("crop:1".into(), entry(1024, 0));

        cache.remove("file:a@96");
        assert_eq!(cache.bytes(), 3072);
        // Removing an absent key must not subtract anything.
        cache.remove("file:a@96");
        assert_eq!(cache.bytes(), 3072);

        cache.remove_prefix("file:a@");
        assert_eq!(cache.bytes(), 2048);

        cache.retain(|k| k == "ext:b@96");
        assert_eq!(cache.bytes(), 1024);

        cache.clear_keyed();
        assert_eq!(cache.bytes(), 0);
        assert_eq!(cache.len(), 0);
    }

    #[test]
    fn eviction_stops_at_the_budget_and_spares_the_current_frame() {
        let mut cache = BitmapCache::new();
        // Below the budget: nothing goes.
        cache.bytes = 1024;
        cache.map.insert("old".into(), entry(1024, 0));
        cache.evict_over_budget();
        assert_eq!(cache.len(), 1);

        // Over budget: the oldest entry goes first, and the byte total follows.
        let mut cache = BitmapCache::new();
        cache.generation = 10;
        // Three entries that together exceed the budget by a little: one eviction suffices.
        let per = BYTE_BUDGET / 3 + 1024;
        cache.bytes = per * 3;
        cache.map.insert("old".into(), entry(per, 1));
        cache.map.insert("mid".into(), entry(per, 5));
        cache.map.insert("now".into(), entry(per, 10));
        assert!(cache.bytes() > BYTE_BUDGET);
        cache.evict_over_budget();
        assert!(!cache.map.contains_key("old"), "oldest entry kept");
        assert!(cache.map.contains_key("mid"));
        assert!(cache.map.contains_key("now"));
        assert_eq!(cache.bytes(), per * 2);
        assert!(cache.bytes() <= BYTE_BUDGET);
    }

    #[test]
    fn eviction_never_drops_what_the_current_frame_reads() {
        // A frame that uploads more than the whole budget in one pass must still draw: the
        // entries it just fetched are the ones it is compositing, so none of them may go.
        let mut cache = BitmapCache::new();
        cache.generation = 7;
        let per = BYTE_BUDGET / 2 + 4096;
        cache.map.insert("a".into(), entry(per, 7));
        cache.map.insert("b".into(), entry(per, 7));
        cache.bytes = per * 2;
        assert!(cache.bytes > BYTE_BUDGET);
        cache.evict_over_budget();
        assert_eq!(cache.len(), 2, "current-frame entries evicted");
    }
}
