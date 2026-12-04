use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{json, Value};

use super::*;

fn literal_support(extra: Value) -> Value {
    let mut capabilities = json!({ "textDocument": { "codeAction": {
        "codeActionLiteralSupport": { "codeActionKind": { "valueSet": ["quickfix"] } },
    } } });
    if let (Some(base), Some(extra)) = (capabilities.as_object_mut(), extra.as_object()) {
        base.extend(extra.clone());
    }
    capabilities
}

/// The code actions for `uri` between `from` and `to` (line, character pairs).
fn actions(
    client: &mut Client,
    uri: &str,
    from: (u32, u32),
    to: (u32, u32),
    only: Option<&[&str]>,
) -> Vec<Value> {
    let mut context = json!({ "diagnostics": [] });
    if let Some(only) = only {
        context["only"] = json!(only);
    }
    let response = client.request(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": uri },
            "range": {
                "start": { "line": from.0, "character": from.1 },
                "end": { "line": to.0, "character": to.1 },
            },
            "context": context,
        }),
    );
    assert!(response.error.is_none(), "{:?}", response.error);
    response
        .result
        .and_then(|result| result.as_array().cloned())
        .unwrap_or_default()
}

/// The one edit `action` makes to `uri`.
fn edit_of<'a>(action: &'a Value, uri: &str) -> &'a Value {
    let edits = action["edit"]["changes"][uri]
        .as_array()
        .expect("edits for the file");
    assert_eq!(edits.len(), 1, "{action}");
    &edits[0]
}

fn range(start: (u32, u32), end: (u32, u32)) -> Value {
    json!({
        "start": { "line": start.0, "character": start.1 },
        "end": { "line": end.0, "character": end.1 },
    })
}

#[test]
fn quick_fixes_are_offered_to_clients_that_take_code_action_literals() {
    let literal = Client::start(literal_support(json!({})), None);
    assert_eq!(
        literal.initialize_result["capabilities"]["codeActionProvider"],
        json!({ "codeActionKinds": ["quickfix"] })
    );
    literal.shutdown();
    let plain = Client::start(json!({}), None);
    assert!(plain.initialize_result["capabilities"]
        .get("codeActionProvider")
        .is_none());
    plain.shutdown();
}

#[test]
fn a_did_you_mean_fix_is_a_preferred_quick_fix_linked_to_its_diagnostic() {
    let text = "such name = \"doge\"\nbark \"🐶\" + nmae\nwow\n";
    let general = json!({ "general": { "positionEncodings": ["utf-8"] } });
    for (capabilities, start) in [
        (literal_support(json!({})), 12),
        (literal_support(general), 14),
    ] {
        let workspace = Workspace::new("action-typo");
        let main = workspace.file("main.doge", text);
        let mut client = Client::start(capabilities, None);
        client.open(&main, text);
        let diagnostics = client.diagnostics(&main).expect("published");
        let found = actions(&mut client, &main, (1, start + 2), (1, start + 2), None);
        assert_eq!(found.len(), 1, "{found:?}");
        let action = &found[0];
        assert_eq!(action["title"], "Replace `nmae` with `name`");
        assert_eq!(action["kind"], "quickfix");
        assert_eq!(action["isPreferred"], true);
        assert_eq!(action["diagnostics"], json!([diagnostics[0].clone()]));
        assert_eq!(action["diagnostics"][0]["code"], "E0301");
        let edit = edit_of(action, &main);
        assert_eq!(edit["range"], range((1, start), (1, start + 4)));
        assert_eq!(edit["newText"], "name");
        client.shutdown();
    }
}

#[test]
fn an_unused_import_and_an_unused_variable_get_their_fixes() {
    let text = "so nerd\nso hunt\nsuch f:\n    such x = 1\n    return hunt.test(\"a\", \"a\")\nwow\nbark f()\nwow\n";
    let workspace = Workspace::new("action-unused");
    let main = workspace.file("main.doge", text);
    let mut client = Client::start(literal_support(json!({})), None);
    client.open(&main, text);
    let import = actions(&mut client, &main, (0, 0), (0, 0), None);
    assert_eq!(import.len(), 1, "{import:?}");
    assert_eq!(import[0]["title"], "Remove `so nerd`");
    let edit = edit_of(&import[0], &main);
    assert_eq!(edit["range"], range((0, 0), (1, 0)));
    assert_eq!(edit["newText"], "");
    let variable = actions(&mut client, &main, (3, 9), (3, 10), None);
    assert_eq!(variable.len(), 1, "{variable:?}");
    assert_eq!(variable[0]["title"], "Replace `x` with `_x`");
    let edit = edit_of(&variable[0], &main);
    assert_eq!(edit["range"], range((3, 9), (3, 10)));
    assert_eq!(edit["newText"], "_x");
    client.shutdown();
}

#[test]
fn a_deprecated_member_call_is_struck_through_and_rewritten() {
    let text = "so strings\nbark strings.beeg(\"a\")\nwow\n";
    let workspace = Workspace::new("action-deprecated");
    let main = workspace.file("main.doge", text);
    let mut client = Client::start(literal_support(json!({})), None);
    client.open(&main, text);
    let diagnostics = client.diagnostics(&main).expect("published");
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0]["code"], "W0602");
    assert_eq!(diagnostics[0]["tags"], json!([2]));
    let fix = actions(&mut client, &main, (1, 5), (1, 5), None);
    assert_eq!(fix.len(), 1, "{fix:?}");
    assert_eq!(
        fix[0]["title"],
        "Replace `strings.beeg(\"a\")` with `\"a\".upper()`"
    );
    let edit = edit_of(&fix[0], &main);
    assert_eq!(edit["range"], range((1, 5), (1, 22)));
    assert_eq!(edit["newText"], "\"a\".upper()");
    client.shutdown();
}

#[test]
fn code_actions_answer_only_the_requested_range_and_kinds() {
    let text = "such name = \"doge\"\nbark nmae\nbark nmae\nwow\n";
    let workspace = Workspace::new("action-range");
    let main = workspace.file("main.doge", text);
    let mut client = Client::start(literal_support(json!({})), None);
    client.open(&main, text);
    assert!(actions(&mut client, &main, (0, 0), (0, 4), None).is_empty());
    assert_eq!(actions(&mut client, &main, (1, 0), (1, 0), None).len(), 0);
    assert_eq!(actions(&mut client, &main, (1, 9), (1, 9), None).len(), 1);
    assert_eq!(actions(&mut client, &main, (1, 0), (2, 9), None).len(), 2);
    let quickfix = Some(&["quickfix"][..]);
    assert_eq!(
        actions(&mut client, &main, (1, 5), (1, 5), quickfix).len(),
        1
    );
    let refactor = Some(&["refactor"][..]);
    assert!(actions(&mut client, &main, (1, 5), (1, 5), refactor).is_empty());
    client.shutdown();
}

/// Dependencies that are fetched only once `ready` is set.
struct Gate {
    ready: AtomicBool,
}

impl Dependencies for Gate {
    fn resolve(&self, _root: &Path) -> Resolution {
        if self.ready.load(Ordering::SeqCst) {
            Resolution::Ready(DependencyMap::new())
        } else {
            Resolution::NotFetched
        }
    }

    fn fetch(&self, _root: &Path) -> Result<DependencyMap, Diagnostic> {
        while !self.ready.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(DependencyMap::new())
    }
}

#[test]
fn a_fix_is_withheld_while_its_diagnostic_predates_the_buffer() {
    let workspace = Workspace::new("action-stale");
    workspace.file(
        "doge.toml",
        "[package]\nname = \"pup\"\nversion = \"0.1.0\"\n",
    );
    let text = "such name = \"doge\"\nbark nmae\nwow\n";
    let main = workspace.file("main.doge", text);
    let gate = Arc::new(Gate {
        ready: AtomicBool::new(true),
    });
    let mut client = Client::with(literal_support(json!({})), None, gate.clone());
    client.open(&main, text);
    assert_eq!(actions(&mut client, &main, (1, 5), (1, 5), None).len(), 1);
    gate.ready.store(false, Ordering::SeqCst);
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": workspace.uri("doge.toml"), "type": 2 }] }),
    );
    let shifted = format!("\n{text}");
    client.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": main, "version": 2 },
            "contentChanges": [{ "text": shifted }],
        }),
    );
    assert!(actions(&mut client, &main, (1, 5), (1, 5), None).is_empty());
    assert!(actions(&mut client, &main, (2, 5), (2, 5), None).is_empty());
    gate.ready.store(true, Ordering::SeqCst);
    let published = client
        .wait_for(|n| n.method == "textDocument/publishDiagnostics" && n.params["version"] == 2);
    assert_eq!(
        published.params["diagnostics"][0]["range"]["start"]["line"],
        2
    );
    let found = actions(&mut client, &main, (2, 5), (2, 5), None);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(edit_of(&found[0], &main)["range"], range((2, 5), (2, 9)));
    client.shutdown();
}

#[test]
fn a_parse_error_fix_rewrites_the_header() {
    let text = "def greet(name):\n    bark name\nwow\ngreet(\"doge\")\nwow\n";
    let workspace = Workspace::new("action-header");
    let main = workspace.file("main.doge", text);
    let mut client = Client::start(literal_support(json!({})), None);
    client.open(&main, text);
    let found = actions(&mut client, &main, (0, 1), (0, 1), None);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        found[0]["title"],
        "Replace `def greet(name):` with `such greet much name:`"
    );
    let edit = edit_of(&found[0], &main);
    assert_eq!(edit["range"], range((0, 0), (0, 16)));
    assert_eq!(edit["newText"], "such greet much name:");
    client.shutdown();
}
