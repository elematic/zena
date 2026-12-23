// Ported from the JavaScript version of the Are We Fast Yet benchmarks.
//
// Copyright (c) 2001-2010, Purdue University. All rights reserved.
// Copyright (C) 2015 Apple Inc. All rights reserved.
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions are met:
//  * Redistributions of source code must retain the above copyright
//    notice, this list of conditions and the following disclaimer.
//  * Redistributions in binary form must reproduce the above copyright
//    notice, this list of conditions and the following disclaimer in the
//    documentation and/or other materials provided with the distribution.
//  * Neither the name of the Purdue University nor the
//    names of its contributors may be used to endorse or promote products
//    derived from this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
// ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
// WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER BE LIABLE FOR ANY
// DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
// (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
// LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND
// ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
// (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
// SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

//! Vectors and call signs are values here, copied where the other versions
//! share an object. A motion is one object in the frame's list, and the
//! voxel map holds references to it.
//!
//! The red-black tree's nodes point to their parents and children, so the
//! tree holds them by raw pointer, as the standard library's own linked
//! structures do. It allocates each node when it is inserted and frees it
//! when it is removed or the tree is dropped.

use std::cmp::Ordering;

use crate::benchmark::Benchmark;
use crate::host;
use crate::som::Vector;

/// The order a `RedBlackTree` keeps its keys in.
trait Comparable {
    fn compare_to(&self, other: &Self) -> Ordering;
}

#[derive(Clone, Copy)]
struct Vector2D {
    x: f64,
    y: f64,
}

impl Vector2D {
    fn new(x: f64, y: f64) -> Vector2D {
        Vector2D { x, y }
    }

    fn plus(self, other: Vector2D) -> Vector2D {
        Vector2D::new(self.x + other.x, self.y + other.y)
    }

    fn minus(self, other: Vector2D) -> Vector2D {
        Vector2D::new(self.x - other.x, self.y - other.y)
    }

    fn compare_numbers(a: f64, b: f64) -> Ordering {
        if a == b {
            return Ordering::Equal;
        }
        if a < b {
            return Ordering::Less;
        }
        if a > b {
            return Ordering::Greater;
        }

        // We say that NaN is smaller than non-NaN.
        if !a.is_nan() {
            return Ordering::Greater;
        }
        Ordering::Less
    }
}

impl Comparable for Vector2D {
    fn compare_to(&self, other: &Vector2D) -> Ordering {
        let result = Vector2D::compare_numbers(self.x, other.x);
        if result != Ordering::Equal {
            return result;
        }
        Vector2D::compare_numbers(self.y, other.y)
    }
}

#[derive(Clone, Copy)]
struct Vector3D {
    x: f64,
    y: f64,
    z: f64,
}

impl Vector3D {
    fn new(x: f64, y: f64, z: f64) -> Vector3D {
        Vector3D { x, y, z }
    }

    fn plus(self, other: Vector3D) -> Vector3D {
        Vector3D::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }

    fn minus(self, other: Vector3D) -> Vector3D {
        Vector3D::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }

    fn dot(self, other: Vector3D) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    fn squared_magnitude(self) -> f64 {
        self.dot(self)
    }

    fn magnitude(self) -> f64 {
        self.squared_magnitude().sqrt()
    }

    fn times(self, amount: f64) -> Vector3D {
        Vector3D::new(self.x * amount, self.y * amount, self.z * amount)
    }
}

/// What `RedBlackTree::for_each` passes for each node. The value can be
/// changed, or taken out of a tree that is about to be dropped.
struct Entry<'a, K, V> {
    key: &'a K,
    value: &'a mut V,
}

enum InsertResult<K, V> {
    /// The key was not in the tree, and this is its new node.
    NewEntry(Link<K, V>),
    /// The key was in the tree, and this is the value it had.
    OldValue(V),
}

#[derive(Clone, Copy, PartialEq)]
enum Color {
    Red,
    Black,
}

struct Node<K, V> {
    key: K,
    value: V,
    left: Link<K, V>,
    right: Link<K, V>,
    parent: Link<K, V>,
    color: Color,
}

/// A pointer to a node of a tree, or null. A link that is not null points
/// to a node the tree has allocated and not yet freed. Every method but
/// `is_null` requires a link that is not null.
struct Link<K, V>(*mut Node<K, V>);

impl<K, V> Clone for Link<K, V> {
    fn clone(&self) -> Link<K, V> {
        *self
    }
}

impl<K, V> Copy for Link<K, V> {}

impl<K, V> PartialEq for Link<K, V> {
    fn eq(&self, other: &Link<K, V>) -> bool {
        self.0 == other.0
    }
}

impl<K, V> Link<K, V> {
    const NULL: Link<K, V> = Link(std::ptr::null_mut());

    fn new(key: K, value: V) -> Link<K, V> {
        Link(Box::into_raw(Box::new(Node {
            key,
            value,
            left: Link::NULL,
            right: Link::NULL,
            parent: Link::NULL,
            color: Color::Red,
        })))
    }

    fn is_null(self) -> bool {
        self.0.is_null()
    }

    unsafe fn key<'a>(self) -> &'a K {
        &(*self.0).key
    }

    unsafe fn value<'a>(self) -> &'a mut V {
        &mut (*self.0).value
    }

    unsafe fn left(self) -> Link<K, V> {
        (*self.0).left
    }

    unsafe fn right(self) -> Link<K, V> {
        (*self.0).right
    }

    unsafe fn parent(self) -> Link<K, V> {
        (*self.0).parent
    }

    unsafe fn color(self) -> Color {
        (*self.0).color
    }

    unsafe fn set_left(self, left: Link<K, V>) {
        (*self.0).left = left;
    }

    unsafe fn set_right(self, right: Link<K, V>) {
        (*self.0).right = right;
    }

    unsafe fn set_parent(self, parent: Link<K, V>) {
        (*self.0).parent = parent;
    }

    unsafe fn set_color(self, color: Color) {
        (*self.0).color = color;
    }

    /// Whether the link is null or its node is black.
    unsafe fn is_black(self) -> bool {
        self.is_null() || self.color() == Color::Black
    }

    unsafe fn tree_minimum(self) -> Link<K, V> {
        let mut current = self;
        while !current.left().is_null() {
            current = current.left();
        }
        current
    }

    unsafe fn successor(self) -> Link<K, V> {
        let mut x = self;
        if !x.right().is_null() {
            return x.right().tree_minimum();
        }

        let mut y = x.parent();
        while !y.is_null() && x == y.right() {
            x = y;
            y = y.parent();
        }
        y
    }

    /// Frees the node and the nodes below it.
    unsafe fn free(self) {
        if self.is_null() {
            return;
        }
        self.left().free();
        self.right().free();
        drop(Box::from_raw(self.0));
    }
}

struct RedBlackTree<K, V> {
    root: Link<K, V>,
}

impl<K: Comparable, V> RedBlackTree<K, V> {
    fn new() -> RedBlackTree<K, V> {
        RedBlackTree { root: Link::NULL }
    }

    /// Sets the value of `key`, and returns the value it had.
    fn put(&mut self, key: K, value: V) -> Option<V> {
        let mut x = match self.tree_insert(key, value) {
            InsertResult::OldValue(old_value) => return Some(old_value),
            InsertResult::NewEntry(new_node) => new_node,
        };

        // SAFETY: `x` is a node of the tree. A red node is not the root, so
        // it has a parent; a red parent is not the root either, so `x` then
        // has a grandparent.
        unsafe {
            while x != self.root && x.parent().color() == Color::Red {
                if x.parent() == x.parent().parent().left() {
                    let y = x.parent().parent().right();
                    if !y.is_null() && y.color() == Color::Red {
                        // Case 1
                        x.parent().set_color(Color::Black);
                        y.set_color(Color::Black);
                        x.parent().parent().set_color(Color::Red);
                        x = x.parent().parent();
                    } else {
                        if x == x.parent().right() {
                            // Case 2
                            x = x.parent();
                            self.left_rotate(x);
                        }
                        // Case 3
                        x.parent().set_color(Color::Black);
                        x.parent().parent().set_color(Color::Red);
                        self.right_rotate(x.parent().parent());
                    }
                } else {
                    // Same as "then" clause with "right" and "left" exchanged.
                    let y = x.parent().parent().left();
                    if !y.is_null() && y.color() == Color::Red {
                        // Case 1
                        x.parent().set_color(Color::Black);
                        y.set_color(Color::Black);
                        x.parent().parent().set_color(Color::Red);
                        x = x.parent().parent();
                    } else {
                        if x == x.parent().left() {
                            // Case 2
                            x = x.parent();
                            self.right_rotate(x);
                        }
                        // Case 3
                        x.parent().set_color(Color::Black);
                        x.parent().parent().set_color(Color::Red);
                        self.left_rotate(x.parent().parent());
                    }
                }
            }

            self.root.set_color(Color::Black);
        }
        None
    }

    /// Takes `key` out of the tree, and returns the value it had.
    fn remove(&mut self, key: &K) -> Option<V> {
        let z = self.find_node(key);
        if z.is_null() {
            return None;
        }

        // SAFETY: `z` is a node of the tree, and so is every link followed
        // from it that is checked for null first. `z` is unlinked before it
        // is freed.
        unsafe {
            // Y is the node to be unlinked from the tree.
            let y = if z.left().is_null() || z.right().is_null() {
                z
            } else {
                z.successor()
            };

            // Y is guaranteed to be non-null at this point.
            let x = if !y.left().is_null() {
                y.left()
            } else {
                y.right()
            };

            // X is the child of y which might potentially replace y in the tree. X might be null at
            // this point.
            let x_parent = y.parent();
            if !x.is_null() {
                x.set_parent(x_parent);
            }
            if y.parent().is_null() {
                self.root = x;
            } else if y == y.parent().left() {
                y.parent().set_left(x);
            } else {
                y.parent().set_right(x);
            }

            if y != z {
                if y.color() == Color::Black {
                    self.remove_fixup(x, x_parent);
                }

                y.set_parent(z.parent());
                y.set_color(z.color());
                y.set_left(z.left());
                y.set_right(z.right());

                if !z.left().is_null() {
                    z.left().set_parent(y);
                }
                if !z.right().is_null() {
                    z.right().set_parent(y);
                }
                if !z.parent().is_null() {
                    if z.parent().left() == z {
                        z.parent().set_left(y);
                    } else {
                        z.parent().set_right(y);
                    }
                } else {
                    self.root = y;
                }
            } else if y.color() == Color::Black {
                self.remove_fixup(x, x_parent);
            }

            Some(Box::from_raw(z.0).value)
        }
    }

    fn get(&self, key: &K) -> Option<&V> {
        let node = self.find_node(key);
        if node.is_null() {
            return None;
        }
        // SAFETY: the node stays in the tree while the tree is borrowed.
        Some(unsafe { node.value() })
    }

    fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        let node = self.find_node(key);
        if node.is_null() {
            return None;
        }
        // SAFETY: the node stays in the tree while the tree is borrowed,
        // and nothing else refers to its value during that borrow.
        Some(unsafe { node.value() })
    }

    /// Calls `callback` for each key in order.
    fn for_each(&mut self, mut callback: impl FnMut(Entry<K, V>)) {
        if self.root.is_null() {
            return;
        }
        // SAFETY: the callback cannot reach the tree, so the nodes stay
        // where they are during the walk.
        unsafe {
            let mut current = self.root.tree_minimum();
            while !current.is_null() {
                callback(Entry {
                    key: current.key(),
                    value: current.value(),
                });
                current = current.successor();
            }
        }
    }

    fn find_node(&self, key: &K) -> Link<K, V> {
        let mut current = self.root;
        // SAFETY: the walk starts at the root and stops at a null link.
        unsafe {
            while !current.is_null() {
                match key.compare_to(current.key()) {
                    Ordering::Equal => return current,
                    Ordering::Less => current = current.left(),
                    Ordering::Greater => current = current.right(),
                }
            }
        }
        Link::NULL
    }

    fn tree_insert(&mut self, key: K, value: V) -> InsertResult<K, V> {
        let mut y = Link::NULL;
        let mut x = self.root;
        // SAFETY: the walk starts at the root and stops at a null link.
        unsafe {
            while !x.is_null() {
                y = x;
                match key.compare_to(x.key()) {
                    Ordering::Less => x = x.left(),
                    Ordering::Greater => x = x.right(),
                    Ordering::Equal => {
                        let old_value = std::mem::replace(x.value(), value);
                        return InsertResult::OldValue(old_value);
                    }
                }
            }

            let z = Link::new(key, value);
            z.set_parent(y);
            if y.is_null() {
                self.root = z;
            } else if z.key().compare_to(y.key()) == Ordering::Less {
                y.set_left(z);
            } else {
                y.set_right(z);
            }
            InsertResult::NewEntry(z)
        }
    }

    /// `x` is a node of the tree with a right child.
    unsafe fn left_rotate(&mut self, x: Link<K, V>) -> Link<K, V> {
        let y = x.right();

        // Turn y's left subtree into x's right subtree.
        x.set_right(y.left());
        if !y.left().is_null() {
            y.left().set_parent(x);
        }

        // Link x's parent to y.
        y.set_parent(x.parent());
        if x.parent().is_null() {
            self.root = y;
        } else if x == x.parent().left() {
            x.parent().set_left(y);
        } else {
            x.parent().set_right(y);
        }

        // Put x on y's left.
        y.set_left(x);
        x.set_parent(y);

        y
    }

    /// `y` is a node of the tree with a left child.
    unsafe fn right_rotate(&mut self, y: Link<K, V>) -> Link<K, V> {
        let x = y.left();

        // Turn x's right subtree into y's left subtree.
        y.set_left(x.right());
        if !x.right().is_null() {
            x.right().set_parent(y);
        }

        // Link y's parent to x;
        x.set_parent(y.parent());
        if y.parent().is_null() {
            self.root = x;
        } else if y == y.parent().left() {
            y.parent().set_left(x);
        } else {
            y.parent().set_right(x);
        }

        x.set_right(y);
        y.set_parent(x);

        x
    }

    /// `x` is the node that replaced a black node that was unlinked, or
    /// null, and `x_parent` is the parent it has or would have.
    unsafe fn remove_fixup(&mut self, mut x: Link<K, V>, mut x_parent: Link<K, V>) {
        while x != self.root && x.is_black() {
            if x == x_parent.left() {
                // Note: the text points out that w cannot be null. The reason is not obvious from
                // simply looking at the code; it comes about from the properties of the red-black
                // tree.
                let mut w = x_parent.right();
                if w.color() == Color::Red {
                    // Case 1
                    w.set_color(Color::Black);
                    x_parent.set_color(Color::Red);
                    self.left_rotate(x_parent);
                    w = x_parent.right();
                }
                if w.left().is_black() && w.right().is_black() {
                    // Case 2
                    w.set_color(Color::Red);
                    x = x_parent;
                    x_parent = x.parent();
                } else {
                    if w.right().is_black() {
                        // Case 3
                        w.left().set_color(Color::Black);
                        w.set_color(Color::Red);
                        self.right_rotate(w);
                        w = x_parent.right();
                    }
                    // Case 4
                    w.set_color(x_parent.color());
                    x_parent.set_color(Color::Black);
                    if !w.right().is_null() {
                        w.right().set_color(Color::Black);
                    }
                    self.left_rotate(x_parent);
                    x = self.root;
                    x_parent = x.parent();
                }
            } else {
                // Same as "then" clause with "right" and "left" exchanged.
                let mut w = x_parent.left();
                if w.color() == Color::Red {
                    // Case 1
                    w.set_color(Color::Black);
                    x_parent.set_color(Color::Red);
                    self.right_rotate(x_parent);
                    w = x_parent.left();
                }
                if w.right().is_black() && w.left().is_black() {
                    // Case 2
                    w.set_color(Color::Red);
                    x = x_parent;
                    x_parent = x.parent();
                } else {
                    if w.left().is_black() {
                        // Case 3
                        w.right().set_color(Color::Black);
                        w.set_color(Color::Red);
                        self.left_rotate(w);
                        w = x_parent.left();
                    }
                    // Case 4
                    w.set_color(x_parent.color());
                    x_parent.set_color(Color::Black);
                    if !w.left().is_null() {
                        w.left().set_color(Color::Black);
                    }
                    self.right_rotate(x_parent);
                    x = self.root;
                    x_parent = x.parent();
                }
            }
        }
        if !x.is_null() {
            x.set_color(Color::Black);
        }
    }
}

impl<K, V> Drop for RedBlackTree<K, V> {
    fn drop(&mut self) {
        // SAFETY: nothing refers to the nodes once the tree is dropped.
        unsafe { self.root.free() }
    }
}

#[derive(Clone, Copy)]
struct CallSign {
    value: i32,
}

impl Comparable for CallSign {
    fn compare_to(&self, other: &CallSign) -> Ordering {
        if self.value == other.value {
            Ordering::Equal
        } else if self.value < other.value {
            Ordering::Less
        } else {
            Ordering::Greater
        }
    }
}

struct Collision {
    aircraft_a: CallSign,
    aircraft_b: CallSign,
    position: Vector3D,
}

const MIN_X: f64 = 0.0;
const MIN_Y: f64 = 0.0;
const MAX_X: f64 = 1000.0;
const MAX_Y: f64 = 1000.0;
const MIN_Z: f64 = 0.0;
const MAX_Z: f64 = 10.0;
const PROXIMITY_RADIUS: f64 = 1.0;
const GOOD_VOXEL_SIZE: f64 = PROXIMITY_RADIUS * 2.0;

fn is_in_voxel(voxel: Vector2D, motion: &Motion) -> bool {
    if voxel.x > MAX_X || voxel.x < MIN_X || voxel.y > MAX_Y || voxel.y < MIN_Y {
        return false;
    }

    let init = motion.pos_one;
    let fin = motion.pos_two;

    let v_s = GOOD_VOXEL_SIZE;
    let r = PROXIMITY_RADIUS / 2.0;

    let v_x = voxel.x;
    let x0 = init.x;
    let xv = fin.x - init.x;

    let v_y = voxel.y;
    let y0 = init.y;
    let yv = fin.y - init.y;

    let mut low_x = (v_x - r - x0) / xv;
    let mut high_x = (v_x + v_s + r - x0) / xv;

    if xv < 0.0 {
        std::mem::swap(&mut low_x, &mut high_x);
    }

    let mut low_y = (v_y - r - y0) / yv;
    let mut high_y = (v_y + v_s + r - y0) / yv;

    if yv < 0.0 {
        std::mem::swap(&mut low_y, &mut high_y);
    }

    ((xv == 0.0 && v_x <= x0 + r && x0 - r <= v_x + v_s) /* no motion in x */
        || (low_x <= 1.0 && 1.0 <= high_x)
        || (low_x <= 0.0 && 0.0 <= high_x)
        || (0.0 <= low_x && high_x <= 1.0))
        && ((yv == 0.0 && v_y <= y0 + r && y0 - r <= v_y + v_s) /* no motion in y */
            || (low_y <= 1.0 && 1.0 <= high_y)
            || (low_y <= 0.0 && 0.0 <= high_y)
            || (0.0 <= low_y && high_y <= 1.0))
        && (xv == 0.0
            || yv == 0.0 /* no motion in x or y or both */
            || (low_y <= high_x && high_x <= high_y)
            || (low_y <= low_x && low_x <= high_y)
            || (low_x <= low_y && high_y <= high_x))
}

/// The motions that pass through each voxel.
type VoxelMap<'a> = RedBlackTree<Vector2D, Vector<&'a Motion>>;

fn put_into_map<'a>(voxel_map: &mut VoxelMap<'a>, voxel: Vector2D, motion: &'a Motion) {
    if let Some(vec) = voxel_map.get_mut(&voxel) {
        vec.append(motion);
    } else {
        let mut vec = Vector::new();
        vec.append(motion);
        voxel_map.put(voxel, vec);
    }
}

const HORIZONTAL: Vector2D = Vector2D {
    x: GOOD_VOXEL_SIZE,
    y: 0.0,
};
const VERTICAL: Vector2D = Vector2D {
    x: 0.0,
    y: GOOD_VOXEL_SIZE,
};

fn recurse<'a>(
    voxel_map: &mut VoxelMap<'a>,
    seen: &mut RedBlackTree<Vector2D, bool>,
    next_voxel: Vector2D,
    motion: &'a Motion,
) {
    if !is_in_voxel(next_voxel, motion) {
        return;
    }
    if seen.put(next_voxel, true).is_some() {
        return;
    }

    put_into_map(voxel_map, next_voxel, motion);

    recurse(voxel_map, seen, next_voxel.minus(HORIZONTAL), motion);
    recurse(voxel_map, seen, next_voxel.plus(HORIZONTAL), motion);
    recurse(voxel_map, seen, next_voxel.minus(VERTICAL), motion);
    recurse(voxel_map, seen, next_voxel.plus(VERTICAL), motion);
    recurse(
        voxel_map,
        seen,
        next_voxel.minus(HORIZONTAL).minus(VERTICAL),
        motion,
    );
    recurse(
        voxel_map,
        seen,
        next_voxel.minus(HORIZONTAL).plus(VERTICAL),
        motion,
    );
    recurse(
        voxel_map,
        seen,
        next_voxel.plus(HORIZONTAL).minus(VERTICAL),
        motion,
    );
    recurse(
        voxel_map,
        seen,
        next_voxel.plus(HORIZONTAL).plus(VERTICAL),
        motion,
    );
}

fn voxel_hash(position: Vector3D) -> Vector2D {
    let x_div = (position.x / GOOD_VOXEL_SIZE) as i32;
    let y_div = (position.y / GOOD_VOXEL_SIZE) as i32;

    let mut result = Vector2D::new(
        GOOD_VOXEL_SIZE * f64::from(x_div),
        GOOD_VOXEL_SIZE * f64::from(y_div),
    );

    if position.x < 0.0 {
        result.x -= GOOD_VOXEL_SIZE;
    }

    if position.y < 0.0 {
        result.y -= GOOD_VOXEL_SIZE;
    }

    result
}

fn draw_motion_on_voxel_map<'a>(voxel_map: &mut VoxelMap<'a>, motion: &'a Motion) {
    let mut seen = RedBlackTree::new();
    recurse(voxel_map, &mut seen, voxel_hash(motion.pos_one), motion);
}

fn reduce_collision_set(motions: &Vector<Motion>) -> Vector<Vector<&Motion>> {
    let mut voxel_map = RedBlackTree::new();
    for motion in motions.iter() {
        draw_motion_on_voxel_map(&mut voxel_map, motion);
    }

    let mut result = Vector::new();
    voxel_map.for_each(|e| {
        if e.value.size() > 1 {
            // The map is dropped after this walk, so the result takes the
            // list out of it.
            result.append(std::mem::replace(e.value, Vector::new()));
        }
    });
    result
}

struct Motion {
    callsign: CallSign,
    pos_one: Vector3D,
    pos_two: Vector3D,
}

impl Motion {
    fn new(callsign: CallSign, pos_one: Vector3D, pos_two: Vector3D) -> Motion {
        Motion {
            callsign,
            pos_one,
            pos_two,
        }
    }

    fn delta(&self) -> Vector3D {
        self.pos_two.minus(self.pos_one)
    }

    fn find_intersection(&self, other: &Motion) -> Option<Vector3D> {
        let init1 = self.pos_one;
        let init2 = other.pos_one;
        let vec1 = self.delta();
        let vec2 = other.delta();
        let radius = PROXIMITY_RADIUS;

        // this test is not geometrical 3-d intersection test, it takes the fact that the aircraft move
        // into account ; so it is more like a 4d test
        // (it assumes that both of the aircraft have a constant speed over the tested interval)

        // we thus have two points,
        // each of them moving on its line segment at constant speed ; we are looking
        // for times when the distance between these two points is smaller than r

        // vec1 is vector of aircraft 1
        // vec2 is vector of aircraft 2

        // a = (V2 - V1)^T * (V2 - V1)
        let a = vec2.minus(vec1).squared_magnitude();

        if a != 0.0 {
            // we are first looking for instances of time when the planes are exactly r from each other
            // at least one plane is moving ; if the planes are moving in parallel,
            // they do not have constant speed

            // if the planes are moving in parallel, then
            //   if the faster starts behind the slower, we can have 2, 1, or 0 solutions
            //   if the faster plane starts in front of the slower, we can have 0 or 1 solutions

            // if the planes are not moving in parallel, then

            // point P1 = I1 + vV1
            // point P2 = I2 + vV2
            //   - looking for v, such that dist(P1,P2) = || P1 - P2 || = r

            // it follows that || P1 - P2 || = sqrt( < P1-P2, P1-P2 > )
            //   0 = -r^2 + < P1 - P2, P1 - P2 >
            //  from properties of dot product
            //   0 = -r^2 + <I1-I2,I1-I2> + v * 2<I1-I2, V1-V2> + v^2 *<V1-V2,V1-V2>
            //   so we calculate a, b, c - and solve the quadratic equation
            //   0 = c + bv + av^2

            // b = 2 * <I1-I2, V1-V2>
            let b = 2.0 * init1.minus(init2).dot(vec1.minus(vec2));

            // c = -r^2 + (I2 - I1)^T * (I2 - I1)
            let c = -radius * radius + init2.minus(init1).squared_magnitude();

            let discr = b * b - 4.0 * a * c;
            if discr < 0.0 {
                return None;
            }

            let v1 = (-b - discr.sqrt()) / (2.0 * a);
            let v2 = (-b + discr.sqrt()) / (2.0 * a);

            if v1 <= v2
                && ((v1 <= 1.0 && 1.0 <= v2)
                    || (v1 <= 0.0 && 0.0 <= v2)
                    || (0.0 <= v1 && v2 <= 1.0))
            {
                // Pick a good "time" at which to report the collision.
                let v = if v1 <= 0.0 {
                    // The collision started before this frame. Report it at the start of the frame.
                    0.0
                } else {
                    // The collision started during this frame. Report it at that moment.
                    v1
                };

                let result1 = init1.plus(vec1.times(v));
                let result2 = init2.plus(vec2.times(v));

                let result = result1.plus(result2).times(0.5);
                if result.x >= MIN_X
                    && result.x <= MAX_X
                    && result.y >= MIN_Y
                    && result.y <= MAX_Y
                    && result.z >= MIN_Z
                    && result.z <= MAX_Z
                {
                    return Some(result);
                }
            }

            return None;
        }

        // the planes have the same speeds and are moving in parallel (or they are not moving at all)
        // they  thus have the same distance all the time ; we calculate it from the initial point

        // dist = || i2 - i1 || = sqrt(  ( i2 - i1 )^T * ( i2 - i1 ) )
        let dist = init2.minus(init1).magnitude();
        if dist <= radius {
            return Some(init1.plus(init2).times(0.5));
        }

        None
    }
}

struct CollisionDetector {
    state: RedBlackTree<CallSign, Vector3D>,
}

impl CollisionDetector {
    fn new() -> CollisionDetector {
        CollisionDetector {
            state: RedBlackTree::new(),
        }
    }

    fn handle_new_frame(&mut self, frame: &Vector<Aircraft>) -> Vector<Collision> {
        let mut motions = Vector::new();
        let mut seen = RedBlackTree::new();

        for aircraft in frame.iter() {
            let old_position = self.state.put(aircraft.callsign, aircraft.position);
            let new_position = aircraft.position;
            seen.put(aircraft.callsign, true);

            // Treat newly introduced aircraft as if they were stationary.
            let old_position = old_position.unwrap_or(new_position);
            motions.append(Motion::new(aircraft.callsign, old_position, new_position));
        }

        // Remove aircraft that are no longer present.
        let mut to_remove = Vector::new();
        self.state.for_each(|e| {
            if seen.get(e.key).is_none() {
                to_remove.append(*e.key);
            }
        });

        for e in to_remove.iter() {
            self.state.remove(e);
        }

        let all_reduced = reduce_collision_set(&motions);
        let mut collisions = Vector::new();

        for reduced in all_reduced.iter() {
            for i in 0..reduced.size() {
                let motion1 = reduced.at(i).expect("a list of motions has a gap");
                for j in i + 1..reduced.size() {
                    let motion2 = reduced.at(j).expect("a list of motions has a gap");
                    if let Some(collision) = motion1.find_intersection(motion2) {
                        collisions.append(Collision {
                            aircraft_a: motion1.callsign,
                            aircraft_b: motion2.callsign,
                            position: collision,
                        });
                    }
                }
            }
        }

        collisions
    }
}

struct Aircraft {
    callsign: CallSign,
    position: Vector3D,
}

struct Simulator {
    aircraft: Vector<CallSign>,
}

impl Simulator {
    fn new(num_aircraft: i32) -> Simulator {
        let mut aircraft = Vector::new();
        for i in 0..num_aircraft {
            aircraft.append(CallSign { value: i });
        }
        Simulator { aircraft }
    }

    fn callsign(&self, i: usize) -> CallSign {
        *self.aircraft.at(i).expect("no aircraft at the index")
    }

    fn simulate(&self, time: f64) -> Vector<Aircraft> {
        let mut frame = Vector::new();
        for i in (0..self.aircraft.size()).step_by(2) {
            frame.append(Aircraft {
                callsign: self.callsign(i),
                position: Vector3D::new(time, time.cos() * 2.0 + (i * 3) as f64, 10.0),
            });
            frame.append(Aircraft {
                callsign: self.callsign(i + 1),
                position: Vector3D::new(time, time.sin() * 2.0 + (i * 3) as f64, 10.0),
            });
        }
        frame
    }
}

pub struct CD;

impl CD {
    pub fn new() -> CD {
        CD
    }

    fn cd(&self, num_aircrafts: i32) -> usize {
        let num_frames = 200;
        let simulator = Simulator::new(num_aircrafts);
        let mut detector = CollisionDetector::new();

        let mut actual_collisions = 0;
        for i in 0..num_frames {
            let time = f64::from(i) / 10.0;
            let collisions = detector.handle_new_frame(&simulator.simulate(time));
            actual_collisions += collisions.size();
        }
        actual_collisions
    }

    fn verify(&self, actual_collisions: usize, num_aircrafts: i32) -> bool {
        match num_aircrafts {
            1000 => actual_collisions == 14484,
            500 => actual_collisions == 14484,
            250 => actual_collisions == 10830,
            200 => actual_collisions == 8655,
            100 => actual_collisions == 4305,
            10 => actual_collisions == 390,
            2 => actual_collisions == 42,
            _ => {
                host::print(&format!(
                    "No verification result for {num_aircrafts} found\n"
                ));
                host::print(&format!("Result is: {actual_collisions}\n"));
                false
            }
        }
    }
}

impl Benchmark for CD {
    type Result = ();

    fn benchmark(&mut self) {
        unreachable!("Should never be reached");
    }

    fn verify_result(&self, _result: ()) -> bool {
        unreachable!("Should never be reached");
    }

    fn inner_benchmark_loop(&mut self, inner_iterations: i32) -> bool {
        self.verify(self.cd(inner_iterations), inner_iterations)
    }
}
