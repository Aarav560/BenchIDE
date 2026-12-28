//! The `key=value` files that describe platforms, boards and libraries, and the recipes in them.

use std::collections::HashMap;

/// Properties in the order of the file: the first option in a board's menu is its default.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Map {
    order: Vec<String>,
    values: HashMap<String, String>,
}

const SYSTEMS: [&str; 3] = [".linux", ".windows", ".macosx"];

fn system() -> &'static str {
    match std::env::consts::OS {
        "windows" => ".windows",
        "macos" => ".macosx",
        _ => ".linux",
    }
}

impl Map {
    /// Reads a file's text. `key.windows` replaces `key` on Windows, and so on.
    pub fn parse(text: &str) -> Map {
        let mut map = Map::default();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                map.set(key.trim(), value.trim());
            }
        }
        for key in map.order.clone() {
            if let Some(base) = key.strip_suffix(system())
                && let Some(value) = map.get(&key).map(String::from)
            {
                map.set(base, value);
            }
        }
        map
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /// An absent property counts as an empty one.
    pub fn text(&self, key: &str) -> &str {
        self.get(key).unwrap_or_default()
    }

    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        if self.values.insert(key.to_string(), value.into()).is_none() {
            self.order.push(key.to_string());
        }
    }

    pub fn add(&mut self, key: &str, value: impl Into<String>) {
        if !self.values.contains_key(key) {
            self.set(key, value);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.order.iter().map(|k| (k.as_str(), self.text(k)))
    }

    pub fn merge(&mut self, other: &Map) {
        for (key, value) in other.iter() {
            self.set(key, value);
        }
    }

    /// The properties below `prefix`, without it.
    pub fn below(&self, prefix: &str) -> Map {
        let mut map = Map::default();
        for (key, value) in self.iter() {
            if let Some(rest) = key.strip_prefix(prefix).and_then(|k| k.strip_prefix('.')) {
                map.set(rest, value);
            }
        }
        map
    }

    /// Recipes such as `recipe.hooks.prebuild.1.pattern`, sorted by name as the specification asks.
    pub fn recipes(&self, prefix: &str) -> Vec<&str> {
        let mut keys: Vec<&str> = self
            .order
            .iter()
            .filter(|k| {
                let middle = k.strip_prefix(prefix).and_then(|k| k.strip_suffix(".pattern"));
                middle.is_some_and(|m| !m.is_empty())
            })
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        keys.iter().map(|k| self.text(k)).filter(|v| !v.is_empty()).collect()
    }

    /// Fills in every `{name}`, also names made of names. One that is unknown stays.
    pub fn expand(&self, text: &str) -> String {
        let mut text = text.to_string();
        // Real platforms need a few rounds. The limit stops a name that refers to itself.
        for _ in 0..10 {
            let (out, changed) = names(&text, |name| self.get(name));
            text = out;
            if !changed {
                break;
            }
        }
        text
    }

    /// The arguments of a recipe, ready to run. Unknown names become nothing.
    pub fn command(&self, recipe: &str) -> Vec<String> {
        split(&names(&self.expand(recipe), |_| Some("")).0)
    }
}

/// Replaces each innermost `{name}` for which there is a value.
fn names<'a>(text: &str, value: impl Fn(&str) -> Option<&'a str>) -> (String, bool) {
    let (mut out, mut open, mut changed) = (String::with_capacity(text.len()), None, false);
    for c in text.chars() {
        out.push(c);
        match c {
            '{' => open = Some(out.len() - 1),
            '}' => {
                if let Some(start) = open.take()
                    && let Some(value) = value(&out[start + 1..out.len() - 1])
                {
                    out.truncate(start);
                    out.push_str(value);
                    changed = true;
                }
            }
            _ => {}
        }
    }
    (out, changed)
}

/// Splits a command line. A quote counts only where an argument begins, and ends where a word ends with the same quote:
/// `-DNAME="x"` keeps its quotes, and `"-DNAME="x y""` becomes `-DNAME="x y"`.
pub fn split(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut open: Option<(char, String)> = None;
    for word in line.split([' ', '\t', '\r', '\n']) {
        let (quote, mut argument) = match open.take() {
            Some((quote, mut argument)) => {
                argument.push(' ');
                argument.push_str(word);
                (quote, argument)
            }
            None => match word.chars().next() {
                Some(quote @ ('"' | '\'')) => (quote, word[1..].to_string()),
                Some(_) => {
                    out.push(word.to_string());
                    continue;
                }
                None => continue,
            },
        };
        if argument.ends_with(quote) {
            argument.pop();
            // An empty argument is a flag that was left out.
            if !argument.is_empty() {
                out.push(argument);
            }
        } else {
            open = Some((quote, argument));
        }
    }
    out.extend(open.map(|(_, argument)| argument));
    out
}

/// Whether a property only holds on another system.
pub fn foreign(key: &str) -> bool {
    SYSTEMS.iter().any(|s| key.ends_with(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_files_and_picks_this_system() {
        let map = Map::parse("\u{feff}# note\r\n a = 1 = 2 \r\n\nb=x\nb.linux=l\nb.windows=w\nb.macosx=m\nnothing\n");
        assert_eq!((map.get("a"), map.get("nothing")), (Some("1 = 2"), None));
        assert_eq!(map.get("b"), map.get(&format!("b{}", system())));
        assert_eq!(map.iter().next(), Some(("a", "1 = 2")));
    }

    #[test]
    fn expands_names_made_of_names() {
        let map = Map::parse("mcu=esp32\ntool.esp32-libs=/libs\npath={tool.{mcu}-libs}/x\nself={self}!\n");
        assert_eq!(map.expand("{path} {gone}"), "/libs/x {gone}");
        assert_eq!(map.command("a {gone} \"{gone}\" {path}"), ["a", "/libs/x"]);
        assert!(map.expand("{self}").len() < 40);
    }

    #[test]
    fn splits_like_the_platforms_expect() {
        assert_eq!(
            split(r#""/a b/gcc" -DX="y" '-DU="A B"' "-I/c d""#),
            ["/a b/gcc", r#"-DX="y""#, r#"-DU="A B""#, "-I/c d"]
        );
        // An ESP32 hook: a quoted script with quotes inside.
        assert_eq!(
            split(r#"bash -c "[ ! -f "/p"/x.csv ] || cp "/p"/x.csv "/b"/p.csv""#),
            ["bash", "-c", r#"[ ! -f "/p"/x.csv ] || cp "/p"/x.csv "/b"/p.csv"#]
        );
        assert_eq!(split("sh -c \": > '/f'\""), ["sh", "-c", ": > '/f'"]);
    }

    #[test]
    fn recipes_come_sorted() {
        let map = Map::parse("h.2.pattern=b\nh.1.pattern=a\nh.3.pattern=\nh.1.pattern_args=no\nh.pattern=no\n");
        assert_eq!(map.recipes("h."), ["a", "b"]);
    }
}
