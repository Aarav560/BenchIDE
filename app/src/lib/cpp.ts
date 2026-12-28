// C++ as Monaco knows it, with functions, types and the constants of the Arduino language told apart, so that each can have a colour.
import * as monaco from 'monaco-editor/editor/editor.api.js';
import { conf, language } from 'monaco-editor/languages/definitions/cpp/cpp.js';

const TYPES = ['auto', 'bool', 'boolean', 'byte', 'char', 'class', 'double', 'enum', 'float', 'int', 'int8_t', 'int16_t', 'int32_t', 'int64_t', 'long', 'short', 'signed', 'size_t', 'String', 'struct', 'uint8_t', 'uint16_t', 'uint32_t', 'uint64_t', 'union', 'unsigned', 'void', 'word'];
const CONSTANTS = ['HIGH', 'LOW', 'INPUT', 'OUTPUT', 'INPUT_PULLUP', 'INPUT_PULLDOWN', 'LED_BUILTIN', 'true', 'false', 'nullptr', 'NULL', 'CHANGE', 'RISING', 'FALLING', 'MSBFIRST', 'LSBFIRST', 'DEC', 'HEX', 'OCT', 'BIN', 'PI'];

export function cpp() {
  if (monaco.languages.getLanguages().some((l) => l.id === 'cpp')) return;
  monaco.languages.register({ id: 'cpp' });
  monaco.languages.setLanguageConfiguration('cpp', conf);
  const [raw, words, ...rest] = language.tokenizer.root!;
  if (!Array.isArray(words)) throw new Error('Monaco’s C++ has changed.');
  const plain = { '@types': 'keyword.type', '@constants': 'constant', '@keywords': 'keyword.$0' };
  monaco.languages.setMonarchTokensProvider('cpp', {
    ...language, types: TYPES, constants: CONSTANTS,
    tokenizer: {
      ...language.tokenizer,
      root: [raw!, [/[a-zA-Z_]\w*(?=\s*\()/, { cases: { ...plain, '@default': 'function' } }], [/[a-zA-Z_]\w*/, { cases: { ...plain, '@default': 'identifier' } }], ...rest],
    },
  });
}
