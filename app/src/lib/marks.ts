// Where compiler messages belong in the text.
export interface Mark { file: string; line: number; column: number; message: string; error: boolean; /** The header that was not found. */ header?: string }
export interface Edit { from: number; to: number; lines: number }

/** The code of a line, without a comment at its end. Quotes are respected, so "http://" stays whole. */
const code = (line: string) => /^(?:"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|(?!\/\/|\/\*).)*/.exec(line)![0].trimEnd();

/**
 * Older compilers, the Uno's among them, name the line after a forgotten semicolon: they notice it only at the next word.
 * If the word they name is the first of its line, the mistake is at the end of the code before it.
 */
export function settle(mark: Mark, text: string): Mark {
  const absent = /^(\S+\.(?:h|hh|hpp)): No such file or directory$/.exec(mark.message)?.[1];
  if (absent) return { ...mark, header: absent, message: `${absent} was not found` };
  if (!/^expected (?:[‘'],[’'] or )?[‘'];[’'] before /.test(mark.message)) return mark;
  const lines = text.split(/\r?\n/);
  const at = mark.line - 1;
  if (lines[at] === undefined || lines[at].slice(0, mark.column - 1).trim()) return mark;
  for (let i = at - 1; i >= 0; i--) {
    const line = lines[i]!;
    if (line.includes('*/')) return mark; // the end of a longer comment: too uncertain to move it
    const own = code(line);
    if (!own.trim()) continue;
    return own.trimStart().startsWith('#') ? mark : { ...mark, line: i + 1, column: own.length + 1, message: `A ; is missing at the end of this line` };
  }
  return mark;
}

/** After an edit: what was said about the changed lines no longer holds, and the rest moves along. */
export function shift(marks: Mark[], file: string, edits: Edit[]): Mark[] {
  // From the bottom up, so that one edit does not move the lines of the next.
  const order = [...edits].sort((a, b) => b.from - a.from);
  return marks.flatMap((m) => {
    if (m.file !== file) return [m];
    let line = m.line;
    for (const e of order) {
      if (line >= e.from && line <= e.to) return [];
      if (line > e.to) line += e.lines - (e.to - e.from);
    }
    return [line === m.line ? m : { ...m, line }];
  });
}
