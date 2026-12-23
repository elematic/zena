// Ported from the JavaScript version of the Are We Fast Yet benchmarks.
//
// This code is derived from the SOM benchmarks, see AUTHORS.md file.
//
// Copyright (c) 2015-2016 Stefan Marr <git@stefan-marr.de>
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the 'Software'), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED 'AS IS', WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
// THE SOFTWARE.

//! The collections and the random number generator that the benchmarks
//! share. The benchmarks use these in place of the standard library's, so
//! that every language runs the same algorithms.
//!
//! A slot that the other versions leave `null` is an `Option` here, and the
//! methods that return `null` there return `None`.

use std::cmp::Ordering;
use std::rc::Rc;

const INITIAL_SIZE: usize = 10;
const INITIAL_CAPACITY: usize = 16;

/// A growable array with a first and a last index. `storage` is as long as
/// the vector's capacity; a vector made with no size has no storage yet.
pub struct Vector<E> {
    storage: Vec<Option<E>>,
    first_idx: usize,
    last_idx: usize,
}

fn empty_slots<E>(size: usize) -> Vec<Option<E>> {
    let mut slots = Vec::with_capacity(size);
    slots.resize_with(size, || None);
    slots
}

impl<E> Vector<E> {
    pub fn new() -> Vector<E> {
        Vector::with_size(0)
    }

    pub fn with_size(size: usize) -> Vector<E> {
        Vector {
            storage: empty_slots(size),
            first_idx: 0,
            last_idx: 0,
        }
    }

    pub fn with(elem: E) -> Vector<E> {
        let mut v = Vector::with_size(1);
        v.append(elem);
        v
    }

    pub fn at(&self, idx: usize) -> Option<&E> {
        self.storage.get(idx).and_then(Option::as_ref)
    }

    pub fn at_mut(&mut self, idx: usize) -> Option<&mut E> {
        self.storage.get_mut(idx).and_then(Option::as_mut)
    }

    pub fn at_put(&mut self, idx: usize, val: E) {
        if self.storage.is_empty() {
            self.storage = empty_slots(usize::max(idx + 1, INITIAL_SIZE));
        } else if idx >= self.storage.len() {
            let mut new_length = self.storage.len();
            while new_length <= idx {
                new_length *= 2;
            }
            self.storage.resize_with(new_length, || None);
        }
        self.storage[idx] = Some(val);
        if self.last_idx < idx + 1 {
            self.last_idx = idx + 1;
        }
    }

    pub fn append(&mut self, elem: E) {
        if self.storage.is_empty() {
            self.storage = empty_slots(INITIAL_SIZE);
        } else if self.last_idx >= self.storage.len() {
            // Need to expand capacity first
            let new_length = self.storage.len() * 2;
            self.storage.resize_with(new_length, || None);
        }

        self.storage[self.last_idx] = Some(elem);
        self.last_idx += 1;
    }

    pub fn is_empty(&self) -> bool {
        self.last_idx == self.first_idx
    }

    /// The elements, for a `for` loop. A slot between the first and the
    /// last index that was never written is skipped.
    pub fn iter(&self) -> impl Iterator<Item = &E> {
        self.storage[self.first_idx..self.last_idx].iter().flatten()
    }

    pub fn for_each(&self, mut f: impl FnMut(&E)) {
        for elem in self.iter() {
            f(elem);
        }
    }

    pub fn has_some(&self, mut f: impl FnMut(&E) -> bool) -> bool {
        for elem in self.iter() {
            if f(elem) {
                return true;
            }
        }
        false
    }

    pub fn get_one(&self, mut f: impl FnMut(&E) -> bool) -> Option<&E> {
        for elem in self.iter() {
            if f(elem) {
                return Some(elem);
            }
        }
        None
    }

    pub fn remove_first(&mut self) -> Option<E> {
        if self.is_empty() {
            return None;
        }
        self.first_idx += 1;
        self.storage[self.first_idx - 1].take()
    }

    pub fn remove_all(&mut self) {
        self.first_idx = 0;
        self.last_idx = 0;
        if !self.storage.is_empty() {
            self.storage = empty_slots(self.storage.len());
        }
    }

    pub fn size(&self) -> usize {
        self.last_idx - self.first_idx
    }

    pub fn capacity(&self) -> usize {
        self.storage.len()
    }

    pub fn sort(&mut self, c: impl Fn(&E, &E) -> Ordering) {
        if self.size() > 0 {
            self.sort_range(self.first_idx as isize, self.last_idx as isize - 1, &c);
        }
    }

    fn element(&self, idx: isize) -> &E {
        self.storage[idx as usize]
            .as_ref()
            .expect("a slot in the sorted range is empty")
    }

    fn sort_range(&self, i: isize, j: isize, c: &impl Fn(&E, &E) -> Ordering) {
        let n = j + 1 - i;
        if n <= 1 {
            return;
        }

        let mut di = self.element(i);
        let mut dj = self.element(j);

        if c(di, dj) == Ordering::Greater {
            self.swap(i, j);
            std::mem::swap(&mut di, &mut dj);
        }

        if n > 2 {
            let ij = (i + j) / 2;
            let mut dij = self.element(ij);

            if c(di, dij) != Ordering::Greater {
                if c(dij, dj) == Ordering::Greater {
                    self.swap(j, ij);
                    dij = dj;
                }
            } else {
                self.swap(i, ij);
                dij = di;
            }

            if n > 3 {
                let mut k = i;
                let mut l = j - 1;

                loop {
                    while k <= l && c(dij, self.element(l)) != Ordering::Greater {
                        l -= 1;
                    }

                    k += 1;
                    while k <= l && c(self.element(k), dij) != Ordering::Greater {
                        k += 1;
                    }

                    if k > l {
                        break;
                    }
                    self.swap(k, l);
                }

                self.sort_range(i, l, c);
                self.sort_range(k, j, c);
            }
        }
    }

    /// Not written, as in the other versions: no benchmark sorts a vector
    /// that is out of order.
    fn swap(&self, _i: isize, _j: isize) {
        unimplemented!("Vector::swap");
    }
}

impl<E: PartialEq> Vector<E> {
    pub fn remove(&mut self, obj: &E) -> bool {
        if self.storage.is_empty() || self.is_empty() {
            return false;
        }

        let mut new_array = empty_slots(self.capacity());
        let mut new_last = 0;
        let mut found = false;

        for slot in &mut self.storage[self.first_idx..self.last_idx] {
            if let Some(it) = slot.take() {
                if it == *obj {
                    found = true;
                } else {
                    new_array[new_last] = Some(it);
                    new_last += 1;
                }
            }
        }

        self.storage = new_array;
        self.last_idx = new_last;
        self.first_idx = 0;
        found
    }
}

/// A set that compares its elements with `==`.
pub struct Set<E> {
    items: Vector<E>,
}

impl<E: PartialEq> Set<E> {
    pub fn new() -> Set<E> {
        Set::with_size(INITIAL_SIZE)
    }

    pub fn with_size(size: usize) -> Set<E> {
        Set {
            items: Vector::with_size(size),
        }
    }

    pub fn size(&self) -> usize {
        self.items.size()
    }

    pub fn iter(&self) -> impl Iterator<Item = &E> {
        self.items.iter()
    }

    pub fn for_each(&self, f: impl FnMut(&E)) {
        self.items.for_each(f);
    }

    pub fn has_some(&self, f: impl FnMut(&E) -> bool) -> bool {
        self.items.has_some(f)
    }

    pub fn get_one(&self, f: impl FnMut(&E) -> bool) -> Option<&E> {
        self.items.get_one(f)
    }

    pub fn add(&mut self, obj: E) {
        if !self.contains(&obj) {
            self.items.append(obj);
        }
    }

    pub fn contains(&self, obj: &E) -> bool {
        self.has_some(|e| e == obj)
    }

    pub fn remove_all(&mut self) {
        self.items.remove_all();
    }

    pub fn collect<T>(&self, mut f: impl FnMut(&E) -> T) -> Vector<T> {
        let mut coll = Vector::new();
        self.for_each(|e| coll.append(f(e)));
        coll
    }
}

/// A shared object compared by identity: two are equal when they are the
/// same allocation. It is what an object reference is in the other
/// versions, where `==` on two references compares identity.
pub struct Identity<T>(pub Rc<T>);

impl<T> Clone for Identity<T> {
    fn clone(&self) -> Identity<T> {
        Identity(Rc::clone(&self.0))
    }
}

impl<T> PartialEq for Identity<T> {
    fn eq(&self, other: &Identity<T>) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl<T: CustomHash> CustomHash for Identity<T> {
    fn custom_hash(&self) -> i32 {
        self.0.custom_hash()
    }
}

/// A set of shared objects that compares them by identity.
pub struct IdentitySet<E> {
    items: Set<Identity<E>>,
}

impl<E> IdentitySet<E> {
    pub fn new() -> IdentitySet<E> {
        IdentitySet {
            items: Set::with_size(INITIAL_SIZE),
        }
    }

    pub fn size(&self) -> usize {
        self.items.size()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Rc<E>> {
        self.items.iter().map(|e| &e.0)
    }

    pub fn for_each(&self, mut f: impl FnMut(&Rc<E>)) {
        self.items.for_each(|e| f(&e.0));
    }

    pub fn add(&mut self, obj: &Rc<E>) {
        self.items.add(Identity(Rc::clone(obj)));
    }

    pub fn contains(&self, obj: &Rc<E>) -> bool {
        self.items.has_some(|e| Rc::ptr_eq(&e.0, obj))
    }

    pub fn remove_all(&mut self) {
        self.items.remove_all();
    }
}

/// The hash a `Dictionary` key supplies.
pub trait CustomHash {
    fn custom_hash(&self) -> i32;
}

struct Entry<K, V> {
    hash: i32,
    key: K,
    value: V,
    next: Option<Box<Entry<K, V>>>,
}

impl<K: PartialEq, V> Entry<K, V> {
    fn matches(&self, hash: i32, key: &K) -> bool {
        self.hash == hash && *key == self.key
    }
}

fn hash<K: CustomHash + ?Sized>(key: &K) -> i32 {
    let hash = key.custom_hash();
    hash ^ ((hash as u32) >> 16) as i32
}

/// A hash table with chained buckets that compares its keys with `==`.
pub struct Dictionary<K, V> {
    buckets: Vec<Option<Box<Entry<K, V>>>>,
    size: usize,
}

impl<K: CustomHash + PartialEq, V> Dictionary<K, V> {
    pub fn new() -> Dictionary<K, V> {
        Dictionary::with_size(INITIAL_CAPACITY)
    }

    pub fn with_size(size: usize) -> Dictionary<K, V> {
        Dictionary {
            buckets: empty_slots(size),
            size: 0,
        }
    }

    pub fn size(&self) -> usize {
        self.size
    }

    pub fn is_empty(&self) -> bool {
        self.size == 0
    }

    fn bucket_idx(&self, hash: i32) -> usize {
        (self.buckets.len() - 1) & hash as usize
    }

    /// The entry with this hash whose key `is_key` accepts.
    fn find(&self, hash: i32, is_key: impl Fn(&K) -> bool) -> Option<&Entry<K, V>> {
        let mut e = self.buckets[self.bucket_idx(hash)].as_deref();

        while let Some(entry) = e {
            if entry.hash == hash && is_key(&entry.key) {
                return Some(entry);
            }
            e = entry.next.as_deref();
        }
        None
    }

    fn entry(&self, key: &K) -> Option<&Entry<K, V>> {
        self.find(hash(key), |found| found == key)
    }

    pub fn at(&self, key: &K) -> Option<&V> {
        self.entry(key).map(|entry| &entry.value)
    }

    pub fn contains_key(&self, key: &K) -> bool {
        self.entry(key).is_some()
    }

    pub fn at_put(&mut self, key: K, value: V) {
        let hash = hash(&key);
        let i = self.bucket_idx(hash);

        match &mut self.buckets[i] {
            None => {
                self.buckets[i] = Some(Self::new_entry(key, value, hash));
                self.size += 1;
            }
            Some(current) => {
                if Self::insert_bucket_entry(key, value, hash, current) {
                    self.size += 1;
                }
            }
        }

        if self.size > self.buckets.len() {
            self.resize();
        }
    }

    fn new_entry(key: K, value: V, hash: i32) -> Box<Entry<K, V>> {
        Box::new(Entry {
            hash,
            key,
            value,
            next: None,
        })
    }

    /// Sets the value of `key` in the chain that starts at `head`, and
    /// returns whether that added an entry.
    fn insert_bucket_entry(key: K, value: V, hash: i32, head: &mut Box<Entry<K, V>>) -> bool {
        let mut current = head;

        loop {
            if current.matches(hash, &key) {
                current.value = value;
                return false;
            }
            if current.next.is_none() {
                current.next = Some(Self::new_entry(key, value, hash));
                return true;
            }
            current = current
                .next
                .as_mut()
                .expect("the next entry was just checked");
        }
    }

    fn resize(&mut self) {
        let new_buckets = empty_slots(self.buckets.len() * 2);
        let old_storage = std::mem::replace(&mut self.buckets, new_buckets);
        self.transfer_entries(old_storage);
    }

    fn transfer_entries(&mut self, mut old_storage: Vec<Option<Box<Entry<K, V>>>>) {
        for i in 0..old_storage.len() {
            if let Some(current) = old_storage[i].take() {
                if current.next.is_none() {
                    let idx = current.hash as usize & (self.buckets.len() - 1);
                    self.buckets[idx] = Some(current);
                } else {
                    self.split_bucket(old_storage.len(), i, current);
                }
            }
        }
    }

    fn split_bucket(&mut self, old_length: usize, i: usize, head: Box<Entry<K, V>>) {
        let mut lo_head = None;
        let mut lo_tail = &mut lo_head;
        let mut hi_head = None;
        let mut hi_tail = &mut hi_head;
        let mut current = Some(head);

        while let Some(mut entry) = current {
            current = entry.next.take();
            if entry.hash as usize & old_length == 0 {
                lo_tail = &mut lo_tail.insert(entry).next;
            } else {
                hi_tail = &mut hi_tail.insert(entry).next;
            }
        }

        if lo_head.is_some() {
            self.buckets[i] = lo_head;
        }
        if hi_head.is_some() {
            self.buckets[i + old_length] = hi_head;
        }
    }

    pub fn remove_all(&mut self) {
        self.buckets = empty_slots(self.buckets.len());
        self.size = 0;
    }

    fn entries(&self) -> impl Iterator<Item = &Entry<K, V>> {
        self.buckets.iter().flat_map(|bucket| {
            std::iter::successors(bucket.as_deref(), |entry| entry.next.as_deref())
        })
    }

    pub fn get_keys(&self) -> Vector<K>
    where
        K: Clone,
    {
        let mut keys = Vector::with_size(self.size);
        for entry in self.entries() {
            keys.append(entry.key.clone());
        }
        keys
    }

    pub fn get_values(&self) -> Vector<V>
    where
        V: Clone,
    {
        let mut values = Vector::with_size(self.size);
        for entry in self.entries() {
            values.append(entry.value.clone());
        }
        values
    }
}

/// A `Dictionary` whose keys are shared objects, compared by identity.
pub struct IdentityDictionary<K, V> {
    entries: Dictionary<Identity<K>, V>,
}

impl<K: CustomHash, V> IdentityDictionary<K, V> {
    pub fn new() -> IdentityDictionary<K, V> {
        IdentityDictionary {
            entries: Dictionary::with_size(INITIAL_CAPACITY),
        }
    }

    pub fn size(&self) -> usize {
        self.entries.size()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn entry(&self, key: &Rc<K>) -> Option<&Entry<Identity<K>, V>> {
        self.entries
            .find(hash(&**key), |found| Rc::ptr_eq(&found.0, key))
    }

    pub fn at(&self, key: &Rc<K>) -> Option<&V> {
        self.entry(key).map(|entry| &entry.value)
    }

    pub fn contains_key(&self, key: &Rc<K>) -> bool {
        self.entry(key).is_some()
    }

    pub fn at_put(&mut self, key: &Rc<K>, value: V) {
        self.entries.at_put(Identity(Rc::clone(key)), value);
    }

    pub fn remove_all(&mut self) {
        self.entries.remove_all();
    }

    pub fn get_keys(&self) -> Vector<Rc<K>> {
        let mut keys = Vector::with_size(self.entries.size());
        for entry in self.entries.entries() {
            keys.append(Rc::clone(&entry.key.0));
        }
        keys
    }

    pub fn get_values(&self) -> Vector<V>
    where
        V: Clone,
    {
        self.entries.get_values()
    }
}

pub struct Random {
    seed: i32,
}

impl Random {
    pub fn new() -> Random {
        Random { seed: 74755 }
    }

    pub fn next(&mut self) -> i32 {
        self.seed = (self.seed * 1309 + 13849) & 65535;
        self.seed
    }
}
