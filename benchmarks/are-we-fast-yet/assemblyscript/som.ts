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

// Ported to AssemblyScript from the JavaScript version of Are We Fast Yet.
//
// AssemblyScript has no closures: a function expression cannot use the
// variables around it. Each method that takes a function therefore has a
// second form, named with `With`, that also takes a context and passes it to
// the function as the first argument. A caller whose function needs outside
// variables puts them in the context.

const INITIAL_SIZE = 10;
const INITIAL_CAPACITY = 16;

/**
 * What JavaScript's version returns as `null`: `null` for a nullable type and
 * zero for a number. A type of objects that is not nullable has no such
 * value, and asking for it is an error.
 */
export function defaultValue<T>(): T {
  if (isReference<T>()) {
    if (isNullable<T>()) {
      return null;
    }
    throw new Error('A type that is not nullable has no default value');
  }
  return <T>0;
}

function copyOf<E>(original: StaticArray<E>, newLength: i32): StaticArray<E> {
  const copy = new StaticArray<E>(newLength);
  for (let i = 0; i < original.length; i += 1) {
    copy[i] = original[i];
  }
  return copy;
}

/** The variables that the function in `Vector.remove` uses. */
class RemoveContext<E> {
  obj: E;
  newArray: StaticArray<E>;
  newLast: i32 = 0;
  found: bool = false;

  constructor(obj: E, newArray: StaticArray<E>) {
    this.obj = obj;
    this.newArray = newArray;
  }
}

export class Vector<E> {
  private storage: StaticArray<E> | null;
  private firstIdx: i32 = 0;
  private lastIdx: i32 = 0;

  constructor(size: i32 = 0) {
    this.storage = size == 0 ? null : new StaticArray<E>(size);
  }

  static with<T>(elem: T): Vector<T> {
    const v = new Vector<T>(1);
    v.append(elem);
    return v;
  }

  at(idx: i32): E {
    const storage = this.storage;
    if (storage === null || idx >= storage.length) {
      return defaultValue<E>();
    }
    return storage[idx];
  }

  atPut(idx: i32, val: E): void {
    let storage = this.storage;
    if (storage === null) {
      storage = new StaticArray<E>(max(idx + 1, INITIAL_SIZE));
      this.storage = storage;
    } else if (idx >= storage.length) {
      let newLength = storage.length;
      while (newLength <= idx) {
        newLength *= 2;
      }
      storage = copyOf<E>(storage, newLength);
      this.storage = storage;
    }
    storage[idx] = val;
    if (this.lastIdx < idx + 1) {
      this.lastIdx = idx + 1;
    }
  }

  append(elem: E): void {
    let storage = this.storage;
    if (storage === null) {
      storage = new StaticArray<E>(INITIAL_SIZE);
      this.storage = storage;
    } else if (this.lastIdx >= storage.length) {
      // Copy storage to comply with rules, but don't extend storage
      const newLength = storage.length * 2;
      storage = copyOf<E>(storage, newLength);
      this.storage = storage;
    }

    storage[this.lastIdx] = elem;
    this.lastIdx += 1;
  }

  isEmpty(): bool {
    return this.lastIdx == this.firstIdx;
  }

  forEach(fn: (elem: E) => void): void {
    for (let i = this.firstIdx; i < this.lastIdx; i += 1) {
      fn(this.storage![i]);
    }
  }

  forEachWith<C>(context: C, fn: (context: C, elem: E) => void): void {
    for (let i = this.firstIdx; i < this.lastIdx; i += 1) {
      fn(context, this.storage![i]);
    }
  }

  hasSome(fn: (elem: E) => bool): bool {
    for (let i = this.firstIdx; i < this.lastIdx; i += 1) {
      if (fn(this.storage![i])) {
        return true;
      }
    }
    return false;
  }

  hasSomeWith<C>(context: C, fn: (context: C, elem: E) => bool): bool {
    for (let i = this.firstIdx; i < this.lastIdx; i += 1) {
      if (fn(context, this.storage![i])) {
        return true;
      }
    }
    return false;
  }

  getOne(fn: (elem: E) => bool): E {
    for (let i = this.firstIdx; i < this.lastIdx; i += 1) {
      const e = this.storage![i];
      if (fn(e)) {
        return e;
      }
    }
    return defaultValue<E>();
  }

  getOneWith<C>(context: C, fn: (context: C, elem: E) => bool): E {
    for (let i = this.firstIdx; i < this.lastIdx; i += 1) {
      const e = this.storage![i];
      if (fn(context, e)) {
        return e;
      }
    }
    return defaultValue<E>();
  }

  removeFirst(): E {
    if (this.isEmpty()) {
      return defaultValue<E>();
    }
    this.firstIdx += 1;
    return this.storage![this.firstIdx - 1];
  }

  remove(obj: E): bool {
    if (this.storage === null || this.isEmpty()) {
      return false;
    }

    const context = new RemoveContext<E>(
      obj,
      new StaticArray<E>(this.capacity()),
    );

    this.forEachWith<RemoveContext<E>>(context, (context, it) => {
      if (it == context.obj) {
        context.found = true;
      } else {
        context.newArray[context.newLast] = it;
        context.newLast += 1;
      }
    });

    this.storage = context.newArray;
    this.lastIdx = context.newLast;
    this.firstIdx = 0;
    return context.found;
  }

  removeAll(): void {
    this.firstIdx = 0;
    this.lastIdx = 0;
    const storage = this.storage;
    if (storage !== null) {
      this.storage = new StaticArray<E>(storage.length);
    }
  }

  size(): i32 {
    return this.lastIdx - this.firstIdx;
  }

  capacity(): i32 {
    const storage = this.storage;
    return storage === null ? 0 : storage.length;
  }

  swap(storage: StaticArray<E>, i: i32, j: i32): void {
    throw new Error('Not Implemented');
  }

  defaultSort(i: i32, j: i32): void {
    throw new Error('Not Implemented');
  }

  sortRange(i: i32, j: i32, compare: (a: E, b: E) => bool): void {
    const storage = this.storage!;

    const n = j + 1 - i;
    if (n <= 1) {
      return;
    }

    let di = storage[i];
    let dj = storage[j];

    if (compare(di, dj)) {
      this.swap(storage, i, j);
      const tt = di;
      di = dj;
      dj = tt;
    }

    if (n > 2) {
      const ij = (i + j) / 2;
      let dij = storage[ij];

      if (!compare(di, dij)) {
        if (!compare(dij, dj)) {
          this.swap(storage, j, ij);
          dij = dj;
        }
      } else {
        this.swap(storage, i, ij);
        dij = di;
      }

      if (n > 3) {
        let k = i;
        let l = j - 1;

        while (true) {
          while (k <= l && compare(dij, storage[l])) {
            l -= 1;
          }

          k += 1;
          while (k <= l && compare(storage[k], dij)) {
            k += 1;
          }

          if (k > l) {
            break;
          }
          this.swap(storage, k, l);
        }

        this.sortRange(i, l, compare);
        this.sortRange(k, j, compare);
      }
    }
  }

  sort(compare: (a: E, b: E) => bool): void {
    if (this.size() > 0) {
      this.sortRange(this.firstIdx, this.lastIdx - 1, compare);
    }
  }
}

/** The variables that the function in `Set.collect` uses. */
class CollectContext<E, T> {
  coll: Vector<T> = new Vector<T>();
  fn: (elem: E) => T;

  constructor(fn: (elem: E) => T) {
    this.fn = fn;
  }
}

export class Set<E> {
  private items: Vector<E>;

  constructor(size: i32 = INITIAL_SIZE) {
    this.items = new Vector<E>(size);
  }

  size(): i32 {
    return this.items.size();
  }

  forEach(fn: (elem: E) => void): void {
    this.items.forEach(fn);
  }

  forEachWith<C>(context: C, fn: (context: C, elem: E) => void): void {
    this.items.forEachWith<C>(context, fn);
  }

  hasSome(fn: (elem: E) => bool): bool {
    return this.items.hasSome(fn);
  }

  hasSomeWith<C>(context: C, fn: (context: C, elem: E) => bool): bool {
    return this.items.hasSomeWith<C>(context, fn);
  }

  getOne(fn: (elem: E) => bool): E {
    return this.items.getOne(fn);
  }

  getOneWith<C>(context: C, fn: (context: C, elem: E) => bool): E {
    return this.items.getOneWith<C>(context, fn);
  }

  add(obj: E): void {
    if (!this.contains(obj)) {
      this.items.append(obj);
    }
  }

  contains(obj: E): bool {
    return this.hasSomeWith<E>(obj, (obj, e) => e == obj);
  }

  removeAll(): void {
    this.items.removeAll();
  }

  collect<T>(fn: (elem: E) => T): Vector<T> {
    const context = new CollectContext<E, T>(fn);
    this.forEachWith<CollectContext<E, T>>(context, (context, e) => {
      context.coll.append(context.fn(e));
    });
    return context.coll;
  }
}

export class IdentitySet<E> extends Set<E> {
  constructor(size: i32 = INITIAL_SIZE) {
    super(size);
  }

  contains(obj: E): bool {
    return this.hasSomeWith<E>(obj, (obj, e) => e === obj);
  }
}

/** What a key of a `Dictionary` has to have. */
export interface CustomHash {
  customHash(): i32;
}

class DictEntry<K, V> {
  hash: i32;
  key: K;
  value: V;
  next: DictEntry<K, V> | null;

  constructor(hash: i32, key: K, value: V, next: DictEntry<K, V> | null) {
    this.hash = hash;
    this.key = key;
    this.value = value;
    this.next = next;
  }

  match(hash: i32, key: K): bool {
    return this.hash == hash && key == this.key;
  }
}

function hashFn<K extends CustomHash>(key: K): i32 {
  const hash = key.customHash();
  return hash ^ (hash >>> 16);
}

export class Dictionary<K extends CustomHash, V> {
  private buckets: StaticArray<DictEntry<K, V> | null>;
  private size_: i32 = 0;

  constructor(size: i32 = INITIAL_CAPACITY) {
    this.buckets = new StaticArray<DictEntry<K, V> | null>(size);
  }

  size(): i32 {
    return this.size_;
  }

  isEmpty(): bool {
    return this.size_ == 0;
  }

  getBucketIdx(hash: i32): i32 {
    return (this.buckets.length - 1) & hash;
  }

  getBucket(hash: i32): DictEntry<K, V> | null {
    return this.buckets[this.getBucketIdx(hash)];
  }

  at(key: K): V {
    const hash_ = hashFn<K>(key);
    let e = this.getBucket(hash_);

    while (e !== null) {
      if (e.match(hash_, key)) {
        return e.value;
      }
      e = e.next;
    }
    return defaultValue<V>();
  }

  containsKey(key: K): bool {
    const hash_ = hashFn<K>(key);
    let e = this.getBucket(hash_);

    while (e !== null) {
      if (e.match(hash_, key)) {
        return true;
      }
      e = e.next;
    }
    return false;
  }

  atPut(key: K, value: V): void {
    const hash_ = hashFn<K>(key);
    const i = this.getBucketIdx(hash_);
    const current = this.buckets[i];

    if (current === null) {
      this.buckets[i] = this.newEntry(key, value, hash_);
      this.size_ += 1;
    } else {
      this.insertBucketEntry(key, value, hash_, current);
    }

    if (this.size_ > this.buckets.length) {
      this.resize();
    }
  }

  newEntry(key: K, value: V, hash: i32): DictEntry<K, V> {
    return new DictEntry<K, V>(hash, key, value, null);
  }

  insertBucketEntry(key: K, value: V, hash: i32, head: DictEntry<K, V>): void {
    let current = head;

    while (true) {
      if (current.match(hash, key)) {
        current.value = value;
        return;
      }
      const next = current.next;
      if (next === null) {
        this.size_ += 1;
        current.next = this.newEntry(key, value, hash);
        return;
      }
      current = next;
    }
  }

  resize(): void {
    const oldStorage = this.buckets;
    this.buckets = new StaticArray<DictEntry<K, V> | null>(
      oldStorage.length * 2,
    );
    this.transferEntries(oldStorage);
  }

  transferEntries(oldStorage: StaticArray<DictEntry<K, V> | null>): void {
    for (let i = 0; i < oldStorage.length; i += 1) {
      const current = oldStorage[i];
      if (current !== null) {
        oldStorage[i] = null;

        if (current.next === null) {
          this.buckets[current.hash & (this.buckets.length - 1)] = current;
        } else {
          this.splitBucket(oldStorage, i, current);
        }
      }
    }
  }

  splitBucket(
    oldStorage: StaticArray<DictEntry<K, V> | null>,
    i: i32,
    head: DictEntry<K, V>,
  ): void {
    let loHead: DictEntry<K, V> | null = null;
    let loTail: DictEntry<K, V> | null = null;
    let hiHead: DictEntry<K, V> | null = null;
    let hiTail: DictEntry<K, V> | null = null;
    let current: DictEntry<K, V> | null = head;

    while (current !== null) {
      if ((current.hash & oldStorage.length) == 0) {
        if (loTail === null) {
          loHead = current;
        } else {
          loTail.next = current;
        }
        loTail = current;
      } else {
        if (hiTail === null) {
          hiHead = current;
        } else {
          hiTail.next = current;
        }
        hiTail = current;
      }
      current = current.next;
    }

    if (loTail !== null) {
      loTail.next = null;
      this.buckets[i] = loHead;
    }
    if (hiTail !== null) {
      hiTail.next = null;
      this.buckets[i + oldStorage.length] = hiHead;
    }
  }

  removeAll(): void {
    this.buckets = new StaticArray<DictEntry<K, V> | null>(this.buckets.length);
    this.size_ = 0;
  }

  getKeys(): Vector<K> {
    const keys = new Vector<K>(this.size_);
    for (let i = 0; i < this.buckets.length; i += 1) {
      let current = this.buckets[i];
      while (current !== null) {
        keys.append(current.key);
        current = current.next;
      }
    }
    return keys;
  }

  getValues(): Vector<V> {
    const values = new Vector<V>(this.size_);
    for (let i = 0; i < this.buckets.length; i += 1) {
      let current = this.buckets[i];
      while (current !== null) {
        values.append(current.value);
        current = current.next;
      }
    }
    return values;
  }
}

class DictIdEntry<K, V> extends DictEntry<K, V> {
  match(hash: i32, key: K): bool {
    return this.hash == hash && this.key === key;
  }
}

export class IdentityDictionary<K extends CustomHash, V> extends Dictionary<
  K,
  V
> {
  constructor(size: i32 = INITIAL_CAPACITY) {
    super(size);
  }

  newEntry(key: K, value: V, hash: i32): DictEntry<K, V> {
    return new DictIdEntry<K, V>(hash, key, value, null);
  }
}

export class Random {
  private seed: i32 = 74755;

  next(): i32 {
    this.seed = (this.seed * 1309 + 13849) & 65535;
    return this.seed;
  }
}
