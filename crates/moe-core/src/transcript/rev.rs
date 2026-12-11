//! The transcript's items behind a revision (card #481): every way to change them bumps `rev`, so a screen can cache
//! what it derives from a transcript under `(session, rev)` and never walk the items again until they change.
//!
//! The revision is process-unique, not a per-transcript counter: a transcript that is replaced wholesale (loaded,
//! rewound, migrated) never shares a revision with the one it replaces, even when both were never touched.

use std::ops::{Deref, Index, IndexMut};
use std::slice::SliceIndex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Item;

static NEXT: AtomicU64 = AtomicU64::new(1);

fn fresh() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// `Vec<Item>` that counts its own changes. Reads go through `Deref<[Item]>`; writes are explicit methods.
#[derive(Clone, Debug)]
pub struct Items {
    v: Vec<Item>,
    rev: u64,
}

impl Default for Items {
    fn default() -> Self {
        Self { v: vec![], rev: fresh() }
    }
}

impl From<Vec<Item>> for Items {
    fn from(v: Vec<Item>) -> Self {
        Self { v, rev: fresh() }
    }
}

impl Items {
    /// Changes whenever the items do (and only then, up to clones, which share their source's revision).
    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// Marks the items changed. Every mutator calls it; call it yourself after changing an item reached another way.
    pub fn touch(&mut self) {
        self.rev = fresh();
    }

    pub fn push(&mut self, it: Item) {
        self.touch();
        self.v.push(it);
    }

    pub fn pop(&mut self) -> Option<Item> {
        self.touch();
        self.v.pop()
    }

    pub fn insert(&mut self, at: usize, it: Item) {
        self.touch();
        self.v.insert(at, it);
    }

    pub fn remove(&mut self, at: usize) -> Item {
        self.touch();
        self.v.remove(at)
    }

    pub fn truncate(&mut self, n: usize) {
        self.touch();
        self.v.truncate(n);
    }

    pub fn clear(&mut self) {
        self.touch();
        self.v.clear();
    }

    pub fn retain(&mut self, f: impl FnMut(&Item) -> bool) {
        self.touch();
        self.v.retain(f);
    }

    pub fn extend(&mut self, it: impl IntoIterator<Item = Item>) {
        self.touch();
        self.v.extend(it);
    }

    pub fn last_mut(&mut self) -> Option<&mut Item> {
        self.touch();
        self.v.last_mut()
    }

    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, Item> {
        self.touch();
        self.v.iter_mut()
    }

    pub fn get_mut(&mut self, i: usize) -> Option<&mut Item> {
        self.touch();
        self.v.get_mut(i)
    }

    /// The items out, leaving none (the revision changes).
    pub fn take(&mut self) -> Vec<Item> {
        self.touch();
        std::mem::take(&mut self.v)
    }
}

impl Deref for Items {
    type Target = [Item];
    fn deref(&self) -> &[Item] {
        &self.v
    }
}

impl<I: SliceIndex<[Item]>> Index<I> for Items {
    type Output = I::Output;
    fn index(&self, i: I) -> &I::Output {
        &self.v[i]
    }
}

impl<I: SliceIndex<[Item]>> IndexMut<I> for Items {
    fn index_mut(&mut self, i: I) -> &mut I::Output {
        self.touch();
        &mut self.v[i]
    }
}

impl<'a> IntoIterator for &'a Items {
    type Item = &'a Item;
    type IntoIter = std::slice::Iter<'a, Item>;
    fn into_iter(self) -> Self::IntoIter {
        self.v.iter()
    }
}

impl<'a> IntoIterator for &'a mut Items {
    type Item = &'a mut Item;
    type IntoIter = std::slice::IterMut<'a, Item>;
    fn into_iter(self) -> Self::IntoIter {
        self.touch();
        self.v.iter_mut()
    }
}

impl PartialEq for Items {
    fn eq(&self, o: &Self) -> bool {
        self.v == o.v
    }
}

impl PartialEq<Vec<Item>> for Items {
    fn eq(&self, o: &Vec<Item>) -> bool {
        &self.v == o
    }
}

impl IntoIterator for Items {
    type Item = Item;
    type IntoIter = std::vec::IntoIter<Item>;
    fn into_iter(self) -> Self::IntoIter {
        self.v.into_iter()
    }
}

impl Serialize for Items {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.v.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Items {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Vec::<Item>::deserialize(d).map(Self::from)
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
}
