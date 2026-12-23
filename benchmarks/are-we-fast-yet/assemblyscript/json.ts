// This code is derived from the SOM benchmark, which is itself based on the
// Java version.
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

import {Benchmark, ResultBenchmark} from './benchmark';
import {RAP_BENCHMARK_MINIFIED} from './json-input';
import {Vector} from './som';

function stringHash(s: string): i32 {
  // this is not a proper hash, but sufficient for the benchmark,
  // and very portable!
  return s.length * 1402589;
}

class HashIndexTable {
  hashTable: StaticArray<i32> = new StaticArray<i32>(32).fill(0); // must be a power of two

  add(name: string, index: i32): void {
    const slot = this.hashSlotFor(name);
    if (index < 0xff) {
      // increment by 1, 0 stands for empty
      this.hashTable[slot] = (index + 1) & 0xff;
    } else {
      this.hashTable[slot] = 0;
    }
  }

  get(name: string): i32 {
    const slot = this.hashSlotFor(name);
    // subtract 1, 0 stands for empty
    return (this.hashTable[slot] & 0xff) - 1;
  }

  hashSlotFor(element: string): i32 {
    return stringHash(element) & (this.hashTable.length - 1);
  }
}

class JsonValue {
  isObject(): bool {
    return false;
  }

  isArray(): bool {
    return false;
  }

  isNumber(): bool {
    return false;
  }

  isString(): bool {
    return false;
  }

  isBoolean(): bool {
    return false;
  }

  isTrue(): bool {
    return false;
  }

  isFalse(): bool {
    return false;
  }

  isNull(): bool {
    return false;
  }

  asObject(): JsonObject {
    throw new Error('Not an object');
  }

  asArray(): JsonArray {
    throw new Error('Not an array');
  }
}

class JsonArray extends JsonValue {
  values: Vector<JsonValue> = new Vector<JsonValue>();

  add(value: JsonValue): JsonArray {
    this.values.append(value);
    return this;
  }

  size(): i32 {
    return this.values.size();
  }

  get(index: i32): JsonValue {
    return this.values.at(index);
  }

  isArray(): bool {
    return true;
  }

  asArray(): JsonArray {
    return this;
  }
}

class JsonLiteral extends JsonValue {
  value: string;
  null_: bool;
  true_: bool;
  false_: bool;

  constructor(value: string) {
    super();
    this.value = value;
    this.null_ = 'null' == value;
    this.true_ = 'true' == value;
    this.false_ = 'false' == value;
  }

  static NULL: JsonLiteral = new JsonLiteral('null');

  static TRUE: JsonLiteral = new JsonLiteral('true');

  static FALSE: JsonLiteral = new JsonLiteral('false');

  toString(): string {
    return this.value;
  }

  isNull(): bool {
    return this.null_;
  }

  isTrue(): bool {
    return this.true_;
  }

  isFalse(): bool {
    return this.false_;
  }

  isBoolean(): bool {
    return this.true_ || this.false_;
  }
}

class JsonNumber extends JsonValue {
  string: string;

  constructor(string: string) {
    super();
    this.string = string;
  }

  toString(): string {
    return this.string;
  }

  isNumber(): bool {
    return true;
  }
}

class JsonObject extends JsonValue {
  names: Vector<string> = new Vector<string>();
  values: Vector<JsonValue> = new Vector<JsonValue>();
  table: HashIndexTable = new HashIndexTable();

  add(name: string, value: JsonValue): JsonObject {
    this.table.add(name, this.names.size());
    this.names.append(name);
    this.values.append(value);
    return this;
  }

  get(name: string): JsonValue | null {
    const index = this.indexOf(name);
    return index == -1 ? null : this.values.at(index);
  }

  size(): i32 {
    return this.names.size();
  }

  isEmpty(): bool {
    return this.names.isEmpty();
  }

  isObject(): bool {
    return true;
  }

  asObject(): JsonObject {
    return this;
  }

  indexOf(name: string): i32 {
    const index = this.table.get(name);
    if (index != -1 && name == this.names.at(index)) {
      return index;
    }
    throw new Error('not implemented'); // Not needed for benchmark
  }
}

class JsonString extends JsonValue {
  string: string;

  constructor(string: string) {
    super();
    this.string = string;
  }

  isString(): bool {
    return true;
  }
}

// AssemblyScript's `throw` stops the program with the message of a
// `new Error(message)` and does not evaluate any other operand. So where
// the JavaScript version throws a ParseException, this one throws
// `new Error(exception.message)`.
class ParseException {
  message: string;
  offset: i32;
  line: i32;
  column: i32;

  constructor(message: string, offset: i32, line: i32, column: i32) {
    this.message = `${message} at ${line}:${column}`;
    this.offset = offset;
    this.line = line;
    this.column = column;
  }
}

class Parser {
  input: string;
  index: i32 = -1;
  line: i32 = 1;
  captureStart: i32 = -1;
  column: i32 = 0;
  current: string | null = null;
  captureBuffer: string = '';

  constructor(string: string) {
    this.input = string;
  }

  parse(): JsonValue {
    this.read();
    this.skipWhiteSpace();
    const result = this.readValue();
    this.skipWhiteSpace();
    if (!this.isEndOfText()) {
      throw new Error(this.error('Unexpected character').message);
    }
    return result;
  }

  readValue(): JsonValue {
    switch (this.current) {
      case 'n':
        return this.readNull();
      case 't':
        return this.readTrue();
      case 'f':
        return this.readFalse();
      case '"':
        return this.readString();
      case '[':
        return this.readArray();
      case '{':
        return this.readObject();
      case '-':
      case '0':
      case '1':
      case '2':
      case '3':
      case '4':
      case '5':
      case '6':
      case '7':
      case '8':
      case '9':
        return this.readNumber();
      default:
        throw new Error(this.expected('value').message);
    }
  }

  readArray(): JsonArray {
    this.read();
    const array = new JsonArray();
    this.skipWhiteSpace();
    if (this.readChar(']')) {
      return array;
    }
    do {
      this.skipWhiteSpace();
      array.add(this.readValue());
      this.skipWhiteSpace();
    } while (this.readChar(','));
    if (!this.readChar(']')) {
      throw new Error(this.expected("',' or ']'").message);
    }
    return array;
  }

  readObject(): JsonObject {
    this.read();
    const object = new JsonObject();
    this.skipWhiteSpace();
    if (this.readChar('}')) {
      return object;
    }
    do {
      this.skipWhiteSpace();
      const name = this.readName();
      this.skipWhiteSpace();
      if (!this.readChar(':')) {
        throw new Error(this.expected("':'").message);
      }
      this.skipWhiteSpace();
      object.add(name, this.readValue());
      this.skipWhiteSpace();
    } while (this.readChar(','));

    if (!this.readChar('}')) {
      throw new Error(this.expected("',' or '}'").message);
    }
    return object;
  }

  readName(): string {
    if (this.current != '"') {
      throw new Error(this.expected('name').message);
    }
    return this.readStringInternal();
  }

  readNull(): JsonValue {
    this.read();
    this.readRequiredChar('u');
    this.readRequiredChar('l');
    this.readRequiredChar('l');
    return JsonLiteral.NULL;
  }

  readTrue(): JsonValue {
    this.read();
    this.readRequiredChar('r');
    this.readRequiredChar('u');
    this.readRequiredChar('e');
    return JsonLiteral.TRUE;
  }

  readFalse(): JsonValue {
    this.read();
    this.readRequiredChar('a');
    this.readRequiredChar('l');
    this.readRequiredChar('s');
    this.readRequiredChar('e');
    return JsonLiteral.FALSE;
  }

  readRequiredChar(ch: string): void {
    if (!this.readChar(ch)) {
      throw new Error(this.expected(`'${ch}'`).message);
    }
  }

  readString(): JsonValue {
    return new JsonString(this.readStringInternal());
  }

  readStringInternal(): string {
    this.read();
    this.startCapture();
    while (this.current != '"') {
      if (this.current == '\\') {
        this.pauseCapture();
        this.readEscape();
        this.startCapture();
      } else {
        this.read();
      }
    }
    const string = this.endCapture();
    this.read();
    return string;
  }

  readEscape(): void {
    this.read();
    switch (this.current) {
      case '"':
      case '/':
      case '\\':
        this.captureBuffer += this.current!;
        break;
      case 'b':
        this.captureBuffer += '\b';
        break;
      case 'f':
        this.captureBuffer += '\f';
        break;
      case 'n':
        this.captureBuffer += '\n';
        break;
      case 'r':
        this.captureBuffer += '\r';
        break;
      case 't':
        this.captureBuffer += '\t';
        break;
      default:
        throw new Error(this.expected('valid escape sequence').message);
    }
    this.read();
  }

  readNumber(): JsonValue {
    this.startCapture();
    this.readChar('-');
    const firstDigit = this.current;
    if (!this.readDigit()) {
      throw new Error(this.expected('digit').message);
    }
    if (firstDigit != '0') {
      while (this.readDigit()) {
        /* no op */
      }
    }
    this.readFraction();
    this.readExponent();
    return new JsonNumber(this.endCapture());
  }

  readFraction(): bool {
    if (!this.readChar('.')) {
      return false;
    }
    if (!this.readDigit()) {
      throw new Error(this.expected('digit').message);
    }
    while (this.readDigit()) {
      /* no op */
    }
    return true;
  }

  readExponent(): bool {
    if (!this.readChar('e') && !this.readChar('E')) {
      return false;
    }
    if (!this.readChar('+')) {
      this.readChar('-');
    }
    if (!this.readDigit()) {
      throw new Error(this.expected('digit').message);
    }

    while (this.readDigit()) {
      /* no op */
    }
    return true;
  }

  readChar(ch: string): bool {
    if (this.current != ch) {
      return false;
    }
    this.read();
    return true;
  }

  readDigit(): bool {
    if (!this.isDigit()) {
      return false;
    }
    this.read();
    return true;
  }

  skipWhiteSpace(): void {
    while (this.isWhiteSpace()) {
      this.read();
    }
  }

  read(): void {
    if ('\n' == this.current) {
      this.line += 1;
      this.column = 0;
    }
    this.index += 1;
    if (this.index < this.input.length) {
      this.current = this.input.substring(this.index, this.index + 1);
    } else {
      this.current = null;
    }
  }

  startCapture(): void {
    this.captureStart = this.index;
  }

  pauseCapture(): void {
    const end = this.current === null ? this.index : this.index - 1;
    this.captureBuffer += this.input.substring(this.captureStart, end + 1);
    this.captureStart = -1;
  }

  endCapture(): string {
    const end = this.current === null ? this.index : this.index - 1;
    let captured: string;
    if ('' == this.captureBuffer) {
      captured = this.input.substring(this.captureStart, end + 1);
    } else {
      this.captureBuffer += this.input.substring(this.captureStart, end + 1);
      captured = this.captureBuffer;
      this.captureBuffer = '';
    }
    this.captureStart = -1;
    return captured;
  }

  expected(expected: string): ParseException {
    if (this.isEndOfText()) {
      return this.error('Unexpected end of input');
    }
    return this.error(`Expected ${expected}`);
  }

  error(message: string): ParseException {
    return new ParseException(message, this.index, this.line, this.column - 1);
  }

  isWhiteSpace(): bool {
    return (
      ' ' == this.current ||
      '\t' == this.current ||
      '\n' == this.current ||
      '\r' == this.current
    );
  }

  isDigit(): bool {
    return (
      '0' == this.current ||
      '1' == this.current ||
      '2' == this.current ||
      '3' == this.current ||
      '4' == this.current ||
      '5' == this.current ||
      '6' == this.current ||
      '7' == this.current ||
      '8' == this.current ||
      '9' == this.current
    );
  }

  isEndOfText(): bool {
    return this.current === null;
  }
}

class Json extends ResultBenchmark<JsonValue> {
  benchmark(): JsonValue {
    return new Parser(RAP_BENCHMARK_MINIFIED).parse();
  }

  verifyResult(result: JsonValue): bool {
    if (!result.isObject()) {
      return false;
    }
    if (!result.asObject().get('head')!.isObject()) {
      return false;
    }
    if (!result.asObject().get('operations')!.isArray()) {
      return false;
    }
    return result.asObject().get('operations')!.asArray().size() == 156;
  }
}

export function newInstance(): Benchmark {
  return new Json();
}
