/**
 * Demonstrates calling Zena classes directly from JavaScript using WebAssembly
 * Custom Descriptors and `wasm:js-prototypes` (`--js-prototypes`).
 *
 * Build & run:
 *   ./target/release/zena -O 2 build -t zena-js --js-prototypes \
 *     examples/js-prototypes/shapes.zena -o examples/js-prototypes/shapes.wasm
 *   node --experimental-wasm-custom-descriptors --experimental-wasm-js-interop \
 *     examples/js-prototypes/demo.mjs
 */
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {instantiate} from '../../packages/runtime-js/index.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const wasmPath = path.join(__dirname, 'shapes.wasm');
const bytes = fs.readFileSync(wasmPath);

const {instance} = await instantiate(bytes, {jsPrototypes: true});
const {Point, Counter, Shape, Circle, Rectangle} = instance.exports;

// 1. Case class with synthesized field getters, instance method, static method, and Strings
const origin = Point.origin();
const p = new Point(3.0, 4.0);
assert.equal(p instanceof Point, true);
assert.equal(p.x, 3.0);
assert.equal(p.y, 4.0);
assert.equal(p.distanceTo(origin), 5.0);
console.log('Point:', p.describe(), '-> distance from origin =', p.distanceTo(origin));

// 2. Class with private field, explicit getter/setter, and mutating methods
const counter = new Counter(10);
assert.equal(counter instanceof Counter, true);
assert.equal(counter.value, 10);
assert.equal(counter.increment(), 11);
assert.equal(counter.add(31), 42);
counter.value = 100;
assert.equal(counter.value, 100);
console.log('Counter:', counter.value);

// 3. Inheritance, instanceof, virtual dispatch, and mutable public-field setter
const circle = new Circle(5.0);
const rect = new Rectangle(6.0, 7.0);
assert.equal(circle instanceof Circle, true);
assert.equal(circle instanceof Shape, true);
assert.equal(circle instanceof Rectangle, false);
assert.equal(rect instanceof Rectangle, true);
assert.equal(rect instanceof Shape, true);
assert.equal(rect.width, 6.0);
assert.equal(rect.height, 7.0);
assert.equal(rect.area(), 42.0);
assert.equal(circle.name, 'Circle');
assert.ok(Math.abs(circle.area() - Math.PI * 25) < 1e-9);
circle.radius = 10.0;
assert.equal(circle.radius, 10.0);
assert.ok(Math.abs(circle.area() - Math.PI * 100) < 1e-9);
console.log('Circle:', circle.summary());
console.log('Rectangle:', rect.summary());

// 4. Passing a native JS string into a Zena class constructor
const custom = new Shape('Triangle');
assert.equal(custom instanceof Shape, true);
assert.equal(custom.name, 'Triangle');
assert.equal(custom.summary(), 'Triangle: area=0');
console.log('Custom Shape:', custom.summary());

console.log('\nAll JS Prototypes assertions passed!');
