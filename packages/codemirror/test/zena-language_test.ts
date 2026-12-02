import {describe, it} from 'node:test';
import assert from 'node:assert/strict';
import {StringStream} from '@codemirror/language';
import {zenaLanguage, type ZenaState} from '../lib/zena-language.js';

interface TokenSpan {
  type: string | null;
  text: string;
}

const tokenize = (code: string): TokenSpan[] => {
  const parser = (
    zenaLanguage as unknown as {
      streamParser: {
        startState: (indentUnit: number) => ZenaState;
        token: (stream: StringStream, state: ZenaState) => string | null;
      };
    }
  ).streamParser;

  const state = parser.startState(2);
  const tokens: TokenSpan[] = [];

  for (const line of code.split('\n')) {
    const stream = new StringStream(line, 2, 2);
    while (!stream.eol()) {
      stream.start = stream.pos;
      const type = parser.token(stream, state);
      const text = stream.current();
      const prev = tokens[tokens.length - 1];
      if (prev && prev.type === type && type !== null) {
        prev.text += text;
      } else {
        tokens.push({type, text});
      }
    }
  }

  return tokens;
};

describe('zenaLanguage stream tokenizer', () => {
  it('does not treat // inside single-quoted strings as a comment', () => {
    const tokens = tokenize("fetch('http://input.txt');");
    assert.deepStrictEqual(tokens, [
      {type: 'variableName', text: 'fetch'},
      {type: 'punctuation', text: '('},
      {type: 'string', text: "'http://input.txt'"},
      {type: 'punctuation', text: ');'},
    ]);
  });

  it('does not treat /* inside double-quoted strings as a block comment', () => {
    const tokens = tokenize('let s = "a /* not a comment */ b";');
    assert.deepStrictEqual(tokens, [
      {type: 'definitionKeyword', text: 'let'},
      {type: null, text: ' '},
      {type: 'variableName', text: 's'},
      {type: null, text: ' '},
      {type: 'operator', text: '='},
      {type: null, text: ' '},
      {type: 'string', text: '"a /* not a comment */ b"'},
      {type: 'punctuation', text: ';'},
    ]);
  });

  it('keeps // as string inside template literals and still highlights trailing comments', () => {
    const tokens = tokenize(
      'let url = `https://${host}/a//b`; // real comment',
    );
    assert.deepStrictEqual(tokens, [
      {type: 'definitionKeyword', text: 'let'},
      {type: null, text: ' '},
      {type: 'variableName', text: 'url'},
      {type: null, text: ' '},
      {type: 'operator', text: '='},
      {type: null, text: ' '},
      {type: 'string', text: '`https://'},
      {type: 'punctuation', text: '${'},
      {type: 'variableName', text: 'host'},
      {type: 'punctuation', text: '}'},
      {type: 'string', text: '/a//b`'},
      {type: 'punctuation', text: ';'},
      {type: null, text: ' '},
      {type: 'comment', text: '// real comment'},
    ]);
  });

  it('does not start a string inside a block comment', () => {
    const tokens = tokenize("/* don't break */ let x = 1;");
    assert.deepStrictEqual(tokens, [
      {type: 'comment', text: "/* don't break */"},
      {type: null, text: ' '},
      {type: 'definitionKeyword', text: 'let'},
      {type: null, text: ' '},
      {type: 'variableName', text: 'x'},
      {type: null, text: ' '},
      {type: 'operator', text: '='},
      {type: null, text: ' '},
      {type: 'number', text: '1'},
      {type: 'punctuation', text: ';'},
    ]);
  });
});
