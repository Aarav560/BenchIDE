//! Stands between the editor and clangd, which knows C++ but not sketches.
//!
//! The editor shows the `.ino` files of a sketch. clangd gets them as one C++ file, and the sketch's other files as the
//! copies that are compiled. Every message is changed on its way: names of files, and places in them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bench_engine::{Insertion, Reading, Sketch};
use serde_json::{Value, json};

/// Parts of messages that are places in a file.
const RANGES: [&str; 5] = ["range", "insert", "replace", "selectionRange", "originSelectionRange"];

struct Doc {
    /// As the editor writes it.
    uri: String,
    text: String,
}

/// What the editor asked, until it is answered.
struct Asked {
    /// The file, relative to the sketch.
    file: String,
}

pub(crate) struct Translator {
    sketch: PathBuf,
    /// Where the copies are.
    folder: PathBuf,
    /// The merged file.
    main: PathBuf,
    /// The `.ino` files in their order, relative to the sketch.
    tabs: Vec<String>,
    /// For each line of the merged file, the tab and the line there.
    lines: Vec<Option<(usize, usize)>>,
    insertions: Vec<Insertion>,
    commands: Vec<(PathBuf, Vec<String>)>,
    docs: HashMap<String, Doc>,
    asked: HashMap<String, Asked>,
    text: String,
    version: u32,
    /// Whether clangd has read the board's headers.
    known: bool,
}

/// Messages to pass on.
#[derive(Default)]
pub(crate) struct Out {
    pub clangd: Vec<Value>,
    pub editor: Vec<Value>,
    /// Whether the sketch changed.
    pub changed: bool,
}

fn is_ino(file: &str) -> bool {
    !file.contains('/') && (file.ends_with(".ino") || file.ends_with(".pde"))
}

/// `file:///c%3A/a%20b` as a path.
fn path_of(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?.as_bytes();
    let mut bytes = Vec::with_capacity(rest.len());
    let mut n = 0;
    while n < rest.len() {
        let hex = rest.get(n + 1..n + 3).and_then(|h| std::str::from_utf8(h).ok());
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(byte) if rest[n] == b'%' => {
                bytes.push(byte);
                n += 3;
            }
            _ => {
                bytes.push(rest[n]);
                n += 1;
            }
        }
    }
    let text = String::from_utf8(bytes).ok()?;
    Some(if cfg!(windows) {
        // One on a server keeps its two slashes: `file://server/share`.
        let local = text.strip_prefix('/');
        local
            .map_or_else(|| format!("//{text}"), String::from)
            .replace('/', "\\")
            .into()
    } else {
        text.into()
    })
}

pub(crate) fn uri_of(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from(if text.starts_with("//") {
        "file:"
    } else if text.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"/:-._~".contains(&byte) {
            out.push(byte.into());
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The rest of a path below a folder, with `/`. Windows does not care about capitals.
fn below(path: &Path, folder: &Path) -> Option<String> {
    let mut parts = path.components();
    for part in folder.components() {
        let (a, b) = (parts.next()?, part);
        let same = if cfg!(windows) {
            a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
        } else {
            a == b
        };
        if !same {
            return None;
        }
    }
    let rest: Vec<_> = parts.map(|p| p.as_os_str().to_string_lossy().into_owned()).collect();
    (!rest.is_empty()).then(|| rest.join("/"))
}

/// Where a position, counted in UTF-16 as the protocol does, is in the text.
fn offset(text: &str, line: usize, character: usize) -> usize {
    let mut start = 0;
    for _ in 0..line {
        match text[start..].find('\n') {
            Some(n) => start += n + 1,
            None => return text.len(),
        }
    }
    let mut units = 0;
    for (at, c) in text[start..].char_indices() {
        if units >= character || c == '\n' {
            return start + at;
        }
        units += c.len_utf16();
    }
    text.len()
}

fn number(v: &Value) -> usize {
    v.as_u64().and_then(|n| n.try_into().ok()).unwrap_or(0)
}

impl Translator {
    pub fn new(sketch: &Path, reading: Reading) -> Self {
        Translator {
            sketch: sketch.into(),
            folder: reading.folder,
            main: reading.main,
            insertions: reading.insertions,
            commands: reading.commands,
            tabs: Vec::new(),
            lines: Vec::new(),
            docs: HashMap::new(),
            asked: HashMap::new(),
            text: String::new(),
            version: 0,
            known: false,
        }
    }

    /// What is in the editor, by path relative to the sketch.
    pub fn unsaved(&self) -> HashMap<String, String> {
        self.docs
            .iter()
            .map(|(file, doc)| (file.clone(), doc.text.clone()))
            .collect()
    }

    /// Every file with the command that compiles it, as clangd takes it.
    fn commands(&self) -> Value {
        let command = |(file, arguments): &(PathBuf, Vec<String>)| {
            let command = json!({ "workingDirectory": self.folder, "compilationCommand": arguments });
            (file.to_string_lossy().into_owned(), command)
        };
        let all: serde_json::Map<String, Value> = self.commands.iter().map(command).collect();
        json!({ "compilationDatabaseChanges": all })
    }

    /// Takes over what a new look at the sketch found.
    pub fn renew(&mut self, reading: Reading) -> Vec<Value> {
        let mut out = Vec::new();
        self.insertions = reading.insertions;
        if self.commands != reading.commands {
            self.commands = reading.commands;
            self.known = false;
            let settings = json!({ "settings": self.commands() });
            out.push(json!({ "jsonrpc": "2.0", "method": "workspace/didChangeConfiguration", "params": settings }));
        }
        out.extend(self.merge());
        out
    }

    /// Puts the `.ino` files together again, and tells clangd if that changed anything.
    fn merge(&mut self) -> Option<Value> {
        let sketch = Sketch::read(&self.sketch, &self.unsaved()).ok()?;
        let (text, lines) = sketch.lined(&self.insertions);
        self.tabs = sketch
            .tabs()
            .iter()
            .filter_map(|t| below(Path::new(t), &self.sketch))
            .collect();
        self.lines = lines;
        if self.version > 0 && text == self.text {
            return None;
        }
        self.text = text;
        self.version += 1;
        let uri = uri_of(&self.main);
        Some(if self.version == 1 {
            json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": {
                "uri": uri, "languageId": "cpp", "version": 1, "text": self.text } } })
        } else {
            json!({ "jsonrpc": "2.0", "method": "textDocument/didChange", "params": {
                "textDocument": { "uri": uri, "version": self.version }, "contentChanges": [{ "text": self.text }] } })
        })
    }

    /// The line in the merged file.
    fn merged_line(&self, file: &str, line: usize) -> Option<usize> {
        let tab = self.tabs.iter().position(|t| t == file)?;
        let last = self.lines.iter().rposition(|p| p.is_some_and(|(t, _)| t == tab));
        // An empty last line is not a line for the compiler.
        self.lines.iter().position(|p| *p == Some((tab, line))).or_else(|| {
            let last = last?;
            self.lines[last].filter(|(_, l)| *l < line).map(|_| last + 1)
        })
    }

    pub fn take_editor(&mut self, mut message: Value) -> Out {
        let mut out = Out::default();
        let method = message["method"].as_str().unwrap_or_default().to_string();
        if method == "initialize" {
            message["params"]["rootUri"] = json!(uri_of(&self.folder));
            message["params"]["capabilities"]["offsetEncoding"] = json!(["utf-16"]);
            message["params"]["initializationOptions"] = self.commands();
        }
        let uri = message["params"]["textDocument"]["uri"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let file = path_of(&uri).and_then(|p| below(&p, &self.sketch));
        let Some(file) = file else {
            out.clangd.push(message);
            return out;
        };
        let ino = is_ino(&file);
        match method.as_str() {
            "textDocument/didOpen" => {
                let text = message["params"]["textDocument"]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                self.docs.insert(file.clone(), Doc { uri, text });
                out.changed = true;
            }
            "textDocument/didChange" => {
                for change in message["params"]["contentChanges"].as_array().into_iter().flatten() {
                    self.change(&file, change);
                }
                out.changed = true;
            }
            "textDocument/didClose" => {
                self.docs.remove(&file);
                out.changed = true;
            }
            _ => {}
        }
        if ino && method.starts_with("textDocument/did") {
            out.clangd.extend(self.merge());
            return out;
        }
        let to = if ino {
            self.main.clone()
        } else {
            self.folder.join(&file)
        };
        message["params"]["textDocument"]["uri"] = json!(uri_of(&to));
        if ino && !self.places(&file, &method, &mut message) {
            // Not a place that clangd knows.
            out.editor
                .push(json!({ "jsonrpc": "2.0", "id": message["id"], "result": null }));
            return out;
        }
        if !message["id"].is_null() {
            self.asked.insert(message["id"].to_string(), Asked { file });
        }
        out.clangd.push(message);
        out
    }

    /// Changes the places in a question about an `.ino` file.
    fn places(&self, file: &str, method: &str, message: &mut Value) -> bool {
        let params = &mut message["params"];
        if method == "textDocument/formatting" {
            // Only this part of the merged file.
            let lines = self.docs.get(file).map_or(0, |d| d.text.lines().count());
            let (Some(first), Some(last)) = (self.merged_line(file, 0), self.merged_line(file, lines)) else {
                return false;
            };
            let place = |line: usize| json!({ "line": line, "character": 0 });
            params["range"] = json!({ "start": place(first), "end": place(last) });
            message["method"] = json!("textDocument/rangeFormatting");
            return true;
        }
        let mut good = true;
        let mut change = |place: &mut Value| match self.merged_line(file, number(&place["line"])) {
            Some(line) => place["line"] = json!(line),
            None => good = false,
        };
        if params["position"].is_object() {
            change(&mut params["position"]);
        }
        if params["range"].is_object() {
            change(&mut params["range"]["start"]);
            change(&mut params["range"]["end"]);
        }
        good
    }

    /// Changes our copy of a file as the user changed it.
    fn change(&mut self, file: &str, change: &Value) {
        let Some(doc) = self.docs.get_mut(file) else { return };
        let new = change["text"].as_str().unwrap_or_default();
        let range = &change["range"];
        if !range.is_object() {
            doc.text = new.into();
            return;
        }
        let place = |v: &Value| (number(&v["line"]), number(&v["character"]));
        let (start, end) = (place(&range["start"]), place(&range["end"]));
        let from = offset(&doc.text, start.0, start.1);
        let to = offset(&doc.text, end.0, end.1).max(from);
        doc.text.replace_range(from..to, new);
        // Declarations stay in front of the function that they were put in front of.
        let added = new.matches('\n').count();
        for i in self
            .insertions
            .iter_mut()
            .filter(|i| below(Path::new(&i.file), &self.sketch).as_deref() == Some(file))
        {
            let line = i.line - 1;
            if line > end.0 || (line == end.0 && end.1 == 0) {
                i.line = (line + added + start.0).saturating_sub(end.0) + 1;
            }
        }
    }

    /// `None` for what the editor need not know.
    pub fn take_clangd(&mut self, mut message: Value) -> Option<Value> {
        if message["method"].is_string() {
            // Errors come from our own builds, which use the real compiler. These only tell that the headers were read.
            let errors = message["method"] == "textDocument/publishDiagnostics";
            self.known |= errors;
            return (!errors).then_some(message);
        }
        if !self.known && message["result"]["items"].is_array() {
            // Until then clangd knows no names. The editor asks again if the list is not complete.
            message["result"]["isIncomplete"] = true.into();
        }
        if let Some(asked) = self.asked.remove(&message["id"].to_string())
            && !self.back(&mut message["result"], &asked.file)
        {
            message["result"] = Value::Null;
        }
        Some(message)
    }

    /// Changes places in an answer, and returns whether it still makes sense. `file` is the one asked about.
    fn back(&self, value: &mut Value, file: &str) -> bool {
        match value {
            Value::Array(all) => {
                all.retain_mut(|v| self.back(v, file));
                true
            }
            Value::Object(all) => {
                for (name, ranges) in [
                    ("uri", &["range"][..]),
                    ("targetUri", &["targetRange", "targetSelectionRange"][..]),
                ] {
                    let Some(path) = all.get(name).and_then(Value::as_str).and_then(path_of) else {
                        continue;
                    };
                    let Some(copy) = below(&path, &self.folder) else {
                        return true;
                    };
                    let mut original = copy;
                    if below(&self.main, &self.folder).is_some_and(|m| m == original) {
                        for range in ranges {
                            let Some((tab, mapped)) = all.get(*range).and_then(|r| self.range(r)) else {
                                return false;
                            };
                            original = tab;
                            all.insert((*range).into(), mapped);
                        }
                    }
                    let uri = self.docs.get(&original).map(|d| d.uri.clone());
                    let uri = uri.unwrap_or_else(|| uri_of(&self.sketch.join(&original)));
                    all.insert(name.into(), json!(uri));
                    return true;
                }
                let edit = all.contains_key("newText");
                let mut gone = Vec::new();
                for (key, v) in all.iter_mut() {
                    let good = if RANGES.contains(&key.as_str()) && v["start"].is_object() {
                        let mapped = if is_ino(file) {
                            self.range(v).filter(|(tab, _)| tab == file).map(|(_, r)| r)
                        } else {
                            Some(v.take())
                        };
                        let good = mapped.is_some();
                        *v = mapped.unwrap_or_default();
                        if edit && !good {
                            return false;
                        }
                        good
                    } else {
                        self.back(v, file)
                    };
                    if !good {
                        gone.push(key.clone());
                    }
                }
                for key in gone {
                    all.remove(&key);
                }
                true
            }
            _ => true,
        }
    }

    /// A range in the merged file as one in a tab.
    fn range(&self, range: &Value) -> Option<(String, Value)> {
        let place = |line: usize| self.lines.get(line).copied().flatten();
        let (first, last) = (number(&range["start"]["line"]), number(&range["end"]["line"]));
        let (tab, start) = place(first).or_else(|| {
            // Just behind the end of a tab.
            let (tab, line) = place(first.checked_sub(1)?)?;
            (number(&range["start"]["character"]) == 0).then_some((tab, line + 1))
        })?;
        let end = match place(last) {
            Some((t, line)) if t == tab => line,
            _ if number(&range["end"]["character"]) == 0 => place(last.checked_sub(1)?)
                .filter(|(t, _)| *t == tab)
                .map(|(_, line)| line + 1)?,
            _ => return None,
        };
        let mut mapped = range.clone();
        mapped["start"]["line"] = json!(start);
        mapped["end"]["line"] = json!(end);
        Some((self.tabs.get(tab)?.clone(), mapped))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Setup {
        root: PathBuf,
        translator: Translator,
    }

    impl Drop for Setup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    const MAIN: &str = "void setup() {}\nvoid loop() { blink(); }\n";

    /// A sketch with two tabs and a header. `blink` is declared in front of `setup`.
    fn setup(name: &str) -> Setup {
        let root = std::env::temp_dir().join(format!("bench-translate {name} {}", std::process::id()));
        let sketch = root.join("radar");
        fs::create_dir_all(&sketch).unwrap();
        fs::write(sketch.join("radar.ino"), MAIN).unwrap();
        fs::write(sketch.join("b.ino"), "void blink() {}\n").unwrap();
        fs::write(sketch.join("c.h"), "int x;\n").unwrap();
        let file = |n: &str| sketch.join(n).to_string_lossy().into_owned();
        let folder = root.join("copy");
        let reading = Reading {
            main: folder.join("radar.ino.cpp"),
            folder,
            insertions: vec![Insertion {
                file: file("radar.ino"),
                line: 1,
                text: "void blink();".into(),
                from: (file("b.ino"), 1),
            }],
            commands: Vec::new(),
        };
        let translator = Translator::new(&sketch, reading);
        Setup { root, translator }
    }

    impl Setup {
        fn uri(&self, file: &str) -> String {
            uri_of(&self.root.join("radar").join(file))
        }
        fn open(&mut self, file: &str, text: &str) -> Out {
            let uri = self.uri(file);
            self.translator.take_editor(
                json!({ "method": "textDocument/didOpen", "params": { "textDocument": { "uri": uri, "text": text } } }),
            )
        }
        fn edit(&mut self, file: &str, from: (usize, usize), to: (usize, usize), text: &str) -> Out {
            let place = |p: (usize, usize)| json!({ "line": p.0, "character": p.1 });
            let change = json!({ "range": { "start": place(from), "end": place(to) }, "text": text });
            let uri = self.uri(file);
            self.translator.take_editor(json!({ "method": "textDocument/didChange", "params": { "textDocument": { "uri": uri }, "contentChanges": [change] } }))
        }
        fn ask(&mut self, method: &str, file: &str, line: usize) -> Out {
            let uri = self.uri(file);
            self.translator.take_editor(json!({ "id": 7, "method": method, "params": { "textDocument": { "uri": uri }, "position": { "line": line, "character": 3 } } }))
        }
        /// The line of the merged file with this text.
        fn line(&self, text: &str) -> usize {
            self.translator
                .text
                .lines()
                .position(|l| l == text)
                .unwrap_or_else(|| panic!("{}", self.translator.text))
        }
    }

    fn range(line: usize) -> Value {
        json!({ "start": { "line": line, "character": 5 }, "end": { "line": line, "character": 10 } })
    }

    #[test]
    fn a_sketch_is_one_file_for_clangd() {
        let mut s = setup("merge");
        let out = s.open("radar.ino", MAIN);
        assert_eq!(out.clangd[0]["method"], "textDocument/didOpen");
        assert!(
            out.clangd[0]["params"]["textDocument"]["uri"]
                .as_str()
                .unwrap()
                .ends_with("copy/radar.ino.cpp")
        );
        // The other tab comes from the disk, so opening it unchanged changes nothing.
        assert!(s.translator.text.contains("void blink() {}"));
        assert!(s.open("b.ino", "void blink() {}\n").clangd.is_empty());

        let out = s.edit("radar.ino", (0, 0), (0, 0), "int a; // é\n");
        assert_eq!(out.clangd[0]["method"], "textDocument/didChange");
        assert!(
            out.changed
                && s.translator.docs["radar.ino"]
                    .text
                    .starts_with("int a; // é\nvoid setup")
        );
        // The declaration moved along with its function.
        assert!(s.line("int a; // é") < s.line("void blink();") && s.line("void blink();") < s.line("void setup() {}"));
        s.edit("radar.ino", (0, 0), (1, 0), "");
        assert_eq!(s.translator.insertions[0].line, 1);
        assert_eq!(s.translator.docs["radar.ino"].text, MAIN);
        s.edit("radar.ino", (0, 0), (9, 9), "");
        assert_eq!(s.translator.docs["radar.ino"].text, "");
    }

    #[test]
    fn places_are_changed_both_ways() {
        let mut s = setup("places");
        s.open("radar.ino", MAIN);
        let merged = s.line("void loop() { blink(); }");
        let out = s.ask("textDocument/definition", "radar.ino", 1);
        assert_eq!(out.clangd[0]["params"]["position"]["line"], merged);

        // Found in the other tab, in a header of the sketch, in the core and in a line that we added.
        let copy = s.translator.folder.clone();
        let main = uri_of(&copy.join("radar.ino.cpp"));
        let answer = json!({ "id": 7, "result": [
            { "uri": main, "range": range(s.line("void blink() {}")) },
            { "uri": uri_of(&copy.join("c.h")), "range": range(0) },
            { "uri": "file:///core/Arduino.h", "range": range(9) },
            { "uri": main, "range": range(s.line("void blink();")) },
        ] });
        let found = s.translator.take_clangd(answer).unwrap();
        let expected = json!([
            { "uri": s.uri("b.ino"), "range": range(0) },
            { "uri": s.uri("c.h"), "range": range(0) },
            { "uri": "file:///core/Arduino.h", "range": range(9) },
        ]);
        assert_eq!(found["result"], expected);
        assert!(s.ask("textDocument/hover", "gone.ino", 0).clangd.is_empty());
    }

    #[test]
    fn edits_outside_the_file_are_left_out() {
        let mut s = setup("edits");
        s.open("radar.ino", MAIN);
        let here = s.line("void loop() { blink(); }");
        s.ask("textDocument/completion", "radar.ino", 1);
        let answer = json!({ "id": 7, "result": { "isIncomplete": false, "items": [{
            "label": "blink", "textEdit": { "newText": "blink", "range": range(here) },
            "additionalTextEdits": [{ "newText": "#include <x>", "range": range(0) }, { "newText": "y", "range": range(here) }] }] } });
        let item = s.translator.take_clangd(answer).unwrap()["result"]["items"][0].take();
        assert_eq!(item["textEdit"]["range"], range(1));
        assert_eq!(
            item["additionalTextEdits"],
            json!([{ "newText": "y", "range": range(1) }])
        );
    }

    #[test]
    fn early_suggestions_are_not_final() {
        let mut s = setup("early");
        let answer = || json!({ "id": 7, "result": { "isIncomplete": false, "items": [] } });
        assert_eq!(
            s.translator.take_clangd(answer()).unwrap()["result"]["isIncomplete"],
            true
        );
        let errors = json!({ "method": "textDocument/publishDiagnostics", "params": {} });
        assert_eq!(s.translator.take_clangd(errors), None);
        assert_eq!(
            s.translator.take_clangd(answer()).unwrap()["result"]["isIncomplete"],
            false
        );
    }

    #[test]
    fn one_tab_is_formatted() {
        let mut s = setup("format");
        s.open("b.ino", "void blink() {}\n");
        let out = s.ask("textDocument/formatting", "b.ino", 0);
        let line = s.line("void blink() {}");
        assert_eq!(out.clangd[0]["method"], "textDocument/rangeFormatting");
        assert_eq!(
            out.clangd[0]["params"]["range"],
            json!({ "start": { "line": line, "character": 0 }, "end": { "line": line + 1, "character": 0 } })
        );
    }

    #[test]
    fn addresses_and_paths_fit() {
        let path = Path::new(if cfg!(windows) {
            "C:\\a b\\ü#.ino"
        } else {
            "/a b/ü#.ino"
        });
        assert!(uri_of(path).ends_with("a%20b/%C3%BC%23.ino"), "{}", uri_of(path));
        assert_eq!(path_of(&uri_of(path)).unwrap(), path);
        if cfg!(windows) {
            assert_eq!(
                path_of("file:///c%3A/A%20B/%C3%BC%23.ino")
                    .and_then(|p| below(&p, Path::new("C:\\a b")))
                    .unwrap(),
                "ü#.ino"
            );
        }
        assert_eq!(offset("aé😀b\ncd", 0, 4), "aé😀".len());
        assert_eq!(
            (offset("ab\ncd", 1, 9), offset("ab\ncd", 0, 9), offset("ab", 5, 0)),
            (5, 2, 2)
        );
    }
}
