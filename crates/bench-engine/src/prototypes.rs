//! Lets a sketch call functions that are defined further down, by declaring them before the first function.
//!
//! It reads the sketch after the preprocessor, so macros are already filled in. What it does not understand it leaves
//! out: a missing declaration gives a clear message from the compiler, a wrong one a confusing message.

use std::collections::HashMap;

/// A declaration, and the line before which it goes. Lines count from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Insertion {
    pub file: String,
    pub line: usize,
    pub text: String,
    /// The file and line of the function itself.
    pub from: (String, usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Text,
    Sign,
}

#[derive(Debug, Clone)]
struct Token<'a> {
    kind: Kind,
    text: &'a str,
    file: usize,
    line: usize,
    /// Whether it is the first on its line.
    first: bool,
}

const SIGNS: [&str; 19] = [
    "<=>", "...", "::", "->", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=", "/=", "%=", "^=", "&=", "|=", "++",
];

/// Reads the tokens that come from the sketch itself. The preprocessor marks where each line is from.
fn tokens<'a>(text: &'a str, files: &[&str]) -> Vec<Token<'a>> {
    let mut out = Vec::new();
    let (mut file, mut line) = (None, 0);
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find('\n').map_or(rest.len(), |n| n + 1);
        let (current, after) = rest.split_at(end);
        if let Some(mark) = current.trim_start().strip_prefix('#') {
            // `# 12 "file" 1`; a `#pragma` is skipped.
            let mark = mark.trim_start().strip_prefix("line").unwrap_or(mark).trim_start();
            if let Some((number, name)) = mark.split_once(' ')
                && let Ok(number) = number.parse::<usize>()
            {
                line = number;
                let name = name
                    .trim()
                    .strip_prefix('"')
                    .and_then(|n| n.rsplit_once('"'))
                    .map_or("", |(n, _)| n);
                let name = name.replace("\\\\", "\\").replace("\\\"", "\"");
                file = files.iter().position(|f| *f == name);
            } else {
                line += 1;
            }
            rest = after;
            continue;
        }
        let Some(from) = file else {
            rest = after;
            line += 1;
            continue;
        };
        let mut at = 0;
        let mut first = true;
        // A raw string is the only token that goes on over several lines.
        loop {
            let here = &rest[at..];
            let Some(c) = here.chars().next() else { break };
            if c == '\n' {
                at += 1;
                break;
            }
            if c.is_whitespace() {
                at += c.len_utf8();
                continue;
            }
            let (kind, length) = token(here, c);
            let text = &here[..length];
            out.push(Token {
                kind,
                text,
                file: from,
                line,
                first,
            });
            first = false;
            line += text.matches('\n').count();
            at += length;
        }
        line += 1;
        rest = &rest[at..];
    }
    out
}

fn token(text: &str, c: char) -> (Kind, usize) {
    if c.is_alphabetic() || c == '_' || c == '$' {
        let length = text
            .find(|c: char| !c.is_alphanumeric() && c != '_' && c != '$')
            .unwrap_or(text.len());
        let after = &text[length..];
        // A prefix belongs to its string: R"x(...)x", u8"...", L'c'.
        match &text[..length] {
            "R" | "LR" | "uR" | "UR" | "u8R" if after.starts_with('"') => {
                let end = after[1..].split_once('(').and_then(|(mark, body)| {
                    let close = format!("){mark}\"");
                    Some(1 + mark.len() + 1 + body.find(&close)? + close.len())
                });
                return (Kind::Text, length + end.unwrap_or(after.len()));
            }
            "L" | "u" | "U" | "u8" if after.starts_with(['"', '\'']) => return (Kind::Text, length + string(after)),
            _ => {}
        }
        return (Kind::Word, length);
    }
    if c.is_ascii_digit() {
        let end = text.char_indices().find(|(i, c)| {
            let sign = matches!(c, '+' | '-') && matches!(text.as_bytes()[i - 1], b'e' | b'E' | b'p' | b'P');
            *i > 0 && !(c.is_alphanumeric() || matches!(c, '.' | '_' | '\'') || sign)
        });
        return (Kind::Text, end.map_or(text.len(), |(i, _)| i));
    }
    if c == '"' || c == '\'' {
        return (Kind::Text, string(text));
    }
    let sign = SIGNS.iter().find(|s| text.starts_with(**s));
    (Kind::Sign, sign.map_or(c.len_utf8(), |s| s.len()))
}

/// The length of the string or character at the start, up to its closing quote or the end of the line.
fn string(text: &str) -> usize {
    let quote = text.as_bytes()[0];
    let mut escaped = false;
    for (i, b) in text.bytes().enumerate().skip(1) {
        match b {
            b'\n' => return i,
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            _ if b == quote => return i + 1,
            _ => {}
        }
    }
    text.len()
}

struct Function {
    name: String,
    parameters: usize,
    text: String,
    words: Vec<String>,
    start: usize,
}

#[derive(Default)]
struct Found {
    functions: Vec<Function>,
    /// Every function definition, also those that get no declaration.
    starts: Vec<usize>,
    /// Functions that the sketch declares itself.
    declared: Vec<(String, usize)>,
    /// Where each type is first known.
    types: HashMap<String, usize>,
}

/// The declarations that a preprocessed sketch lacks. `files` are its `.ino` files.
pub fn missing(preprocessed: &str, files: &[&str]) -> Vec<Insertion> {
    let tokens = tokens(preprocessed, files);
    let mut found = Found::default();
    read(&tokens, 0, "", &mut found);
    let mut out: Vec<Insertion> = Vec::new();
    for f in &found.functions {
        if found.declared.contains(&(f.name.clone(), f.parameters)) {
            continue;
        }
        // Not before the types it uses.
        let known = f
            .words
            .iter()
            .filter_map(|w| found.types.get(w))
            .max()
            .copied()
            .unwrap_or(0);
        let Some(before) = found.starts.iter().find(|s| **s >= known && tokens[**s].first) else {
            continue;
        };
        if *before > f.start {
            continue;
        }
        let (at, own) = (&tokens[*before], &tokens[f.start]);
        out.push(Insertion {
            file: files[at.file].into(),
            line: at.line,
            text: f.text.clone(),
            from: (files[own.file].into(), own.line),
        });
    }
    out
}

/// The index after the bracket that closes the one at `open`.
fn close(tokens: &[Token], open: usize) -> usize {
    let mut depth = 0usize;
    for (i, t) in tokens.iter().enumerate().skip(open) {
        match t.text {
            "(" | "[" | "{" if t.kind == Kind::Sign => depth += 1,
            ")" | "]" | "}" if t.kind == Kind::Sign => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
    }
    tokens.len()
}

/// The index after the `>` that closes the `<` at `open`.
fn close_angle(tokens: &[Token], open: usize) -> usize {
    let (mut depth, mut i) = (0usize, open);
    while i < tokens.len() {
        match tokens[i].text {
            "<" => depth += 1,
            ">" => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            "(" | "[" | "{" => {
                i = close(tokens, i);
                continue;
            }
            ";" => return i,
            _ => {}
        }
        i += 1;
    }
    tokens.len()
}

fn read(tokens: &[Token], offset: usize, linkage: &str, found: &mut Found) {
    let mut start = 0;
    let mut i = 0;
    while i < tokens.len() {
        match tokens[i].text {
            ";" if tokens[i].kind == Kind::Sign => {
                declaration(&tokens[start..i], offset + i, found);
                i += 1;
                start = i;
            }
            "(" | "[" if tokens[i].kind == Kind::Sign => i = close(tokens, i),
            "{" if tokens[i].kind == Kind::Sign => {
                let head = &tokens[start..i];
                let end = close(tokens, i);
                let is = |word: &str| head.iter().any(|t| t.text == word);
                if let [a, b] = head
                    && a.text == "extern"
                    && b.kind == Kind::Text
                {
                    read(&tokens[i + 1..end - 1], offset + i + 1, "extern \"C\" ", found);
                    start = end;
                } else if head.first().is_some_and(|t| t.text == "namespace")
                    || head.len() > 1 && head[1].text == "namespace"
                {
                    start = end;
                } else if let Some(shape) = shape(head)
                    && !assigned(&head[..shape.name])
                {
                    found.starts.push(offset + start);
                    if let Some(function) = function(head, &shape, offset + start, linkage) {
                        found.functions.push(function);
                    }
                    start = end;
                } else if is("struct") || is("class") || is("union") || is("enum") {
                    // Known from here on, also while the variables after it are still being named.
                    if let Some(name) = type_name(head) {
                        found.types.entry(name).or_insert(offset + end);
                    }
                } else if head.iter().any(|t| t.text == "(") && !assigned(head) {
                    // A function of a kind we leave alone. No semicolon follows it.
                    start = end;
                }
                i = end;
            }
            "}" if tokens[i].kind == Kind::Sign => {
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
}

fn assigned(head: &[Token]) -> bool {
    head.iter().any(|t| t.text == "=" && t.kind == Kind::Sign)
        && !head.iter().any(|t| t.text == "operator")
        && head.first().is_none_or(|t| t.text != "template")
}

/// A declaration that ends in a semicolon: a function of the user's own, or a new name for a type.
fn declaration(tokens: &[Token], end: usize, found: &mut Found) {
    let first = tokens.first().map_or("", |t| t.text);
    let name = match first {
        "typedef" => {
            let pointer = tokens
                .windows(3)
                .find(|w| w[0].text == "(" && w[1].text == "*")
                .map(|w| w[2].text);
            let depth_end = tokens.iter().position(|t| t.text == "[").unwrap_or(tokens.len());
            pointer
                .or_else(|| tokens[..depth_end].last().map(|t| t.text))
                .map(String::from)
        }
        "using" => tokens.get(2).filter(|t| t.text == "=").map(|_| tokens[1].text.into()),
        "struct" | "class" | "union" | "enum" if !tokens.iter().any(|t| ["{", "("].contains(&t.text)) => {
            type_name(tokens)
        }
        _ => None,
    };
    if let Some(name) = name {
        found.types.entry(name).or_insert(end);
    } else if let Some(shape) = shape(tokens)
        && !assigned(&tokens[..shape.name])
    {
        let parameters = parameters(&tokens[shape.open + 1..shape.close - 1]).len();
        found.declared.push((tokens[shape.name].text.into(), parameters));
    }
}

fn type_name(head: &[Token]) -> Option<String> {
    let keyword = head
        .iter()
        .rposition(|t| ["struct", "class", "union", "enum"].contains(&t.text))?;
    let mut i = keyword + 1;
    let mut name = None;
    while let Some(t) = head.get(i) {
        match t.text {
            "__attribute__" | "alignas" => i = close(head, i + 1),
            ":" => break,
            _ => {
                if t.kind == Kind::Word && t.text != "final" {
                    name = name.or(Some(t.text.to_string()));
                }
                i += 1;
            }
        }
    }
    name
}

/// Where the name and the parameters of a function are.
struct Shape {
    name: usize,
    open: usize,
    close: usize,
}

fn shape(head: &[Token]) -> Option<Shape> {
    const NOT_NAMES: [&str; 14] = [
        "__attribute__",
        "__attribute",
        "alignas",
        "decltype",
        "__declspec",
        "noexcept",
        "requires",
        "void",
        "int",
        "char",
        "bool",
        "asm",
        "__asm__",
        "static_assert",
    ];
    let mut i = 0;
    while i < head.len() {
        match head[i].text {
            "template" if head.get(i + 1).is_some_and(|t| t.text == "<") => i = close_angle(head, i + 1),
            "operator" => {
                // operator+ (a, b), operator() (a), operator[] (a)
                let open = (i + 2..head.len()).find(|n| head[*n].text == "(")?;
                return Some(Shape {
                    name: i,
                    open,
                    close: close(head, open),
                });
            }
            "[" if head[i].kind == Kind::Sign => i = close(head, i),
            "(" if head[i].kind == Kind::Sign => {
                let before = i.checked_sub(1).map(|n| &head[n])?;
                let end = close(head, i);
                if before.kind == Kind::Word && !NOT_NAMES.contains(&before.text) {
                    return Some(Shape {
                        name: i - 1,
                        open: i,
                        close: end,
                    });
                }
                if ["void", "int", "char", "bool"].contains(&before.text) {
                    return None;
                }
                i = end;
            }
            _ => i += 1,
        }
    }
    None
}

/// Splits at the commas between parameters.
fn parameters<'a, 'b>(tokens: &'b [Token<'a>]) -> Vec<&'b [Token<'a>]> {
    let (mut out, mut start, mut i) = (Vec::new(), 0, 0);
    while i < tokens.len() {
        match tokens[i].text {
            "(" | "[" | "{" if tokens[i].kind == Kind::Sign => i = close(tokens, i),
            "<" if i > 0 && tokens[i - 1].kind == Kind::Word => i = close_angle(tokens, i),
            "," => {
                out.push(&tokens[start..i]);
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
    out.push(&tokens[start..]);
    if let [only] = out[..]
        && (only.is_empty() || only.len() == 1 && only[0].text == "void")
    {
        out.clear();
    }
    out
}

fn function(head: &[Token], shape: &Shape, start: usize, linkage: &str) -> Option<Function> {
    // A method has its declaration in its class. Without a type before the name it is not a function.
    if shape.name == 0 || head[shape.name - 1].text == "::" {
        return None;
    }
    let template = head[0].text == "template";
    let before = &head[..shape.name];
    let after = &head[shape.close..];
    let returns = after.iter().any(|t| t.text == "->");
    if before.iter().any(|t| t.text == "auto" || t.text == "decltype") && !returns {
        return None;
    }
    if template && head.iter().any(|t| t.text == "=" && t.kind == Kind::Sign) {
        return None;
    }
    let list = parameters(&head[shape.open + 1..shape.close - 1]);
    let mut kept: Vec<&Token> = Vec::new();
    plain(&head[..=shape.open], &mut kept);
    for (n, parameter) in list.iter().enumerate() {
        if n > 0 {
            kept.push(head.iter().find(|t| t.text == ",")?);
        }
        // A default value may stand in one place only, and that is the user's.
        let end = parameter
            .iter()
            .position(|t| t.text == "=" && t.kind == Kind::Sign)
            .unwrap_or(parameter.len());
        plain(&parameter[..end], &mut kept);
    }
    kept.push(&head[shape.close - 1]);
    plain(after, &mut kept);
    let mut text = linkage.to_string();
    for (n, t) in kept.iter().enumerate() {
        if n > 0 {
            text.push(' ');
        }
        text.push_str(t.text);
    }
    text.push(';');
    Some(Function {
        name: head[shape.name].text.into(),
        parameters: list.len(),
        text,
        words: kept
            .iter()
            .filter(|t| t.kind == Kind::Word)
            .map(|t| t.text.into())
            .collect(),
        start,
    })
}

/// Leaves out `__attribute__((...))`. A section for each use of a macro has another number, and two do not go together.
fn plain<'a, 'b>(tokens: &'b [Token<'a>], out: &mut Vec<&'b Token<'a>>) {
    let mut i = 0;
    while i < tokens.len() {
        if tokens[i].text.starts_with("__attribute") && tokens.get(i + 1).is_some_and(|t| t.text == "(") {
            i = close(tokens, i + 1);
        } else {
            out.push(&tokens[i]);
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(sketch: &str) -> Vec<(usize, String)> {
        let text = format!("# 1 \"other.h\"\nint hidden() {{ }}\n# 1 \"a.ino\"\n{sketch}");
        missing(&text, &["a.ino"])
            .into_iter()
            .map(|i| (i.line, i.text))
            .collect()
    }

    fn texts(sketch: &str) -> Vec<String> {
        all(sketch).into_iter().map(|(_, t)| t).collect()
    }

    #[test]
    fn functions_are_declared_before_the_first() {
        let found = all("int a = 1;\nvoid setup() { if (x) { } }\n\nlong far(int a,\n  int b)\n{ }\n");
        assert_eq!(
            found,
            [
                (2, "void setup ( ) ;".replace(" ;", ";")),
                (2, "long far ( int a , int b );".into())
            ]
        );
        let one = &missing("# 1 \"a.ino\"\n\nvoid f() {}\n", &["a.ino"])[0];
        assert_eq!((one.line, one.from.1), (2, 2));
    }

    #[test]
    fn unusual_functions() {
        assert_eq!(texts("static void f() { }"), ["static void f ( );"]);
        assert_eq!(
            texts("template <typename T> T f(T x) { return x; }"),
            ["template < typename T > T f ( T x );"]
        );
        assert_eq!(
            texts("extern \"C\" void f(int a) { }"),
            ["extern \"C\" void f ( int a );"]
        );
        assert_eq!(
            texts("extern \"C\" {\nvoid f(int a) { } }"),
            ["extern \"C\" void f ( int a );"]
        );
        assert_eq!(
            texts("void f(int a, int b = g(1, 2), char c = ',') { }"),
            ["void f ( int a , int b , char c );"]
        );
        assert_eq!(texts("void __attribute__((section(\".x\"))) f() { }"), ["void f ( );"]);
        assert_eq!(
            texts("char f(const char (&x)[4], void (*cb)(int, char), ...) { }"),
            ["char f ( const char ( & x ) [ 4 ] , void ( * cb ) ( int , char ) , ... );"]
        );
        assert_eq!(texts("A operator+(A a, A b) { }"), ["A operator + ( A a , A b );"]);
        assert_eq!(texts("auto f(int a) -> int { }"), ["auto f ( int a ) -> int;"]);
        assert_eq!(
            texts("std::map<int, int> f(std::map<int, int> m) { }"),
            ["std :: map < int , int > f ( std :: map < int , int > m );"]
        );
        assert_eq!(texts("struct A f(struct A a) { }"), ["struct A f ( struct A a );"]);
    }

    #[test]
    fn what_needs_none_gets_none() {
        for sketch in [
            "void f(); void f() { }",
            "extern \"C\" void __vector_11(void) __attribute__((signal)); void __vector_11(void) { }",
            "struct A { void f() { } int g(); }; int A::g() { }",
            "namespace n { void f() { } }",
            "int a[] = { 1, 2 }; auto l = [](int x) { return x; }; int b{3};",
            "enum E { X, Y } e; class C : public B { C() { } };",
            "auto f() { return 1; }",
            "void (*fp(int a))(int) { }",
            "const char *s = \"void f() { }\"; const char *r = R\"x(\nvoid f() { }\n)x\";",
            "template <typename T = int> void f() { }",
        ] {
            assert_eq!(texts(sketch), [""; 0], "{sketch}");
        }
    }

    #[test]
    fn an_unknown_kind_does_not_hide_the_rest() {
        assert_eq!(texts("void (*fp(int a))(int) { }\nvoid f() { }"), ["void f ( );"]);
    }

    #[test]
    fn a_function_waits_for_its_types() {
        let found = all(
            "void setup() { }\nstruct Late { int z; };\nvoid one(Late *l) { }\nvoid two(Late l) { }\ntypedef void (*Call)(int);\nvoid three(Call c) { }\n",
        );
        assert_eq!(
            found[1..],
            [
                (3, "void one ( Late * l );".into()),
                (3, "void two ( Late l );".into()),
                (6, "void three ( Call c );".into())
            ]
        );
    }

    #[test]
    fn the_next_line_is_used_when_a_function_does_not_start_one() {
        assert_eq!(all("int a; void f() { }\nvoid g() { }\n"), [(2, "void g ( );".into())]);
    }
}
