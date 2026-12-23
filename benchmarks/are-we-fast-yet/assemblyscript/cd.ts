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

// Ported to AssemblyScript from the JavaScript version of Are We Fast Yet.

import {Benchmark, print} from './benchmark';
import {Vector, defaultValue} from './som';

class Vector2D {
  x: f64;
  y: f64;

  constructor(x: f64, y: f64) {
    this.x = x;
    this.y = y;
  }

  plus(other: Vector2D): Vector2D {
    return new Vector2D(this.x + other.x, this.y + other.y);
  }

  minus(other: Vector2D): Vector2D {
    return new Vector2D(this.x - other.x, this.y - other.y);
  }

  compareNumbers(a: f64, b: f64): i32 {
    if (a == b) {
      return 0;
    }
    if (a < b) {
      return -1;
    }
    if (a > b) {
      return 1;
    }

    // We say that NaN is smaller than non-NaN.
    if (a == a) {
      return 1;
    }
    return -1;
  }

  compareTo(other: Vector2D): i32 {
    const result = this.compareNumbers(this.x, other.x);
    if (result != 0) {
      return result;
    }
    return this.compareNumbers(this.y, other.y);
  }
}

class Vector3D {
  x: f64;
  y: f64;
  z: f64;

  constructor(x: f64, y: f64, z: f64) {
    this.x = x;
    this.y = y;
    this.z = z;
  }

  plus(other: Vector3D): Vector3D {
    return new Vector3D(this.x + other.x, this.y + other.y, this.z + other.z);
  }

  minus(other: Vector3D): Vector3D {
    return new Vector3D(this.x - other.x, this.y - other.y, this.z - other.z);
  }

  dot(other: Vector3D): f64 {
    return this.x * other.x + this.y * other.y + this.z * other.z;
  }

  squaredMagnitude(): f64 {
    return this.dot(this);
  }

  magnitude(): f64 {
    return Math.sqrt(this.squaredMagnitude());
  }

  times(amount: f64): Vector3D {
    return new Vector3D(this.x * amount, this.y * amount, this.z * amount);
  }
}

class Entry<K, V> {
  key: K;
  value: V;

  constructor(key: K, value: V) {
    this.key = key;
    this.value = value;
  }
}

class InsertResult<K, V> {
  isNewEntry: bool;
  newNode: Node<K, V> | null;
  oldValue: V;

  constructor(isNewEntry: bool, newNode: Node<K, V> | null, oldValue: V) {
    this.isNewEntry = isNewEntry;
    this.newNode = newNode;
    this.oldValue = oldValue;
  }
}

function treeMinimum<K, V>(x: Node<K, V>): Node<K, V> {
  let current = x;
  while (current.left !== null) {
    current = current.left!;
  }
  return current;
}

// The color of a node. JavaScript's version has the strings 'red' and
// 'black'.
enum Color {
  RED,
  BLACK,
}

class Node<K, V> {
  key: K;
  value: V;
  left: Node<K, V> | null = null;
  right: Node<K, V> | null = null;
  parent: Node<K, V> | null = null;
  color: Color = Color.RED;

  constructor(key: K, value: V) {
    this.key = key;
    this.value = value;
  }

  successor(): Node<K, V> | null {
    let x: Node<K, V> = this;
    if (x.right !== null) {
      return treeMinimum<K, V>(x.right!);
    }

    let y = x.parent;
    while (y !== null && x === y.right) {
      x = y;
      y = y.parent;
    }
    return y;
  }
}

/**
 * A map from keys, which have a `compareTo` method, to values. Where
 * JavaScript's version returns null for a key that has no value, this
 * returns `defaultValue<V>()`: a tree of objects has a nullable `V`.
 */
class RedBlackTree<K, V> {
  root: Node<K, V> | null = null;

  put(key: K, value: V): V {
    const insertionResult = this.treeInsert(key, value);
    if (!insertionResult.isNewEntry) {
      return insertionResult.oldValue;
    }

    let x = insertionResult.newNode!;

    while (x !== this.root && x.parent!.color == Color.RED) {
      if (x.parent === x.parent!.parent!.left) {
        const y = x.parent!.parent!.right;
        if (y !== null && y.color == Color.RED) {
          // Case 1
          x.parent!.color = Color.BLACK;
          y.color = Color.BLACK;
          x.parent!.parent!.color = Color.RED;
          x = x.parent!.parent!;
        } else {
          if (x === x.parent!.right) {
            // Case 2
            x = x.parent!;
            this.leftRotate(x);
          }
          // Case 3
          x.parent!.color = Color.BLACK;
          x.parent!.parent!.color = Color.RED;
          this.rightRotate(x.parent!.parent!);
        }
      } else {
        // Same as "then" clause with "right" and "left" exchanged.
        const y = x.parent!.parent!.left;
        if (y !== null && y.color == Color.RED) {
          // Case 1
          x.parent!.color = Color.BLACK;
          y.color = Color.BLACK;
          x.parent!.parent!.color = Color.RED;
          x = x.parent!.parent!;
        } else {
          if (x === x.parent!.left) {
            // Case 2
            x = x.parent!;
            this.rightRotate(x);
          }
          // Case 3
          x.parent!.color = Color.BLACK;
          x.parent!.parent!.color = Color.RED;
          this.leftRotate(x.parent!.parent!);
        }
      }
    }

    this.root!.color = Color.BLACK;
    return defaultValue<V>();
  }

  remove(key: K): V {
    const z = this.findNode(key);
    if (z === null) {
      return defaultValue<V>();
    }

    // Y is the node to be unlinked from the tree.
    let y: Node<K, V>;
    if (z.left === null || z.right === null) {
      y = z;
    } else {
      y = z.successor()!;
    }

    // Y is guaranteed to be non-null at this point.
    let x: Node<K, V> | null;
    if (y.left !== null) {
      x = y.left;
    } else {
      x = y.right;
    }

    // X is the child of y which might potentially replace y in the tree. X might be null at
    // this point.
    let xParent: Node<K, V> | null;
    if (x !== null) {
      x.parent = y.parent;
      xParent = x.parent;
    } else {
      xParent = y.parent;
    }
    if (y.parent === null) {
      this.root = x;
    } else if (y === y.parent!.left) {
      y.parent!.left = x;
    } else {
      y.parent!.right = x;
    }

    if (y !== z) {
      if (y.color == Color.BLACK) {
        this.removeFixup(x, xParent);
      }

      y.parent = z.parent;
      y.color = z.color;
      y.left = z.left;
      y.right = z.right;

      if (z.left !== null) {
        z.left!.parent = y;
      }
      if (z.right !== null) {
        z.right!.parent = y;
      }
      if (z.parent !== null) {
        if (z.parent!.left === z) {
          z.parent!.left = y;
        } else {
          z.parent!.right = y;
        }
      } else {
        this.root = y;
      }
    } else if (y.color == Color.BLACK) {
      this.removeFixup(x, xParent);
    }

    return z.value;
  }

  get(key: K): V {
    const node = this.findNode(key);
    if (node === null) {
      return defaultValue<V>();
    }
    return node.value;
  }

  forEach(callback: (entry: Entry<K, V>) => void): void {
    if (this.root === null) {
      return;
    }
    let current: Node<K, V> | null = treeMinimum<K, V>(this.root!);
    while (current !== null) {
      callback(new Entry<K, V>(current.key, current.value));
      current = current.successor();
    }
  }

  forEachWith<C>(
    context: C,
    callback: (context: C, entry: Entry<K, V>) => void,
  ): void {
    if (this.root === null) {
      return;
    }
    let current: Node<K, V> | null = treeMinimum<K, V>(this.root!);
    while (current !== null) {
      callback(context, new Entry<K, V>(current.key, current.value));
      current = current.successor();
    }
  }

  findNode(key: K): Node<K, V> | null {
    for (let current = this.root; current !== null;) {
      const comparisonResult = key.compareTo(current.key);
      if (comparisonResult == 0) {
        return current;
      }
      if (comparisonResult < 0) {
        current = current.left;
      } else {
        current = current.right;
      }
    }
    return null;
  }

  treeInsert(key: K, value: V): InsertResult<K, V> {
    let y: Node<K, V> | null = null;
    let x = this.root;
    while (x !== null) {
      y = x;
      const comparisonResult = key.compareTo(x.key);
      if (comparisonResult < 0) {
        x = x.left;
      } else if (comparisonResult > 0) {
        x = x.right;
      } else {
        const oldValue = x.value;
        x.value = value;
        return new InsertResult<K, V>(false, null, oldValue);
      }
    }

    const z = new Node<K, V>(key, value);
    z.parent = y;
    if (y === null) {
      this.root = z;
    } else if (key.compareTo(y.key) < 0) {
      y.left = z;
    } else {
      y.right = z;
    }
    return new InsertResult<K, V>(true, z, defaultValue<V>());
  }

  leftRotate(x: Node<K, V>): Node<K, V> {
    const y = x.right!;

    // Turn y's left subtree into x's right subtree.
    x.right = y.left;
    if (y.left !== null) {
      y.left!.parent = x;
    }

    // Link x's parent to y.
    y.parent = x.parent;
    if (x.parent === null) {
      this.root = y;
    } else if (x === x.parent!.left) {
      x.parent!.left = y;
    } else {
      x.parent!.right = y;
    }

    // Put x on y's left.
    y.left = x;
    x.parent = y;

    return y;
  }

  rightRotate(y: Node<K, V>): Node<K, V> {
    const x = y.left!;

    // Turn x's right subtree into y's left subtree.
    y.left = x.right;
    if (x.right !== null) {
      x.right!.parent = y;
    }

    // Link y's parent to x;
    x.parent = y.parent;
    if (y.parent === null) {
      this.root = x;
    } else if (y === y.parent!.left) {
      y.parent!.left = x;
    } else {
      y.parent!.right = x;
    }

    x.right = y;
    y.parent = x;

    return x;
  }

  removeFixup(x: Node<K, V> | null, xParent: Node<K, V> | null): void {
    while (x !== this.root && (x === null || x.color == Color.BLACK)) {
      if (x === xParent!.left) {
        // Note: the text points out that w cannot be null. The reason is not obvious from
        // simply looking at the code; it comes about from the properties of the red-black
        // tree.
        let w = xParent!.right!;
        if (w.color == Color.RED) {
          // Case 1
          w.color = Color.BLACK;
          xParent!.color = Color.RED;
          this.leftRotate(xParent!);
          w = xParent!.right!;
        }
        if (
          (w.left === null || w.left!.color == Color.BLACK) &&
          (w.right === null || w.right!.color == Color.BLACK)
        ) {
          // Case 2
          w.color = Color.RED;
          x = xParent;
          xParent = x!.parent;
        } else {
          if (w.right === null || w.right!.color == Color.BLACK) {
            // Case 3
            w.left!.color = Color.BLACK;
            w.color = Color.RED;
            this.rightRotate(w);
            w = xParent!.right!;
          }
          // Case 4
          w.color = xParent!.color;
          xParent!.color = Color.BLACK;
          if (w.right !== null) {
            w.right!.color = Color.BLACK;
          }
          this.leftRotate(xParent!);
          x = this.root;
          xParent = x!.parent;
        }
      } else {
        // Same as "then" clause with "right" and "left" exchanged.
        let w = xParent!.left!;
        if (w.color == Color.RED) {
          // Case 1
          w.color = Color.BLACK;
          xParent!.color = Color.RED;
          this.rightRotate(xParent!);
          w = xParent!.left!;
        }
        if (
          (w.right === null || w.right!.color == Color.BLACK) &&
          (w.left === null || w.left!.color == Color.BLACK)
        ) {
          // Case 2
          w.color = Color.RED;
          x = xParent;
          xParent = x!.parent;
        } else {
          if (w.left === null || w.left!.color == Color.BLACK) {
            // Case 3
            w.right!.color = Color.BLACK;
            w.color = Color.RED;
            this.leftRotate(w);
            w = xParent!.left!;
          }
          // Case 4
          w.color = xParent!.color;
          xParent!.color = Color.BLACK;
          if (w.left !== null) {
            w.left!.color = Color.BLACK;
          }
          this.rightRotate(xParent!);
          x = this.root;
          xParent = x!.parent;
        }
      }
    }
    if (x !== null) {
      x.color = Color.BLACK;
    }
  }
}

class CallSign {
  value: i32;

  constructor(value: i32) {
    this.value = value;
  }

  compareTo(other: CallSign): i32 {
    return this.value == other.value ? 0 : this.value < other.value ? -1 : 1;
  }
}

class Collision {
  aircraftA: CallSign;
  aircraftB: CallSign;
  position: Vector3D;

  constructor(aircraftA: CallSign, aircraftB: CallSign, position: Vector3D) {
    this.aircraftA = aircraftA;
    this.aircraftB = aircraftB;
    this.position = position;
  }
}

const MIN_X = 0.0;
const MIN_Y = 0.0;
const MAX_X = 1000.0;
const MAX_Y = 1000.0;
const MIN_Z = 0.0;
const MAX_Z = 10.0;
const PROXIMITY_RADIUS = 1.0;
const GOOD_VOXEL_SIZE = PROXIMITY_RADIUS * 2.0;

function isInVoxel(voxel: Vector2D, motion: Motion): bool {
  if (
    voxel.x > MAX_X ||
    voxel.x < MIN_X ||
    voxel.y > MAX_Y ||
    voxel.y < MIN_Y
  ) {
    return false;
  }

  const init = motion.posOne;
  const fin = motion.posTwo;

  const vS = GOOD_VOXEL_SIZE;
  const r = PROXIMITY_RADIUS / 2.0;

  const vX = voxel.x;
  const x0 = init.x;
  const xv = fin.x - init.x;

  const vY = voxel.y;
  const y0 = init.y;
  const yv = fin.y - init.y;

  let lowX = (vX - r - x0) / xv;
  let highX = (vX + vS + r - x0) / xv;

  if (xv < 0.0) {
    const tmp = lowX;
    lowX = highX;
    highX = tmp;
  }

  let lowY = (vY - r - y0) / yv;
  let highY = (vY + vS + r - y0) / yv;

  if (yv < 0.0) {
    const tmp = lowY;
    lowY = highY;
    highY = tmp;
  }

  return (
    ((xv == 0.0 && vX <= x0 + r && x0 - r <= vX + vS) /* no motion in x */ ||
      (lowX <= 1.0 && 1.0 <= highX) ||
      (lowX <= 0.0 && 0.0 <= highX) ||
      (0.0 <= lowX && highX <= 1.0)) &&
    ((yv == 0.0 && vY <= y0 + r && y0 - r <= vY + vS) ||
      /* no motion in y */ (lowY <= 1.0 && 1.0 <= highY) ||
      (lowY <= 0.0 && 0.0 <= highY) ||
      (0.0 <= lowY && highY <= 1.0)) &&
    (xv == 0.0 ||
      yv == 0.0 /* no motion in x or y or both */ ||
      (lowY <= highX && highX <= highY) ||
      (lowY <= lowX && lowX <= highY) ||
      (lowX <= lowY && highY <= highX))
  );
}

function putIntoMap(
  voxelMap: RedBlackTree<Vector2D, Vector<Motion> | null>,
  voxel: Vector2D,
  motion: Motion,
): void {
  let vec = voxelMap.get(voxel);
  if (vec === null) {
    vec = new Vector<Motion>();
    voxelMap.put(voxel, vec);
  }
  vec.append(motion);
}

const horizontal = new Vector2D(GOOD_VOXEL_SIZE, 0.0);
const vertical = new Vector2D(0.0, GOOD_VOXEL_SIZE);

function recurse(
  voxelMap: RedBlackTree<Vector2D, Vector<Motion> | null>,
  seen: RedBlackTree<Vector2D, bool>,
  nextVoxel: Vector2D,
  motion: Motion,
): void {
  if (!isInVoxel(nextVoxel, motion)) {
    return;
  }
  if (seen.put(nextVoxel, true)) {
    return;
  }

  putIntoMap(voxelMap, nextVoxel, motion);

  recurse(voxelMap, seen, nextVoxel.minus(horizontal), motion);
  recurse(voxelMap, seen, nextVoxel.plus(horizontal), motion);
  recurse(voxelMap, seen, nextVoxel.minus(vertical), motion);
  recurse(voxelMap, seen, nextVoxel.plus(vertical), motion);
  recurse(voxelMap, seen, nextVoxel.minus(horizontal).minus(vertical), motion);
  recurse(voxelMap, seen, nextVoxel.minus(horizontal).plus(vertical), motion);
  recurse(voxelMap, seen, nextVoxel.plus(horizontal).minus(vertical), motion);
  recurse(voxelMap, seen, nextVoxel.plus(horizontal).plus(vertical), motion);
}

function voxelHash(position: Vector3D): Vector2D {
  const xDiv = <i32>(position.x / GOOD_VOXEL_SIZE);
  const yDiv = <i32>(position.y / GOOD_VOXEL_SIZE);

  const result = new Vector2D(0.0, 0.0);
  result.x = GOOD_VOXEL_SIZE * <f64>xDiv;
  result.y = GOOD_VOXEL_SIZE * <f64>yDiv;

  if (position.x < 0.0) {
    result.x -= GOOD_VOXEL_SIZE;
  }

  if (position.y < 0.0) {
    result.y -= GOOD_VOXEL_SIZE;
  }

  return result;
}

function drawMotionOnVoxelMap(
  voxelMap: RedBlackTree<Vector2D, Vector<Motion> | null>,
  motion: Motion,
): void {
  const seen = new RedBlackTree<Vector2D, bool>();
  recurse(voxelMap, seen, voxelHash(motion.posOne), motion);
}

function reduceCollisionSet(motions: Vector<Motion>): Vector<Vector<Motion>> {
  const voxelMap = new RedBlackTree<Vector2D, Vector<Motion> | null>();
  motions.forEachWith<RedBlackTree<Vector2D, Vector<Motion> | null>>(
    voxelMap,
    (voxelMap, motion) => drawMotionOnVoxelMap(voxelMap, motion),
  );

  const result = new Vector<Vector<Motion>>();
  voxelMap.forEachWith<Vector<Vector<Motion>>>(result, (result, e) => {
    if (e.value!.size() > 1) {
      result.append(e.value!);
    }
  });
  return result;
}

class Motion {
  callsign: CallSign;
  posOne: Vector3D;
  posTwo: Vector3D;

  constructor(callsign: CallSign, posOne: Vector3D, posTwo: Vector3D) {
    this.callsign = callsign;
    this.posOne = posOne;
    this.posTwo = posTwo;
  }

  delta(): Vector3D {
    return this.posTwo.minus(this.posOne);
  }

  findIntersection(other: Motion): Vector3D | null {
    const init1 = this.posOne;
    const init2 = other.posOne;
    const vec1 = this.delta();
    const vec2 = other.delta();
    const radius = PROXIMITY_RADIUS;

    // this test is not geometrical 3-d intersection test, it takes the fact that the aircraft move
    // into account ; so it is more like a 4d test
    // (it assumes that both of the aircraft have a constant speed over the tested interval)

    // we thus have two points,
    // each of them moving on its line segment at constant speed ; we are looking
    // for times when the distance between these two points is smaller than r

    // vec1 is vector of aircraft 1
    // vec2 is vector of aircraft 2

    // a = (V2 - V1)^T * (V2 - V1)
    const a = vec2.minus(vec1).squaredMagnitude();

    if (a != 0.0) {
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
      const b = 2.0 * init1.minus(init2).dot(vec1.minus(vec2));

      // c = -r^2 + (I2 - I1)^T * (I2 - I1)
      const c = -radius * radius + init2.minus(init1).squaredMagnitude();

      const discr = b * b - 4.0 * a * c;
      if (discr < 0.0) {
        return null;
      }

      const v1 = (-b - Math.sqrt(discr)) / (2.0 * a);
      const v2 = (-b + Math.sqrt(discr)) / (2.0 * a);

      if (
        v1 <= v2 &&
        ((v1 <= 1.0 && 1.0 <= v2) ||
          (v1 <= 0.0 && 0.0 <= v2) ||
          (0.0 <= v1 && v2 <= 1.0))
      ) {
        // Pick a good "time" at which to report the collision.
        let v: f64;
        if (v1 <= 0.0) {
          // The collision started before this frame. Report it at the start of the frame.
          v = 0.0;
        } else {
          // The collision started during this frame. Report it at that moment.
          v = v1;
        }

        const result1 = init1.plus(vec1.times(v));
        const result2 = init2.plus(vec2.times(v));

        const result = result1.plus(result2).times(0.5);
        if (
          result.x >= MIN_X &&
          result.x <= MAX_X &&
          result.y >= MIN_Y &&
          result.y <= MAX_Y &&
          result.z >= MIN_Z &&
          result.z <= MAX_Z
        ) {
          return result;
        }
      }

      return null;
    }

    // the planes have the same speeds and are moving in parallel (or they are not moving at all)
    // they  thus have the same distance all the time ; we calculate it from the initial point

    // dist = || i2 - i1 || = sqrt(  ( i2 - i1 )^T * ( i2 - i1 ) )
    const dist = init2.minus(init1).magnitude();
    if (dist <= radius) {
      return init1.plus(init2).times(0.5);
    }

    return null;
  }
}

/** The variables that the first function in `CollisionDetector.handleNewFrame` uses. */
class NewFrameContext {
  detector: CollisionDetector;
  seen: RedBlackTree<CallSign, bool>;
  motions: Vector<Motion>;

  constructor(
    detector: CollisionDetector,
    seen: RedBlackTree<CallSign, bool>,
    motions: Vector<Motion>,
  ) {
    this.detector = detector;
    this.seen = seen;
    this.motions = motions;
  }
}

/** The variables that the second function in `CollisionDetector.handleNewFrame` uses. */
class ToRemoveContext {
  seen: RedBlackTree<CallSign, bool>;
  toRemove: Vector<CallSign>;

  constructor(seen: RedBlackTree<CallSign, bool>, toRemove: Vector<CallSign>) {
    this.seen = seen;
    this.toRemove = toRemove;
  }
}

class CollisionDetector {
  state: RedBlackTree<CallSign, Vector3D | null> = new RedBlackTree<
    CallSign,
    Vector3D | null
  >();

  handleNewFrame(frame: Vector<Aircraft>): Vector<Collision> {
    const motions = new Vector<Motion>();
    const seen = new RedBlackTree<CallSign, bool>();

    frame.forEachWith<NewFrameContext>(
      new NewFrameContext(this, seen, motions),
      (context, aircraft) => {
        let oldPosition = context.detector.state.put(
          aircraft.callsign,
          aircraft.position,
        );
        const newPosition = aircraft.position;
        context.seen.put(aircraft.callsign, true);

        if (oldPosition === null) {
          // Treat newly introduced aircraft as if they were stationary.
          oldPosition = newPosition;
        }
        context.motions.append(
          new Motion(aircraft.callsign, oldPosition, newPosition),
        );
      },
    );

    // Remove aircraft that are no longer present.
    const toRemove = new Vector<CallSign>();
    this.state.forEachWith<ToRemoveContext>(
      new ToRemoveContext(seen, toRemove),
      (context, e) => {
        if (!context.seen.get(e.key)) {
          context.toRemove.append(e.key);
        }
      },
    );

    toRemove.forEachWith<CollisionDetector>(this, (detector, e) => {
      detector.state.remove(e);
    });

    const allReduced = reduceCollisionSet(motions);
    const collisions = new Vector<Collision>();

    allReduced.forEachWith<Vector<Collision>>(
      collisions,
      (collisions, reduced) => {
        for (let i = 0; i < reduced.size(); i += 1) {
          const motion1 = reduced.at(i);
          for (let j = i + 1; j < reduced.size(); j += 1) {
            const motion2 = reduced.at(j);
            const collision = motion1.findIntersection(motion2);
            if (collision !== null) {
              collisions.append(
                new Collision(motion1.callsign, motion2.callsign, collision),
              );
            }
          }
        }
      },
    );

    return collisions;
  }
}

class Aircraft {
  callsign: CallSign;
  position: Vector3D;

  constructor(callsign: CallSign, position: Vector3D) {
    this.callsign = callsign;
    this.position = position;
  }
}

class Simulator {
  aircraft: Vector<CallSign> = new Vector<CallSign>();

  constructor(numAircraft: i32) {
    for (let i = 0; i < numAircraft; i += 1) {
      this.aircraft.append(new CallSign(i));
    }
  }

  simulate(time: f64): Vector<Aircraft> {
    const frame = new Vector<Aircraft>();
    for (let i = 0; i < this.aircraft.size(); i += 2) {
      frame.append(
        new Aircraft(
          this.aircraft.at(i),
          new Vector3D(time, Math.cos(time) * 2.0 + <f64>i * 3.0, 10.0),
        ),
      );
      frame.append(
        new Aircraft(
          this.aircraft.at(i + 1),
          new Vector3D(time, Math.sin(time) * 2.0 + <f64>i * 3.0, 10.0),
        ),
      );
    }
    return frame;
  }
}

class CD extends Benchmark {
  cd(numAircrafts: i32): i32 {
    const numFrames = 200;
    const simulator = new Simulator(numAircrafts);
    const detector = new CollisionDetector();

    let actualCollisions = 0;
    for (let i = 0; i < numFrames; i += 1) {
      const time = <f64>i / 10.0;
      const collisions = detector.handleNewFrame(simulator.simulate(time));
      actualCollisions += collisions.size();
    }
    return actualCollisions;
  }

  verifyResult(actualCollisions: i32, numAircrafts: i32): bool {
    if (numAircrafts == 1000) {
      return actualCollisions == 14484;
    }
    if (numAircrafts == 500) {
      return actualCollisions == 14484;
    }
    if (numAircrafts == 250) {
      return actualCollisions == 10830;
    }
    if (numAircrafts == 200) {
      return actualCollisions == 8655;
    }
    if (numAircrafts == 100) {
      return actualCollisions == 4305;
    }
    if (numAircrafts == 10) {
      return actualCollisions == 390;
    }
    if (numAircrafts == 2) {
      return actualCollisions == 42;
    }

    print(`No verification result for ${numAircrafts} found`);
    print(`Result is: ${actualCollisions}`);
    return false;
  }

  innerBenchmarkLoop(innerIterations: i32): bool {
    return this.verifyResult(this.cd(innerIterations), innerIterations);
  }
}

export function newInstance(): Benchmark {
  return new CD();
}
