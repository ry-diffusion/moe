//! What the chat screens read again and again and the shell only refreshes (card #657): the GPU textures of chat images and the markdown
//! segments of answers. The `Ui` keeps them; the shell asks it to warm, to forget a session, to evict dead images.

use std::collections::HashSet;
use std::sync::Arc;

use moe_core::{Img, Segment};

use crate::ui::Ui;

/// The cache key of an image: where its bytes live (the transcript hands the same `Arc` to every frame).
fn texture_key(img: &Img) -> usize {
    Arc::as_ptr(&img.bytes).cast::<u8>() as usize
}

/// Keeps only the entries whose image bytes something else still holds. Each entry keeps one
/// `Arc` of its own, so a count of 1 means no transcript, queue or composer shows the image any
/// more: no need to walk every item of every session.
pub(crate) fn evict_dead<V>(m: &mut std::collections::HashMap<usize, (Arc<[u8]>, V)>) {
    m.retain(|_, (bytes, _)| Arc::strong_count(bytes) > 1);
}

impl Ui {
    /// The cached texture of a chat image, when it was warmed.
    pub fn texture_cached(&self, img: &Img) -> Option<Arc<gpui::Image>> {
        self.textures.get(&texture_key(img)).map(|(_, t)| t.clone())
    }

    /// Cached GPU texture source for a chat image.
    pub fn texture(&mut self, img: &Img) -> Arc<gpui::Image> {
        self.textures
            .entry(texture_key(img))
            .or_insert_with(|| {
                let fmt = gpui::ImageFormat::from_mime_type(&img.mime).unwrap_or(gpui::ImageFormat::Png);
                (img.bytes.clone(), Arc::new(gpui::Image::from_bytes(fmt, img.bytes.to_vec())))
            })
            .1
            .clone()
    }

    /// Drops the segments of sessions that are gone or were cleared, and the textures no session shows any more.
    pub fn forget_session_caches(&mut self, ids: &HashSet<u64>) {
        self.segments_cache.retain(|(sid, _), _| !ids.contains(sid));
        evict_dead(&mut self.textures);
    }

    pub fn has_cached_segments(&self, sid: u64, idx: usize, len: usize) -> bool {
        self.segments_cache.get(&(sid, idx)).is_some_and(|(l, _)| *l == len)
    }

    pub fn get_cached_segments(&self, sid: u64, idx: usize) -> Option<Arc<Vec<Segment>>> {
        self.segments_cache.get(&(sid, idx)).map(|(_, s)| s.clone())
    }

    /// Cached `moe_core::segments(text)` per `(session_id, item_idx)`, invalidated only when `text.len()` changes.
    pub fn cached_segments(&mut self, sid: u64, idx: usize, text: &str) -> Arc<Vec<Segment>> {
        if let Some((len, segs)) = self.segments_cache.get(&(sid, idx))
            && *len == text.len()
        {
            return segs.clone();
        }
        let segs = Arc::new(moe_core::segments(text));
        self.segments_cache.insert((sid, idx), (text.len(), segs.clone()));
        segs
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn eviction_keeps_only_live_images() {
        let (a, b): (Arc<[u8]>, Arc<[u8]>) = (vec![1].into(), vec![2].into());
        let (ka, kb) = (Arc::as_ptr(&a).cast::<u8>() as usize, Arc::as_ptr(&b).cast::<u8>() as usize);
        let held_elsewhere = b.clone();
        let mut m = HashMap::from([(ka, (a, ())), (kb, (b, ()))]);
        evict_dead(&mut m);
        drop(held_elsewhere);
        assert_eq!(m.keys().copied().collect::<Vec<_>>(), vec![kb]);
    }

    #[test]
    fn segments_are_reused_until_the_text_length_changes() {
        let mut ui = Ui::default();
        let a = ui.cached_segments(1, 0, "olá");
        assert!(ui.has_cached_segments(1, 0, "olá".len()));
        assert!(Arc::ptr_eq(&a, &ui.cached_segments(1, 0, "olá")));
        let b = ui.cached_segments(1, 0, "olá mundo");
        assert!(!Arc::ptr_eq(&a, &b));
        ui.forget_session_caches(&HashSet::from([1]));
        assert!(ui.get_cached_segments(1, 0).is_none());
    }
}
