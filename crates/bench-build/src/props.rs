use std::collections::HashMap;

/// The build's own properties, such as `upload.tool`. Offsets and file names come from here, never from constants.
#[derive(Debug, Clone, Default)]
pub struct Properties(HashMap<String, String>);

impl Properties {
    #[cfg(test)]
    pub(crate) fn new(lines: &[String]) -> Self {
        Properties(
            lines
                .iter()
                .filter_map(|l| l.split_once('='))
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        )
    }

    pub(crate) fn from_pairs<'a>(pairs: impl Iterator<Item = (&'a str, &'a str)>) -> Self {
        Properties(pairs.map(|(k, v)| (k.to_string(), v.to_string())).collect())
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    pub(crate) fn keys(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    /// The arguments the platform would hand to its serial upload tool, with every known name filled in.
    pub fn upload_arguments(&self) -> Option<String> {
        let tool = self
            .get("upload.tool.serial")
            .or_else(|| self.get("upload.tool.default"))
            .or_else(|| self.get("upload.tool"))?;
        // Inside a tool's own settings, short names such as {cmd} mean the tool's.
        let tool = format!("tools.{}.", tool.rsplit(':').next()?);
        let pattern = self
            .get(&format!("{tool}upload.pattern_args"))
            .or_else(|| self.get(&format!("{tool}upload.pattern")))?;
        Some(self.expand(pattern, &tool))
    }

    fn expand(&self, text: &str, tool: &str) -> String {
        let mut text = text.to_string();
        // A few rounds are enough for real platforms, and a limit stops names that refer to themselves.
        for _ in 0..10 {
            let mut out = String::with_capacity(text.len());
            let mut rest = text.as_str();
            let mut changed = false;
            while let Some((before, after)) = rest.split_once('{') {
                out.push_str(before);
                let Some((name, tail)) = after.split_once('}') else {
                    out.push('{');
                    rest = after;
                    continue;
                };
                out.push_str(
                    self.get(&format!("{tool}{name}"))
                        .or_else(|| self.get(name))
                        .unwrap_or_default(),
                );
                changed = true;
                rest = tail;
            }
            out.push_str(rest);
            text = out;
            if !changed {
                break;
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn properties(lines: &[&str]) -> Properties {
        Properties::new(&lines.iter().map(|l| l.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn fills_in_upload_arguments() {
        let p = properties(&[
            "upload.tool.serial=esp32:esptool_py",
            "build.path=/tmp/a b",
            "build.bootloader_addr=0x1000",
            "tools.esptool_py.upload.pattern_args=--port \"{serial.port}\" write-flash {build.bootloader_addr} \"{build.path}/{name}.bin\"",
            "tools.esptool_py.name=boot",
            "name=wrong",
        ]);
        assert_eq!(
            p.upload_arguments().unwrap(),
            "--port \"\" write-flash 0x1000 \"/tmp/a b/boot.bin\""
        );
    }

    #[test]
    fn a_name_that_contains_itself_does_not_hang() {
        let p = properties(&["upload.tool=t", "tools.t.upload.pattern={a}", "a={a}{a"]);
        assert!(p.upload_arguments().is_some());
    }
}
