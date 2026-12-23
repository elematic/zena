// Ported from the JavaScript version of the Are We Fast Yet benchmarks.
//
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

use crate::benchmark::Benchmark;
use crate::json_input::RAP_BENCHMARK_MINIFIED;
use crate::som::Vector;

fn string_hash(s: &str) -> i32 {
    // this is not a proper hash, but sufficient for the benchmark,
    // and very portable!
    (s.len() as i32).wrapping_mul(1402589)
}

struct HashIndexTable {
    hash_table: [i32; 32], // must be a power of two
}

impl HashIndexTable {
    fn new() -> HashIndexTable {
        HashIndexTable {
            hash_table: [0; 32],
        }
    }

    fn add(&mut self, name: &str, index: i32) {
        let slot = self.hash_slot_for(name);
        if index < 0xff {
            // increment by 1, 0 stands for empty
            self.hash_table[slot] = (index + 1) & 0xff;
        } else {
            self.hash_table[slot] = 0;
        }
    }

    fn get(&self, name: &str) -> i32 {
        let slot = self.hash_slot_for(name);
        // subtract 1, 0 stands for empty
        (self.hash_table[slot] & 0xff) - 1
    }

    fn hash_slot_for(&self, element: &str) -> usize {
        string_hash(element) as usize & (self.hash_table.len() - 1)
    }
}

/// A JSON value. The other versions have a class for each kind of value
/// under a common superclass; here the kinds are the variants of an enum.
pub enum JsonValue {
    Array(JsonArray),
    Literal(JsonLiteral),
    Number(JsonNumber),
    Object(JsonObject),
    String(JsonString),
}

impl JsonValue {
    fn is_object(&self) -> bool {
        matches!(self, JsonValue::Object(_))
    }

    fn is_array(&self) -> bool {
        matches!(self, JsonValue::Array(_))
    }

    fn is_number(&self) -> bool {
        matches!(self, JsonValue::Number(_))
    }

    fn is_string(&self) -> bool {
        matches!(self, JsonValue::String(_))
    }

    fn is_boolean(&self) -> bool {
        self.is_true() || self.is_false()
    }

    fn is_true(&self) -> bool {
        matches!(self, JsonValue::Literal(JsonLiteral::True))
    }

    fn is_false(&self) -> bool {
        matches!(self, JsonValue::Literal(JsonLiteral::False))
    }

    fn is_null(&self) -> bool {
        matches!(self, JsonValue::Literal(JsonLiteral::Null))
    }

    fn as_object(&self) -> &JsonObject {
        match self {
            JsonValue::Object(object) => object,
            _ => panic!("Not an object"),
        }
    }

    fn as_array(&self) -> &JsonArray {
        match self {
            JsonValue::Array(array) => array,
            _ => panic!("Not an array"),
        }
    }
}

pub struct JsonArray {
    values: Vector<JsonValue>,
}

impl JsonArray {
    fn new() -> JsonArray {
        JsonArray {
            values: Vector::new(),
        }
    }

    fn add(&mut self, value: JsonValue) {
        self.values.append(value);
    }

    fn size(&self) -> usize {
        self.values.size()
    }

    fn get(&self, index: usize) -> Option<&JsonValue> {
        self.values.at(index)
    }
}

/// `null`, `true` or `false`. The other versions share one object for each.
pub enum JsonLiteral {
    Null,
    True,
    False,
}

pub struct JsonNumber {
    string: String,
}

impl JsonNumber {
    fn new(string: String) -> JsonNumber {
        JsonNumber { string }
    }
}

pub struct JsonObject {
    names: Vector<String>,
    values: Vector<JsonValue>,
    table: HashIndexTable,
}

impl JsonObject {
    fn new() -> JsonObject {
        JsonObject {
            names: Vector::new(),
            values: Vector::new(),
            table: HashIndexTable::new(),
        }
    }

    fn add(&mut self, name: String, value: JsonValue) {
        self.table.add(&name, self.names.size() as i32);
        self.names.append(name);
        self.values.append(value);
    }

    fn get(&self, name: &str) -> Option<&JsonValue> {
        let index = self.index_of(name);
        if index == -1 {
            None
        } else {
            self.values.at(index as usize)
        }
    }

    fn size(&self) -> usize {
        self.names.size()
    }

    fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    fn index_of(&self, name: &str) -> i32 {
        let index = self.table.get(name);
        if index != -1
            && self
                .names
                .at(index as usize)
                .is_some_and(|found| found == name)
        {
            return index;
        }
        unimplemented!("JsonObject::index_of for a name the table does not find");
        // Not needed for benchmark
    }
}

pub struct JsonString {
    string: String,
}

impl JsonString {
    fn new(string: String) -> JsonString {
        JsonString { string }
    }
}

pub struct ParseException {
    message: String,
    offset: i32,
    line: i32,
    column: i32,
}

impl ParseException {
    fn new(message: &str, offset: i32, line: i32, column: i32) -> ParseException {
        ParseException {
            message: format!("{message} at {line}:{column}"),
            offset,
            line,
            column,
        }
    }
}

/// What a method of the parser returns: the other versions throw a
/// `ParseException`.
type Parsed<T> = Result<T, ParseException>;

struct Parser<'a> {
    input: &'a str,
    index: i32,
    line: i32,
    column: i32,
    /// The character at `index`, or `None` at the end of the input. The
    /// input is ASCII, so a character is a byte.
    current: Option<u8>,
    capture_buffer: String,
    capture_start: i32,
}

impl<'a> Parser<'a> {
    fn new(string: &'a str) -> Parser<'a> {
        Parser {
            input: string,
            index: -1,
            line: 1,
            capture_start: -1,
            column: 0,
            current: None,
            capture_buffer: String::new(),
        }
    }

    fn parse(&mut self) -> Parsed<JsonValue> {
        self.read();
        self.skip_white_space();
        let result = self.read_value()?;
        self.skip_white_space();
        if !self.is_end_of_text() {
            return Err(self.error("Unexpected character"));
        }
        Ok(result)
    }

    fn read_value(&mut self) -> Parsed<JsonValue> {
        match self.current {
            Some(b'n') => self.read_null(),
            Some(b't') => self.read_true(),
            Some(b'f') => self.read_false(),
            Some(b'"') => self.read_string(),
            Some(b'[') => self.read_array(),
            Some(b'{') => self.read_object(),
            Some(b'-' | b'0'..=b'9') => self.read_number(),
            _ => Err(self.expected("value")),
        }
    }

    fn read_array(&mut self) -> Parsed<JsonValue> {
        self.read();
        let mut array = JsonArray::new();
        self.skip_white_space();
        if self.read_char(b']') {
            return Ok(JsonValue::Array(array));
        }
        loop {
            self.skip_white_space();
            array.add(self.read_value()?);
            self.skip_white_space();
            if !self.read_char(b',') {
                break;
            }
        }
        if !self.read_char(b']') {
            return Err(self.expected("',' or ']'"));
        }
        Ok(JsonValue::Array(array))
    }

    fn read_object(&mut self) -> Parsed<JsonValue> {
        self.read();
        let mut object = JsonObject::new();
        self.skip_white_space();
        if self.read_char(b'}') {
            return Ok(JsonValue::Object(object));
        }
        loop {
            self.skip_white_space();
            let name = self.read_name()?;
            self.skip_white_space();
            if !self.read_char(b':') {
                return Err(self.expected("':'"));
            }
            self.skip_white_space();
            object.add(name, self.read_value()?);
            self.skip_white_space();
            if !self.read_char(b',') {
                break;
            }
        }
        if !self.read_char(b'}') {
            return Err(self.expected("',' or '}'"));
        }
        Ok(JsonValue::Object(object))
    }

    fn read_name(&mut self) -> Parsed<String> {
        if self.current != Some(b'"') {
            return Err(self.expected("name"));
        }
        self.read_string_internal()
    }

    fn read_null(&mut self) -> Parsed<JsonValue> {
        self.read();
        self.read_required_char(b'u')?;
        self.read_required_char(b'l')?;
        self.read_required_char(b'l')?;
        Ok(JsonValue::Literal(JsonLiteral::Null))
    }

    fn read_true(&mut self) -> Parsed<JsonValue> {
        self.read();
        self.read_required_char(b'r')?;
        self.read_required_char(b'u')?;
        self.read_required_char(b'e')?;
        Ok(JsonValue::Literal(JsonLiteral::True))
    }

    fn read_false(&mut self) -> Parsed<JsonValue> {
        self.read();
        self.read_required_char(b'a')?;
        self.read_required_char(b'l')?;
        self.read_required_char(b's')?;
        self.read_required_char(b'e')?;
        Ok(JsonValue::Literal(JsonLiteral::False))
    }

    fn read_required_char(&mut self, ch: u8) -> Parsed<()> {
        if !self.read_char(ch) {
            return Err(self.expected(&format!("'{}'", char::from(ch))));
        }
        Ok(())
    }

    fn read_string(&mut self) -> Parsed<JsonValue> {
        Ok(JsonValue::String(JsonString::new(
            self.read_string_internal()?,
        )))
    }

    fn read_string_internal(&mut self) -> Parsed<String> {
        self.read();
        self.start_capture();
        while self.current != Some(b'"') {
            if self.current == Some(b'\\') {
                self.pause_capture();
                self.read_escape()?;
                self.start_capture();
            } else {
                self.read();
            }
        }
        let string = self.end_capture();
        self.read();
        Ok(string)
    }

    fn read_escape(&mut self) -> Parsed<()> {
        self.read();
        match self.current {
            Some(ch @ (b'"' | b'/' | b'\\')) => self.capture_buffer.push(char::from(ch)),
            Some(b'b') => self.capture_buffer.push('\u{8}'),
            Some(b'f') => self.capture_buffer.push('\u{c}'),
            Some(b'n') => self.capture_buffer.push('\n'),
            Some(b'r') => self.capture_buffer.push('\r'),
            Some(b't') => self.capture_buffer.push('\t'),
            _ => return Err(self.expected("valid escape sequence")),
        }
        self.read();
        Ok(())
    }

    fn read_number(&mut self) -> Parsed<JsonValue> {
        self.start_capture();
        self.read_char(b'-');
        let first_digit = self.current;
        if !self.read_digit() {
            return Err(self.expected("digit"));
        }
        if first_digit != Some(b'0') {
            while self.read_digit() {}
        }
        self.read_fraction()?;
        self.read_exponent()?;
        Ok(JsonValue::Number(JsonNumber::new(self.end_capture())))
    }

    fn read_fraction(&mut self) -> Parsed<bool> {
        if !self.read_char(b'.') {
            return Ok(false);
        }
        if !self.read_digit() {
            return Err(self.expected("digit"));
        }
        while self.read_digit() {}
        Ok(true)
    }

    fn read_exponent(&mut self) -> Parsed<bool> {
        if !self.read_char(b'e') && !self.read_char(b'E') {
            return Ok(false);
        }
        if !self.read_char(b'+') {
            self.read_char(b'-');
        }
        if !self.read_digit() {
            return Err(self.expected("digit"));
        }
        while self.read_digit() {}
        Ok(true)
    }

    fn read_char(&mut self, ch: u8) -> bool {
        if self.current != Some(ch) {
            return false;
        }
        self.read();
        true
    }

    fn read_digit(&mut self) -> bool {
        if !self.is_digit() {
            return false;
        }
        self.read();
        true
    }

    fn skip_white_space(&mut self) {
        while self.is_white_space() {
            self.read();
        }
    }

    fn read(&mut self) {
        if self.current == Some(b'\n') {
            self.line += 1;
            self.column = 0;
        }
        self.index += 1;
        self.current = self.input.as_bytes().get(self.index as usize).copied();
    }

    fn start_capture(&mut self) {
        self.capture_start = self.index;
    }

    /// The input from where the capture started to the character before the
    /// current one.
    fn captured(&self) -> &'a str {
        let end = if self.current.is_none() {
            self.index
        } else {
            self.index - 1
        };
        &self.input[self.capture_start as usize..(end + 1) as usize]
    }

    fn pause_capture(&mut self) {
        self.capture_buffer.push_str(self.captured());
        self.capture_start = -1;
    }

    fn end_capture(&mut self) -> String {
        let captured = if self.capture_buffer.is_empty() {
            self.captured().to_string()
        } else {
            self.capture_buffer.push_str(self.captured());
            std::mem::take(&mut self.capture_buffer)
        };
        self.capture_start = -1;
        captured
    }

    fn expected(&self, expected: &str) -> ParseException {
        if self.is_end_of_text() {
            return self.error("Unexpected end of input");
        }
        self.error(&format!("Expected {expected}"))
    }

    fn error(&self, message: &str) -> ParseException {
        ParseException::new(message, self.index, self.line, self.column - 1)
    }

    fn is_white_space(&self) -> bool {
        matches!(self.current, Some(b' ' | b'\t' | b'\n' | b'\r'))
    }

    fn is_digit(&self) -> bool {
        matches!(self.current, Some(b'0'..=b'9'))
    }

    fn is_end_of_text(&self) -> bool {
        self.current.is_none()
    }
}

pub struct Json;

impl Json {
    pub fn new() -> Json {
        Json
    }
}

impl Benchmark for Json {
    type Result = Parsed<JsonValue>;

    fn benchmark(&mut self) -> Parsed<JsonValue> {
        Parser::new(RAP_BENCHMARK_MINIFIED).parse()
    }

    fn verify_result(&self, result: Parsed<JsonValue>) -> bool {
        let Ok(result) = result else {
            return false;
        };
        if !result.is_object() {
            return false;
        }
        let object = result.as_object();
        if !object.get("head").is_some_and(JsonValue::is_object) {
            return false;
        }
        let Some(operations) = object.get("operations") else {
            return false;
        };
        if !operations.is_array() {
            return false;
        }
        operations.as_array().size() == 156
    }
}
