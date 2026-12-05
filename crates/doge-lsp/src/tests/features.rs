use serde_json::{json, Value};

use super::*;

const UTILS: &str = "# Pads text.\nsuch pad much text, width = 4:\n    return text\nwow\nwow\n";
const MAIN: &str = "so utils\nso nerd\nsuch label = utils.pad(\"x\", width = 2)\nbark label + str(nerd.sqrt(4))\nwow\n";
const OTHER: &str = "so utils\nbark utils.pad(\"y\")\nwow\n";

/// A workspace with a module, two files importing it, and the main one open.
fn project(tag: &str) -> (Workspace, Client, String, String, String) {
    let workspace = Workspace::new(tag);
    let utils = workspace.file("utils.doge", UTILS);
    let main = workspace.file("main.doge", MAIN);
    let other = workspace.file("other.doge", OTHER);
    let client = Client::start(json!({}), Some(&workspace.root));
    client.open(&main, MAIN);
    (workspace, client, utils, main, other)
}

fn spots(locations: &Value) -> Vec<(String, u64, u64)> {
    let mut found: Vec<(String, u64, u64)> = locations
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|l| {
            let start = &l["range"]["start"];
            let uri = l["uri"].as_str().unwrap_or_default();
            let file = uri.rsplit('/').next().unwrap_or_default().to_string();
            (
                file,
                start["line"].as_u64().unwrap_or_default(),
                start["character"].as_u64().unwrap_or_default(),
            )
        })
        .collect();
    found.sort();
    found
}

fn spot(file: &str, line: u64, character: u64) -> (String, u64, u64) {
    (file.to_string(), line, character)
}

#[test]
fn completion_reads_a_utf16_cursor_past_an_astral_character() {
    let workspace = Workspace::new("completion");
    let main = workspace.file("main.doge", "");
    let mut client = Client::start(json!({}), None);
    client.open(&main, "so nerd\nbark \"🐶\" + nerd.\nwow\n");
    let items = client.at("textDocument/completion", &main, 1, 17, json!({}));
    let labels: Vec<&str> = items
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["label"].as_str())
        .collect();
    assert!(labels.contains(&"sqrt"), "{labels:?}");
    client.shutdown();
}

#[test]
fn completion_offers_user_modules_and_their_members() {
    let (workspace, mut client, _, main, _) = project("user-members");
    let labels = |items: Value| -> Vec<String> {
        items
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| item["label"].as_str().map(str::to_string))
            .collect()
    };
    let members = client.at("textDocument/completion", &main, 2, 19, json!({}));
    assert_eq!(labels(members), ["pad"]);
    let scratch = workspace.file("scratch.doge", "");
    client.open(&scratch, "so \nwow\n");
    let modules = labels(client.at("textDocument/completion", &scratch, 0, 3, json!({})));
    for name in ["nerd", "main", "other", "utils"] {
        assert!(modules.contains(&name.to_string()), "{modules:?}");
    }
    assert!(!modules.contains(&"scratch".to_string()));
    client.shutdown();
}

#[test]
fn hover_shows_user_signatures_with_docs_and_stdlib_text() {
    let (_workspace, mut client, _, main, _) = project("hover");
    let pad = client.at("textDocument/hover", &main, 2, 20, json!({}));
    assert_eq!(pad["contents"]["kind"], "markdown");
    assert_eq!(
        pad["contents"]["value"],
        "```doge\nsuch pad much text, width = 4\n```\n\nPads text."
    );
    assert_eq!(pad["range"]["start"], json!({ "line": 2, "character": 19 }));
    let sqrt = client.at("textDocument/hover", &main, 3, 24, json!({}));
    let text = sqrt["contents"]["value"].as_str().unwrap_or_default();
    assert!(
        text.starts_with("```doge\nnerd.sqrt(x)\n```\n\nreturns `Float`"),
        "{text}"
    );
    let nothing = client.at("textDocument/hover", &main, 4, 0, json!({}));
    assert!(nothing.is_null());
    client.shutdown();
}

#[test]
fn definition_jumps_into_the_imported_file_and_to_a_module() {
    let (_workspace, mut client, utils, main, _) = project("definition");
    let pad = client.at("textDocument/definition", &main, 2, 20, json!({}));
    assert_eq!(pad["uri"], utils.as_str());
    assert_eq!(pad["range"]["start"], json!({ "line": 1, "character": 5 }));
    let module = client.at("textDocument/definition", &main, 2, 15, json!({}));
    assert_eq!(module["uri"], utils.as_str());
    assert_eq!(
        module["range"]["start"],
        json!({ "line": 0, "character": 0 })
    );
    let builtin = client.at("textDocument/definition", &main, 3, 15, json!({}));
    assert!(builtin.is_null());
    client.shutdown();
}

#[test]
fn references_cover_every_workspace_file_that_imports_the_module() {
    let (_workspace, mut client, _, main, _) = project("references");
    let context = json!({ "context": { "includeDeclaration": true } });
    let found = client.at("textDocument/references", &main, 2, 20, context);
    assert_eq!(
        spots(&found),
        vec![
            spot("main.doge", 2, 19),
            spot("other.doge", 1, 11),
            spot("utils.doge", 1, 5),
        ]
    );
    let without = json!({ "context": { "includeDeclaration": false } });
    let uses = client.at("textDocument/references", &main, 2, 20, without);
    assert_eq!(spots(&uses).len(), 2);
    client.shutdown();
}

#[test]
fn rename_edits_every_file_including_keyword_arguments() {
    let (_workspace, mut client, _, main, _) = project("rename");
    let prepared = client.at("textDocument/prepareRename", &main, 2, 31, json!({}));
    assert_eq!(prepared["placeholder"], "width");
    let edit = client.at(
        "textDocument/rename",
        &main,
        2,
        31,
        json!({ "newName": "size" }),
    );
    let changes = edit["changes"].as_object().expect("changes");
    let mut edited: Vec<(String, u64, u64)> = Vec::new();
    for (uri, edits) in changes {
        let file = uri.rsplit('/').next().unwrap_or_default();
        for edit in edits.as_array().into_iter().flatten() {
            assert_eq!(edit["newText"], "size");
            let start = &edit["range"]["start"];
            edited.push(spot(
                file,
                start["line"].as_u64().unwrap_or_default(),
                start["character"].as_u64().unwrap_or_default(),
            ));
        }
    }
    edited.sort();
    assert_eq!(
        edited,
        vec![spot("main.doge", 2, 28), spot("utils.doge", 1, 20)]
    );
    client.shutdown();
}

#[test]
fn rename_refuses_builtins_stdlib_imports_and_conflicts() {
    let (_workspace, mut client, _, main, _) = project("refuse");
    for (line, character, refusal) in [
        (3, 15, "it is a builtin"),
        (3, 24, "it is part of the standard library"),
        (0, 4, "rename the file or the dependency instead"),
    ] {
        let refused = client.at(
            "textDocument/prepareRename",
            &main,
            line,
            character,
            json!({}),
        );
        assert_eq!(refused["code"], lsp_server::ErrorCode::RequestFailed as i32);
        let message = refused["error"].as_str().unwrap_or_default();
        assert!(message.contains(refusal), "{message}");
    }
    let clash = client.at(
        "textDocument/rename",
        &main,
        2,
        6,
        json!({ "newName": "utils" }),
    );
    assert_eq!(
        clash["error"],
        "doge cannot rename label to utils: utils is already defined here"
    );
    client.shutdown();
}

const SHADOWED: &str =
    "such total = 1\nsuch f much n:\n    return n + total\nwow\nbark total\nwow\n";

#[test]
fn navigation_follows_the_resolver_through_shadowing() {
    let workspace = Workspace::new("shadowed");
    let main = workspace.file("main.doge", SHADOWED);
    let mut client = Client::start(json!({}), Some(&workspace.root));
    client.open(&main, SHADOWED);
    let marks: Vec<(u64, u64, u64)> = client
        .at("textDocument/documentHighlight", &main, 4, 6, json!({}))
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|h| {
            let start = &h["range"]["start"];
            (
                start["line"].as_u64().unwrap_or_default(),
                start["character"].as_u64().unwrap_or_default(),
                h["kind"].as_u64().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(marks, vec![(0, 5, 3), (2, 15, 2), (4, 5, 2)]);
    let global = client.at("textDocument/definition", &main, 2, 16, json!({}));
    assert_eq!(
        global["range"]["start"],
        json!({ "line": 0, "character": 5 })
    );
    let param = client.at("textDocument/definition", &main, 2, 11, json!({}));
    assert_eq!(
        param["range"]["start"],
        json!({ "line": 1, "character": 12 })
    );
    let capture = client.at(
        "textDocument/rename",
        &main,
        2,
        11,
        json!({ "newName": "total" }),
    );
    assert_eq!(
        capture["error"],
        "doge cannot rename n to total: the use of total on line 3 would then mean the renamed n"
    );
    client.shutdown();
}

#[test]
fn document_symbols_outline_the_file() {
    let workspace = Workspace::new("symbols");
    let text = "so LIMIT = 3\nmany Shibe:\n    such speak:\n        bark \"bork\"\n    wow\nwow\nsuch count = 1\nwow\n";
    let main = workspace.file("main.doge", text);
    let mut client = Client::start(json!({}), None);
    client.open(&main, text);
    let response = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": main } }),
    );
    let symbols = response.result.expect("symbols");
    let names: Vec<(&str, u64)> = symbols
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            (
                s["name"].as_str().unwrap_or_default(),
                s["kind"].as_u64().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(names, vec![("LIMIT", 14), ("Shibe", 5), ("count", 13)]);
    let shibe = &symbols[1];
    assert_eq!(shibe["range"]["end"], json!({ "line": 5, "character": 3 }));
    assert_eq!(
        shibe["selectionRange"]["start"],
        json!({ "line": 1, "character": 5 })
    );
    assert_eq!(shibe["children"][0]["name"], "speak");
    assert_eq!(shibe["children"][0]["kind"], 6);
    client.shutdown();
}

#[test]
fn formatting_replaces_the_document_with_doge_fmt_output() {
    let workspace = Workspace::new("format");
    let text = "such x=1\nbark x\nwow\n";
    let main = workspace.file("main.doge", text);
    let mut client = Client::start(json!({}), None);
    client.open(&main, text);
    let edits = client.request(
        "textDocument/formatting",
        json!({ "textDocument": { "uri": main }, "options": { "tabSize": 4, "insertSpaces": true } }),
    );
    let edits = edits.result.expect("edits");
    assert_eq!(
        edits[0]["newText"],
        doge_compiler::format("main.doge", text).expect("formats")
    );
    assert_eq!(
        edits[0]["range"]["end"],
        json!({ "line": 3, "character": 0 })
    );
    client.open(&main, "such x = (\nwow\n");
    let broken = client.request(
        "textDocument/formatting",
        json!({ "textDocument": { "uri": main }, "options": { "tabSize": 4, "insertSpaces": true } }),
    );
    assert_eq!(broken.result, Some(Value::Null));
    client.shutdown();
}
