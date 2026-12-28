//! Prints what is suggested at places in a sketch, to compare it with other language servers:
//! `suggest <clangd> <settings file> <board> <sketch folder> '[[line, character], ...]'`.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

#[tokio::main]
async fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let [clangd, config, fqbn, folder, places] = &words[..] else {
        return eprintln!("Five words are needed; see the top of this file.");
    };
    let began = Instant::now();
    let folder = Path::new(folder);
    let name = folder.file_name().unwrap().to_string_lossy();
    let file = folder.join(format!("{name}.ino"));
    let address = |p: &Path| {
        format!(
            "file:///{}",
            p.display().to_string().replace('\\', "/").trim_start_matches('/')
        )
    };
    let uri = address(&file);
    let catalog = bench_build::open(Some(Path::new(config)), &[]).unwrap();
    let (answers, mut inbox) = tokio::sync::mpsc::unbounded_channel();
    let send = move |m| answers.send(m).is_ok();
    let server = bench_build::LanguageServer::start(Path::new(clangd), "", &catalog, fqbn, folder, send)
        .await
        .unwrap();
    let tell = |message: Value| server.send(&message.to_string()).unwrap();
    let root = address(folder);
    tell(
        json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"processId": null, "rootUri": root, "capabilities": {}}}),
    );
    let text = std::fs::read_to_string(&file).unwrap();
    let document = json!({"uri": uri, "languageId": "cpp", "version": 1, "text": text});
    let mut lists: Vec<Vec<String>> = Vec::new();
    let places: Vec<(u32, u32)> = serde_json::from_str(places).unwrap();
    while let Some(message) = inbox.recv().await {
        let message: Value = serde_json::from_str(&message).unwrap();
        if message["id"] == 0 {
            tell(json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}));
            tell(json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {"textDocument": document}}));
        } else if message["result"]["isIncomplete"] == false
            || message["result"]["items"].as_array().is_some_and(|i| i.len() >= 100)
        {
            if lists.is_empty() {
                eprintln!("first answer {:.1} s", began.elapsed().as_secs_f32());
            }
            let items = message["result"]["items"].as_array().unwrap().iter();
            let mut names: Vec<String> = items
                .map(|i| {
                    i["label"]
                        .as_str()
                        .unwrap()
                        .trim()
                        .trim_start_matches('•')
                        .trim()
                        .to_string()
                })
                .collect();
            names.sort();
            names.dedup();
            lists.push(names);
        } else if message["result"].is_object() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let Some((line, character)) = places.get(lists.len()) else {
            break;
        };
        let place = json!({"textDocument": {"uri": uri}, "position": {"line": line, "character": character}});
        tell(json!({"jsonrpc": "2.0", "id": 1, "method": "textDocument/completion", "params": place}));
    }
    println!("{}", json!(lists));
}
