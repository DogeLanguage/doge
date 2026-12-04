use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde_json::json;

use super::*;

fn change(client: &Client, uri: &str, version: i32, text: &str) {
    client.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": uri, "version": version },
            "contentChanges": [{ "text": text }],
        }),
    );
}

#[test]
fn a_diagnostic_carries_its_full_range_code_severity_and_hint() {
    let workspace = Workspace::new("diag");
    let main = workspace.file("main.doge", "");
    let mut client = Client::start(json!({}), None);
    client.open(&main, "bark \"🐶\" + nmae\nwow\n");
    let diagnostics = client.diagnostics(&main).expect("published");
    assert_eq!(diagnostics.len(), 1);
    let diag = &diagnostics[0];
    assert_eq!(
        diag["range"]["start"],
        json!({ "line": 0, "character": 12 })
    );
    assert_eq!(diag["range"]["end"], json!({ "line": 0, "character": 16 }));
    assert_eq!(diag["severity"], 1);
    assert_eq!(diag["code"], "E0301");
    assert_eq!(diag["source"], "doge");
    let message = diag["message"].as_str().unwrap_or_default();
    assert!(message.contains("\n\nsuch fix: "), "{message}");
    client.shutdown();
}

#[test]
fn a_label_becomes_related_information() {
    let workspace = Workspace::new("related");
    let text = "such greet:\n    return 1\nwow\nsuch greet:\n    return 2\nwow\nwow\n";
    let main = workspace.file("main.doge", text);
    let mut client = Client::start(json!({}), None);
    client.open(&main, text);
    let diagnostics = client.diagnostics(&main).expect("published");
    let related = &diagnostics[0]["relatedInformation"][0];
    assert_eq!(related["message"], "first defined here");
    assert_eq!(related["location"]["uri"], main);
    assert_eq!(related["location"]["range"]["start"]["line"], 0);
    client.shutdown();
}

#[test]
fn unused_and_unreachable_code_is_a_faded_warning() {
    let workspace = Workspace::new("unnecessary");
    let text =
        "so nerd\nsuch f:\n    such spare = 1\n    return 1\n    bark 2\nwow\nbark f()\nwow\n";
    let main = workspace.file("main.doge", text);
    let mut client = Client::start(json!({}), None);
    client.open(&main, text);
    let diagnostics = client.diagnostics(&main).expect("published");
    let mut codes: Vec<&str> = diagnostics
        .iter()
        .map(|diag| diag["code"].as_str().unwrap_or_default())
        .collect();
    codes.sort_unstable();
    assert_eq!(codes, ["W0301", "W0302", "W0601"], "{diagnostics:?}");
    for diag in &diagnostics {
        assert_eq!(diag["severity"], 2, "{diag}");
        assert_eq!(diag["tags"], json!([1]), "{diag}");
    }
    client.shutdown();
}

#[test]
fn deep_nesting_is_a_diagnostic_and_the_server_survives() {
    let workspace = Workspace::new("deep");
    let main = workspace.file("main.doge", "");
    let mut client = Client::start(json!({}), None);
    let deep = format!("bark {}1{}\nwow\n", "(".repeat(5000), ")".repeat(5000));
    client.open(&main, &deep);
    let diagnostics = client.diagnostics(&main).expect("published");
    assert!(diagnostics[0]["message"]
        .as_str()
        .is_some_and(|m| m.starts_with("very deep. much nest.")));
    client.shutdown();
}

#[test]
fn an_error_in_an_imported_file_is_published_on_that_file_and_cleared_when_fixed() {
    let workspace = Workspace::new("imports");
    let utils = workspace.file("lib/utils.doge", "such pad:\n    return nope\nwow\nwow\n");
    let main = workspace.file(
        "main.doge",
        "so \"lib/../lib/utils.doge\"\nbark utils.pad()\nwow\n",
    );
    let mut client = Client::start(json!({}), None);
    client.open(
        &main,
        "so \"lib/../lib/utils.doge\"\nbark utils.pad()\nwow\n",
    );
    let on_utils = client.diagnostics(&utils).expect("published on the module");
    assert_eq!(on_utils[0]["code"], "E0301");
    assert_eq!(on_utils[0]["range"]["start"]["line"], 1);
    assert_eq!(client.diagnostics(&main), Some(Vec::new()));

    client.open(&utils, "such pad:\n    return nope\nwow\nwow\n");
    change(&client, &utils, 2, "such pad:\n    return 1\nwow\nwow\n");
    assert_eq!(client.diagnostics(&utils), Some(Vec::new()));
    change(&client, &utils, 3, "such other:\n    return 1\nwow\nwow\n");
    let on_main = client.diagnostics(&main).expect("main is checked again");
    assert_eq!(on_main[0]["code"], "E0611");
    client.shutdown();
}

#[test]
fn incremental_changes_apply_in_utf16_columns() {
    let workspace = Workspace::new("incremental");
    let main = workspace.file("main.doge", "");
    let mut client = Client::start(json!({}), None);
    client.open(&main, "bark \"🐶\" + nmae\nwow\n");
    client.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": main, "version": 2 },
            "contentChanges": [{
                "range": { "start": { "line": 0, "character": 12 }, "end": { "line": 0, "character": 16 } },
                "text": "\"x\"",
            }],
        }),
    );
    assert_eq!(client.diagnostics(&main), Some(Vec::new()));
    let formatted = client.request(
        "textDocument/formatting",
        json!({ "textDocument": { "uri": main }, "options": { "tabSize": 4, "insertSpaces": true } }),
    );
    assert_eq!(formatted.result, Some(json!([])));
    client.shutdown();
}

/// A git dependency that is only on disk once fetched, which takes a while.
struct SlowGit {
    fetched: AtomicBool,
    entry: PathBuf,
}

impl Dependencies for SlowGit {
    fn resolve(&self, root: &Path) -> Resolution {
        if self.fetched.load(Ordering::SeqCst) {
            Resolution::Ready(self.map(root))
        } else {
            Resolution::NotFetched
        }
    }

    fn fetch(&self, root: &Path) -> Result<DependencyMap, Diagnostic> {
        std::thread::sleep(Duration::from_millis(200));
        self.fetched.store(true, Ordering::SeqCst);
        Ok(self.map(root))
    }
}

impl SlowGit {
    fn map(&self, root: &Path) -> DependencyMap {
        let mut map = DependencyMap::new();
        let aliases = [("greet".to_string(), self.entry.clone())].into();
        map.insert(
            root.to_path_buf(),
            doge_compiler::ResolvedPackage {
                aliases,
                from_git: false,
                shown_as: String::new(),
            },
        );
        map
    }
}

#[test]
fn a_missing_git_dependency_is_fetched_in_the_background_with_progress() {
    let workspace = Workspace::new("fetch");
    workspace.file(
        "doge.toml",
        "[package]\nname = \"pup\"\nversion = \"0.1.0\"\n\n[dependencies]\ngreet = { git = \"https://example.com/greet\" }\n",
    );
    workspace.file(
        "cache/greet/main.doge",
        "such hello:\n    return 1\nwow\nwow\n",
    );
    let text = "so greet\nbark greet.hello()\nwow\n";
    let main = workspace.file("main.doge", text);
    let git = Arc::new(SlowGit {
        fetched: AtomicBool::new(false),
        entry: workspace.root.join("cache/greet/main.doge"),
    });
    let mut client = Client::with(json!({ "window": { "workDoneProgress": true } }), None, git);
    client.open(&main, text);
    let started = std::time::Instant::now();
    let hover = client.at("textDocument/hover", &main, 1, 6, json!({}));
    assert!(hover.is_null(), "{hover}");
    assert!(
        started.elapsed() < Duration::from_millis(200),
        "the loop waited on the fetch"
    );
    assert_eq!(client.diagnostics(&main), None);
    let published = client.wait_for(|n| {
        n.method == "textDocument/publishDiagnostics" && n.params["uri"] == main.as_str()
    });
    assert_eq!(published.params["diagnostics"], json!([]));
    let kinds: Vec<String> = client
        .notifications
        .iter()
        .filter(|n| n.method == "$/progress")
        .map(|n| {
            n.params["value"]["kind"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(kinds, vec!["begin", "end"]);
    assert!(client
        .server_requests
        .iter()
        .any(|r| r.method == "window/workDoneProgress/create"));
    let hover = client.at("textDocument/hover", &main, 1, 13, json!({}));
    assert!(hover["contents"]["value"]
        .as_str()
        .is_some_and(|v| v.contains("such hello")));
    client.shutdown();
}
