//! The transcript's items behind a revision (card #481): every way to change them bumps `rev`, so a screen can cache
//! what it derives from a transcript under `(session, rev)` and never walk the items again until they change.
//!
//! The revision is process-unique, not a per-transcript counter: a transcript that is replaced wholesale (loaded,
//! rewound, migrated) never shares a revision with the one it replaces, even when both were never touched.

use std::ops::{Index, IndexMut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Item;

static NEXT: AtomicU64 = AtomicU64::new(1);

fn fresh() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Items per block. Every block but the last holds exactly this many, so an index finds its block by division.
/// It is also the size of a stored slice (`session_chunks`, ADR 0035), so a save reads the blocks as they are, no copy.
/// shortcut: a fixed size. A streaming delta that lands while a reader holds a snapshot clones one block (at most
/// this many items), never the transcript; a 10k-item chat is 200 pointers. Revisit if a measurement on a long chat
/// shows the block clone, not the pointer copy, in a profile.
pub const BLOCK: usize = 50;

/// The transcript's items: a list that counts its own changes (`rev`) and shares its storage cheaply (card #462).
///
/// The items live in blocks of [`BLOCK`] behind `Arc`. `clone` copies the block list, not the items, so the shell can
/// hold a snapshot of the whole transcript while the host keeps writing: a write clones only the block it touches, and
/// only while a snapshot still holds that block. There is one copy of every item in memory, never two. Reads go
/// through `len`/`get`/`iter`/`Index`; writes are explicit methods.
#[derive(Clone, Debug)]
pub struct Items {
    blocks: Vec<Arc<Vec<Item>>>,
    len: usize,
    rev: u64,
}

impl Default for Items {
    fn default() -> Self {
        Self { blocks: vec![], len: 0, rev: fresh() }
    }
}

impl From<Vec<Item>> for Items {
    fn from(v: Vec<Item>) -> Self {
        let mut it = Self::default();
        it.fill(v);
        it
    }
}

impl FromIterator<Item> for Items {
    fn from_iter<I: IntoIterator<Item = Item>>(i: I) -> Self {
        Self::from(i.into_iter().collect::<Vec<_>>())
    }
}

impl Items {
    fn fill(&mut self, v: Vec<Item>) {
        self.len = v.len();
        self.blocks.clear();
        let mut it = v.into_iter().peekable();
        while it.peek().is_some() {
            self.blocks.push(Arc::new(it.by_ref().take(BLOCK).collect()));
        }
    }

    /// Changes whenever the items do (and only then, up to clones, which share their source's revision).
    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// Marks the items changed. Every mutator calls it; call it yourself after changing an item reached another way.
    pub fn touch(&mut self) {
        self.rev = fresh();
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, i: usize) -> Option<&Item> {
        (i < self.len).then(|| &self.blocks[i / BLOCK][i % BLOCK])
    }

    pub fn first(&self) -> Option<&Item> {
        self.get(0)
    }

    pub fn last(&self) -> Option<&Item> {
        self.len.checked_sub(1).and_then(|i| self.get(i))
    }

    pub fn iter(&self) -> Iter<'_> {
        Iter { items: self, front: 0, back: self.len }
    }

    /// The items from `from` on, oldest first.
    pub fn skip_to(&self, from: usize) -> Iter<'_> {
        Iter { items: self, front: from.min(self.len), back: self.len }
    }

    /// The items in `range`, oldest first (clamped to the list).
    pub fn range(&self, range: std::ops::Range<usize>) -> Iter<'_> {
        let back = range.end.min(self.len);
        Iter { items: self, front: range.start.min(back), back }
    }

    /// The items as the blocks hold them, oldest first: slices of [`BLOCK`] items, the last one shorter.
    pub fn blocks(&self) -> impl ExactSizeIterator<Item = &[Item]> + '_ {
        self.blocks.iter().map(|b| b.as_slice())
    }

    /// The blocks themselves, oldest first: keeping one costs a pointer until the list changes that block (MOE-1215).
    pub fn shared(&self) -> &[Arc<Vec<Item>>] {
        &self.blocks
    }

    pub fn contains(&self, it: &Item) -> bool
    where
        Item: PartialEq,
    {
        self.iter().any(|i| i == it)
    }

    pub fn to_vec(&self) -> Vec<Item> {
        self.iter().cloned().collect()
    }

    /// Position of the last item `f` accepts.
    pub fn rposition(&self, f: impl FnMut(&Item) -> bool) -> Option<usize> {
        self.iter().rposition(f)
    }

    /// The writable block of item `i` (cloned first when a snapshot still shares it).
    fn at_mut(&mut self, i: usize) -> &mut Item {
        &mut Arc::make_mut(&mut self.blocks[i / BLOCK])[i % BLOCK]
    }

    pub fn push(&mut self, it: Item) {
        self.touch();
        match self.blocks.last_mut().filter(|b| b.len() < BLOCK) {
            Some(b) => Arc::make_mut(b).push(it),
            None => self.blocks.push(Arc::new(vec![it])),
        }
        self.len += 1;
    }

    pub fn pop(&mut self) -> Option<Item> {
        self.touch();
        let last = self.blocks.last_mut()?;
        let it = Arc::make_mut(last).pop();
        if last.is_empty() {
            self.blocks.pop();
        }
        self.len -= usize::from(it.is_some());
        it
    }

    pub fn insert(&mut self, at: usize, it: Item) {
        self.touch();
        let mut v = self.take_all();
        v.insert(at, it);
        self.fill(v);
    }

    pub fn remove(&mut self, at: usize) -> Item {
        self.touch();
        let mut v = self.take_all();
        let it = v.remove(at);
        self.fill(v);
        it
    }

    pub fn truncate(&mut self, n: usize) {
        self.touch();
        if n >= self.len {
            return;
        }
        self.blocks.truncate(n.div_ceil(BLOCK));
        if let Some(last) = self.blocks.last_mut().filter(|b| b.len() > n - (n.div_ceil(BLOCK) - 1) * BLOCK) {
            let keep = n - (n.div_ceil(BLOCK) - 1) * BLOCK;
            Arc::make_mut(last).truncate(keep);
        }
        self.len = n;
    }

    pub fn clear(&mut self) {
        self.touch();
        self.blocks.clear();
        self.len = 0;
    }

    pub fn retain(&mut self, mut f: impl FnMut(&Item) -> bool) {
        self.touch();
        let mut v = self.take_all();
        v.retain(|i| f(i));
        self.fill(v);
    }

    pub fn extend(&mut self, it: impl IntoIterator<Item = Item>) {
        self.touch();
        for i in it {
            match self.blocks.last_mut().filter(|b| b.len() < BLOCK) {
                Some(b) => Arc::make_mut(b).push(i),
                None => self.blocks.push(Arc::new(vec![i])),
            }
            self.len += 1;
        }
    }

    pub fn last_mut(&mut self) -> Option<&mut Item> {
        self.touch();
        let i = self.len.checked_sub(1)?;
        Some(self.at_mut(i))
    }

    /// The last item `f` accepts, writable. The search only reads, so no block but the one of that item is cloned: a walk of [`Items::iter_mut`]
    /// that finds nothing clones all of them.
    pub fn last_where_mut(&mut self, f: impl FnMut(&Item) -> bool) -> Option<&mut Item> {
        let i = self.rposition(f)?;
        self.get_mut(i)
    }

    /// Writable items, oldest first (walks back to front too). A block a snapshot shares is cloned only when the walk reaches it.
    pub fn iter_mut(&mut self) -> IterMut<'_> {
        self.touch();
        self.blocks.iter_mut().flat_map(block_mut as BlockMut)
    }

    /// Writable items from `from` on, oldest first (walks back to front too). Blocks before `from` are not touched.
    pub fn iter_mut_from(&mut self, from: usize) -> impl DoubleEndedIterator<Item = &mut Item> {
        self.touch();
        let skip = from.min(self.len);
        let (first_block, within) = (skip / BLOCK, skip % BLOCK);
        self.blocks.iter_mut().enumerate().skip(first_block).flat_map(move |(n, b)| {
            let start = if n == first_block { within } else { 0 };
            Arc::make_mut(b)[start..].iter_mut()
        })
    }

    pub fn get_mut(&mut self, i: usize) -> Option<&mut Item> {
        self.touch();
        (i < self.len).then(|| self.at_mut(i))
    }

    /// The items out, leaving none (the revision changes).
    pub fn take(&mut self) -> Vec<Item> {
        self.touch();
        self.take_all()
    }

    fn take_all(&mut self) -> Vec<Item> {
        let blocks = std::mem::take(&mut self.blocks);
        self.len = 0;
        let mut v = Vec::with_capacity(blocks.iter().map(|b| b.len()).sum());
        for b in blocks {
            v.extend(Arc::try_unwrap(b).unwrap_or_else(|shared| (*shared).clone()));
        }
        v
    }

    /// How many blocks this list shares with `other` (the same allocation): what a snapshot costs to keep.
    pub fn shared_blocks(&self, other: &Items) -> usize {
        self.blocks.iter().zip(&other.blocks).filter(|(a, b)| Arc::ptr_eq(a, b)).count()
    }
}

type BlockMut = for<'a> fn(&'a mut Arc<Vec<Item>>) -> std::slice::IterMut<'a, Item>;

fn block_mut(b: &mut Arc<Vec<Item>>) -> std::slice::IterMut<'_, Item> {
    Arc::make_mut(b).iter_mut()
}

/// Writable walk over [`Items`].
pub type IterMut<'a> = std::iter::FlatMap<std::slice::IterMut<'a, Arc<Vec<Item>>>, std::slice::IterMut<'a, Item>, BlockMut>;

/// Oldest-first walk over [`Items`]; walks back to front too.
#[derive(Clone)]
pub struct Iter<'a> {
    items: &'a Items,
    front: usize,
    back: usize,
}

impl<'a> Iterator for Iter<'a> {
    type Item = &'a Item;
    fn next(&mut self) -> Option<&'a Item> {
        (self.front < self.back).then(|| {
            let it = &self.items.blocks[self.front / BLOCK][self.front % BLOCK];
            self.front += 1;
            it
        })
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.back - self.front;
        (n, Some(n))
    }
    fn nth(&mut self, n: usize) -> Option<&'a Item> {
        self.front = (self.front + n).min(self.back);
        self.next()
    }
}

impl DoubleEndedIterator for Iter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        (self.front < self.back).then(|| {
            self.back -= 1;
            &self.items.blocks[self.back / BLOCK][self.back % BLOCK]
        })
    }
}

impl ExactSizeIterator for Iter<'_> {}

impl Index<usize> for Items {
    type Output = Item;
    fn index(&self, i: usize) -> &Item {
        self.get(i).expect("item index in range")
    }
}

impl IndexMut<usize> for Items {
    fn index_mut(&mut self, i: usize) -> &mut Item {
        self.touch();
        assert!(i < self.len, "item index in range");
        self.at_mut(i)
    }
}

impl<'a> IntoIterator for &'a Items {
    type Item = &'a Item;
    type IntoIter = Iter<'a>;
    fn into_iter(self) -> Iter<'a> {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut Items {
    type Item = &'a mut Item;
    type IntoIter = IterMut<'a>;
    fn into_iter(self) -> IterMut<'a> {
        self.iter_mut()
    }
}

impl PartialEq for Items {
    fn eq(&self, o: &Self) -> bool {
        self.len == o.len && self.iter().eq(o.iter())
    }
}

impl PartialEq<Vec<Item>> for Items {
    fn eq(&self, o: &Vec<Item>) -> bool {
        self.len == o.len() && self.iter().eq(o.iter())
    }
}

impl IntoIterator for Items {
    type Item = Item;
    type IntoIter = std::vec::IntoIter<Item>;
    fn into_iter(mut self) -> Self::IntoIter {
        self.take_all().into_iter()
    }
}

impl Serialize for Items {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.iter())
    }
}

impl<'de> Deserialize<'de> for Items {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        super::lenient_items(d).map(Self::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user() -> Item {
        Item::Error { text: "x".into() }
    }

    #[test]
    fn every_write_changes_the_revision_and_reads_do_not() {
        let mut it = Items::default();
        let mut last = it.rev();
        let mut moved = |it: &Items| {
            let r = it.rev();
            let m = r != last;
            last = r;
            m
        };
        it.push(user());
        assert!(moved(&it));
        let _ = (it.len(), it.iter().count(), it.last(), &it[0]);
        assert!(!moved(&it), "reading must not invalidate");
        it[0] = user();
        assert!(moved(&it));
        it.insert(0, user());
        assert!(moved(&it));
        it.last_mut();
        assert!(moved(&it));
        it.retain(|_| true);
        assert!(moved(&it));
        it.truncate(1);
        assert!(moved(&it));
        it.clear();
        assert!(moved(&it));
    }

    #[test]
    fn a_replaced_or_loaded_list_never_shares_a_revision() {
        let a = Items::from(vec![user()]);
        let b = Items::from(vec![user()]);
        assert_ne!(a.rev(), b.rev());
        let c: Items = serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
        assert_ne!(a.rev(), c.rev());
        assert_eq!(a.clone().rev(), a.rev(), "a clone is the same content");
    }

    fn n(i: usize) -> Item {
        Item::Error { text: i.to_string() }
    }

    /// Every operation gives what the same operation on a plain `Vec` gives, across block edges.
    #[test]
    fn blocks_behave_like_a_vec() {
        let mut it = Items::default();
        let mut model: Vec<Item> = vec![];
        let mut seed = 7_u64;
        let mut rnd = |m: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as usize) % m.max(1)
        };
        for step in 0..3000 {
            match rnd(9) {
                0..=3 => {
                    it.push(n(step));
                    model.push(n(step));
                }
                4 => assert_eq!(it.pop(), model.pop()),
                5 if !model.is_empty() => {
                    let at = rnd(model.len() + 1);
                    it.insert(at, n(step));
                    model.insert(at, n(step));
                }
                6 if !model.is_empty() => {
                    let at = rnd(model.len());
                    assert_eq!(it.remove(at), model.remove(at));
                }
                7 if model.len() > 3 => {
                    let k = rnd(model.len());
                    it.truncate(k);
                    model.truncate(k);
                }
                _ if !model.is_empty() => {
                    let at = rnd(model.len());
                    it[at] = n(step + 100_000);
                    model[at] = n(step + 100_000);
                }
                _ => {}
            }
            assert_eq!(it.len(), model.len());
        }
        assert_eq!(it, model);
        assert_eq!(it.iter().rev().count(), model.len());
        assert_eq!(it.range(40..160).count(), model.len().min(160).saturating_sub(40));
        assert_eq!(it.skip_to(77).count(), model.len().saturating_sub(77));
        let mut w = it.clone();
        w.iter_mut_from(BLOCK + 3).for_each(|x| *x = n(0));
        assert!(w.iter().skip(BLOCK + 3).all(|x| *x == n(0)));
        assert_eq!(w.iter().take(BLOCK + 3).cloned().collect::<Vec<_>>(), model.iter().take(BLOCK + 3).cloned().collect::<Vec<_>>());
        assert_eq!(it, model, "a write on the clone leaves the source alone");
    }

    /// The card #462 cost rule: holding a snapshot of the whole transcript costs block pointers, and a streaming write
    /// on top of it clones one block, never the list.
    #[test]
    fn a_snapshot_shares_blocks_and_a_write_clones_one() {
        let mut live = Items::from((0..BLOCK * 40 + 5).map(n).collect::<Vec<_>>());
        let snap = live.clone();
        assert_eq!(live.shared_blocks(&snap), 41, "nothing is copied by taking a snapshot");
        // The streaming case: the last item grows while the reader holds the snapshot.
        *live.last_mut().expect("items") = n(9);
        assert_eq!(live.shared_blocks(&snap), 40, "only the block of the last item was cloned");
        live.push(n(10));
        assert_eq!(live.shared_blocks(&snap), 40);
        // An update to an old item (a tool result) clones its block alone.
        *live.get_mut(BLOCK * 3 + 1).expect("item") = n(11);
        assert_eq!(live.shared_blocks(&snap), 39);
        assert_eq!(snap.len(), BLOCK * 40 + 5, "the snapshot still sees what it saw");
        assert_eq!(snap[BLOCK * 3 + 1], n(BLOCK * 3 + 1));
        // Walking back from the end (find the tool a result belongs to) clones only the blocks it reaches.
        let mut w = snap.clone();
        let _ = w.iter_mut().rev().find(|i| **i == n(BLOCK * 40 + 4));
        assert_eq!(w.shared_blocks(&snap), 40);
    }

    /// A stored slice is a block: `session_chunks` bodies are unchanged by the block list (ADR 0035/0045).
    #[test]
    fn stored_slices_are_the_blocks() {
        let it = Items::from((0..BLOCK * 2 + 7).map(n).collect::<Vec<_>>());
        let lens: Vec<usize> = it.blocks().map(<[Item]>::len).collect();
        assert_eq!(lens, [BLOCK, BLOCK, 7]);
        let flat: Vec<Item> = it.blocks().flatten().cloned().collect();
        assert_eq!(serde_json::to_string(&flat).unwrap(), serde_json::to_string(&it).unwrap(), "same JSON as a plain list");
    }
}
