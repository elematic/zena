import {StreamLanguage, LanguageSupport} from '@codemirror/language';

const controlKeywords = new Set([
  'if',
  'else',
  'while',
  'for',
  'in',
  'return',
  'match',
  'case',
  'throw',
  'try',
  'catch',
  'finally',
  'break',
  'continue',
  'yield',
  'await',
]);

const definitionKeywords = new Set([
  'let',
  'var',
  'function',
  'class',
  'sealed',
  'interface',
  'mixin',
  'enum',
  'type',
  'distinct',
  'opaque',
  'extension',
  'symbol',
  'using',
]);

const moduleKeywords = new Set(['export', 'import', 'from', 'declare']);

const modifierKeywords = new Set([
  'async',
  'gen',
  'static',
  'final',
  'abstract',
  'inline',
]);

const operatorKeywords = new Set([
  'new',
  'as',
  'is',
  'extends',
  'implements',
  'with',
  'on',
]);

/**
 * The lowercase built-in types. Everything else that names a type — stdlib
 * classes and yours alike — is caught by the leading-capital rule in `token`.
 */
const primitiveTypes = new Set([
  'i32',
  'i64',
  'u32',
  'u64',
  'i8',
  'i16',
  'u8',
  'u16',
  'f32',
  'f64',
  'v128',
  'boolean',
  'void',
  'never',
  'anyref',
]);

export interface ZenaState {
  inBlockComment: boolean;
  stringType: string | null;
  templateDepth: number;
}

export const zenaLanguage = StreamLanguage.define<ZenaState>({
  name: 'zena',
  languageData: {
    commentTokens: {
      line: '//',
      block: {open: '/*', close: '*/'},
    },
  },
  startState(): ZenaState {
    return {
      inBlockComment: false,
      stringType: null,
      templateDepth: 0,
    };
  },
  token(stream, state) {
    // 1. Continue an active block comment before matching anything else
    if (state.inBlockComment) {
      if (stream.match('*/')) {
        state.inBlockComment = false;
        return 'comment';
      }
      stream.next();
      return 'comment';
    }

    // 2. Continue an active string or template literal before matching comments
    if (state.stringType) {
      if (state.stringType === '`' && stream.match('${')) {
        state.templateDepth++;
        state.stringType = null;
        return 'punctuation';
      }
      if (stream.match(state.stringType)) {
        state.stringType = null;
        return 'string';
      }
      if (stream.match(/^\\./)) {
        return 'escape';
      }
      stream.next();
      return 'string';
    }

    // 3. Start of comments (only outside strings)
    if (stream.match('/*')) {
      state.inBlockComment = true;
      return 'comment';
    }
    if (stream.match('//')) {
      stream.skipToEnd();
      return 'comment';
    }

    // 4. Start of strings & template literals
    if (stream.match("'")) {
      state.stringType = "'";
      return 'string';
    }
    if (stream.match('"')) {
      state.stringType = '"';
      return 'string';
    }
    if (stream.match('`')) {
      state.stringType = '`';
      return 'string';
    }

    if (state.templateDepth > 0 && stream.peek() === '}') {
      stream.next();
      state.templateDepth--;
      state.stringType = '`';
      return 'punctuation';
    }

    // 5. Decorators (@intrinsic, etc)
    if (stream.match(/^@[a-zA-Z_$][a-zA-Z0-9_$]*/)) {
      return 'meta';
    }

    // 6. Numbers
    if (stream.match(/^0[xX][0-9a-fA-F](?:_?[0-9a-fA-F])*(?:_?n\b)?/)) {
      return 'number';
    }
    if (stream.match(/^0[bB][01](?:_?[01])*(?:_?n\b)?/)) {
      return 'number';
    }
    if (stream.match(/^0[oO][0-7](?:_?[0-7])*(?:_?n\b)?/)) {
      return 'number';
    }
    if (stream.match(/^[0-9](?:_?[0-9])*\.[0-9](?:_?[0-9])*/)) {
      return 'number';
    }
    if (stream.match(/^[0-9](?:_?[0-9])*(?:_?n\b)?/)) {
      return 'number';
    }

    // 7. Operators
    if (stream.match('|>')) return 'operator';
    if (stream.match('??')) return 'operator';
    if (stream.match('?.') || stream.match('?(') || stream.match('?['))
      return 'operator';
    if (stream.match('=>')) return 'operator';
    if (stream.match(/^(===[^=]|!==|==|!=|<=|>=|<|>)/)) return 'operator';
    if (
      stream.match(
        /^(\*\*=|<<=|>>=|\+=|-=|\*=|\/=|%=|&=|\|=|\^=|\*\*|\+|-|\*|\/|%)/,
      )
    )
      return 'operator';
    if (stream.match(/^(&&|\|\||!)/)) return 'operator';
    if (stream.match('...')) return 'operator';
    if (stream.match(/^[=|&|^~]/)) return 'operator';

    // 8. Private fields / setters (#field, #count)
    if (stream.match(/^#[a-zA-Z_$][a-zA-Z0-9_$]*/)) {
      return 'propertyName';
    }

    // 9. Keywords / Types / Identifiers
    if (stream.match(/^[a-zA-Z_$][a-zA-Z0-9_$]*/)) {
      const word = stream.current();
      // `tail` is contextual: a keyword only directly before `return`,
      // an ordinary name everywhere else. The `false` peeks without
      // consuming, so `return` still tokenizes on its own.
      if (word === 'tail' && stream.match(/^\s+return\b/, false)) {
        return 'controlKeyword';
      }
      if (controlKeywords.has(word)) return 'controlKeyword';
      if (definitionKeywords.has(word)) return 'definitionKeyword';
      if (moduleKeywords.has(word)) return 'moduleKeyword';
      if (modifierKeywords.has(word)) return 'modifier';
      if (operatorKeywords.has(word)) return 'operatorKeyword';
      if (word === 'this' || word === 'super') return 'self';
      if (word === 'null') return 'null';
      if (word === 'true' || word === 'false') return 'bool';
      if (primitiveTypes.has(word) || /^[A-Z]/.test(word)) {
        return 'typeName';
      }
      return 'variableName';
    }

    // 10. Punctuation
    if (stream.match(/^[()\[\]{}:;,.]/)) {
      return 'punctuation';
    }

    stream.next();
    return null;
  },
});

export function zena() {
  return new LanguageSupport(zenaLanguage);
}
