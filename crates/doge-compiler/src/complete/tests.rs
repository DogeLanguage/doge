use super::*;

fn labels(source: &str, line: u32, col: u32) -> Vec<String> {
    complete("buf.doge", source, line, col)
        .into_iter()
        .map(|c| c.label)
        .collect()
}

fn completion(source: &str, line: u32, col: u32, label: &str) -> Option<Completion> {
    complete("buf.doge", source, line, col)
        .into_iter()
        .find(|c| c.label == label)
}

#[test]
fn general_offers_keywords_and_builtins() {
    let got = labels("bark \n", 1, 6);
    assert!(got.contains(&"such".to_string()));
    assert!(got.contains(&"if".to_string()));
    assert!(got.contains(&"len".to_string()));
    assert!(got.contains(&"range".to_string()));
}

#[test]
fn reserved_words_are_never_offered() {
    let got = labels("\n", 1, 1);
    assert!(!got.contains(&"def".to_string()));
    assert!(!got.contains(&"class".to_string()));
}

#[test]
fn top_level_names_are_in_scope() {
    // `greet`'s own `wow` closes the function; the trailing `wow` ends the
    // script. The cursor sits on the blank line between them.
    let src = "such greeting = \"hi\"\nsuch greet much name:\n  bark name\nwow\n\nwow\n";
    let got = labels(src, 5, 1);
    assert!(got.contains(&"greeting".to_string()));
    assert!(got.contains(&"greet".to_string()));
    assert_eq!(
        completion(src, 5, 1, "greet").map(|c| c.kind),
        Some(CompletionKind::Function)
    );
    assert_eq!(
        completion(src, 5, 1, "greeting").map(|c| c.kind),
        Some(CompletionKind::Variable)
    );
}

#[test]
fn lambda_params_and_comprehension_names_are_visible_only_inside_them() {
    let src = "such f = much dog: dog + 1\nsuch xs = [pup * 2 for pup in [1]]\nwow\n";
    assert!(labels(src, 1, 24).contains(&"dog".to_string()));
    assert!(labels(src, 2, 13).contains(&"pup".to_string()));
    let outside = labels(src, 3, 1);
    assert!(!outside.contains(&"dog".to_string()));
    assert!(!outside.contains(&"pup".to_string()));
}

#[test]
fn a_param_is_visible_only_inside_its_function() {
    let src = "such greet much name:\n  bark name\nwow\nwow\n";
    assert!(labels(src, 2, 3).contains(&"name".to_string()));
    let src_after = "such greet much name:\n  bark name\nwow\nsuch other = 1\nwow\n";
    let after = labels(src_after, 4, 1);
    assert!(!after.contains(&"name".to_string()));
    assert!(after.contains(&"other".to_string()));
}

#[test]
fn a_deprecated_member_is_flagged() {
    let got = complete("t.doge", "so strings\nbark strings.\n", 2, 14);
    let flagged = |name: &str| got.iter().find(|c| c.label == name).map(|c| c.deprecated);
    assert_eq!(flagged("beeg"), Some(true));
    let nerd = complete("t.doge", "so nerd\nbark nerd.\n", 2, 11);
    let nerd_flagged = |name: &str| nerd.iter().find(|c| c.label == name).map(|c| c.deprecated);
    assert_eq!(nerd_flagged("min"), Some(true));
    assert_eq!(nerd_flagged("round"), Some(false));
}

#[test]
fn member_access_offers_module_members() {
    let src = "so nerd\nbark nerd.\n";
    let got = labels(src, 2, 11);
    assert!(got.contains(&"sqrt".to_string()));
    assert!(got.contains(&"floor".to_string()));
    // Not the top-level grab-bag: keywords do not appear after a dot.
    assert!(!got.contains(&"such".to_string()));
}

#[test]
fn member_access_through_an_alias_offers_the_module_members() {
    let got = labels("so nerd aka n\nbark n.\n", 2, 8);
    assert!(got.contains(&"sqrt".to_string()));
    let got = labels("so nerd aka n\nbark n.(\n", 2, 8);
    assert!(got.contains(&"sqrt".to_string()));
    assert!(labels("so nerd aka n\nbark nerd.\n", 2, 11).is_empty());
}

#[test]
fn member_access_on_a_class_offers_its_constants_and_its_parents() {
    let src = "many A:\n    so ONE = 1\nwow\nmany B much A:\n    so TWO = 2\nwow\nbark B.\nwow\n";
    let got = labels(src, 7, 8);
    assert!(
        got.contains(&"ONE".to_string()) && got.contains(&"TWO".to_string()),
        "{got:?}"
    );
}

#[test]
fn member_access_on_unimported_module_is_empty() {
    assert!(labels("bark nerd.\n", 1, 11).is_empty());
}

#[test]
fn import_position_offers_module_names() {
    let got = labels("so \n", 1, 4);
    assert!(got.contains(&"nerd".to_string()));
    assert!(got.contains(&"strings".to_string()));
    assert!(!got.contains(&"len".to_string()));
}

#[test]
fn unparsable_buffer_falls_back_to_declared_names() {
    // A dangling `if` header does not parse, but declared names still surface.
    let src = "such total = 0\nif total >\n";
    let got = labels(src, 2, 11);
    assert!(got.contains(&"total".to_string()));
}

#[test]
fn a_loop_variable_and_a_caught_error_are_offered_only_inside_their_block() {
    let src = "such g much aa:\n    pls\n        bark 1\n    oh no caught_err!\n        bark caught_err\n    return aa\nwow\nfor pup in [1]:\n    bark pup\nbark 2\nwow\n";
    let has = |line, col, name: &str| labels(src, line, col).contains(&name.to_string());
    assert!(has(5, 14, "caught_err"));
    assert!(!has(6, 12, "caught_err"));
    assert!(!has(3, 13, "caught_err"));
    assert!(has(9, 9, "pup"));
    assert!(!has(10, 6, "pup"));
    assert!(!has(1, 1, "pup"));
    assert!(has(6, 12, "aa"));
}

/// A scratch project, removed on drop: `main.doge` beside `helper.doge`, and a dependency `greet`.
struct Project {
    root: PathBuf,
    deps: DependencyMap,
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn project(tag: &str) -> Project {
    let root = std::env::temp_dir().join(format!("doge-complete-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("lib/greet")).expect("create the project");
    let files = [
        ("main.doge", "wow\n"),
        (
            "helper.doge",
            "such double much n:\n    return n * 2\nwow\nmany Point:\n    so ORIGIN = 0\nwow\nso LIMIT = 3\nwow\n",
        ),
        ("lib/greet/main.doge", "such hello:\n    return 1\nwow\nwow\n"),
    ];
    for (name, text) in files {
        std::fs::write(root.join(name), text).expect("write a file");
    }
    let root = std::fs::canonicalize(&root).expect("canonical root");
    let mut aliases = HashMap::new();
    aliases.insert("greet".to_string(), root.join("lib/greet/main.doge"));
    let mut deps = DependencyMap::new();
    deps.insert(
        root.clone(),
        crate::ResolvedPackage {
            aliases,
            ..Default::default()
        },
    );
    Project { root, deps }
}

#[test]
fn a_project_offers_its_modules_dependencies_and_their_members() {
    let project = project("members");
    let main = project
        .root
        .join("main.doge")
        .to_string_lossy()
        .into_owned();
    let overlay = HashMap::new();
    let around = Surroundings {
        deps: &project.deps,
        overlay: &overlay,
    };
    let at = |source: &str, line, col| -> Vec<String> {
        complete_in_project(&main, source, line, col, &around)
            .into_iter()
            .map(|c| c.label)
            .collect()
    };
    let members = at("so helper\nbark helper.\n", 2, 13);
    assert_eq!(members, ["double", "Point", "LIMIT"]);
    assert_eq!(at("so helper\nbark helper.Point.\n", 2, 19), ["ORIGIN"]);
    assert_eq!(at("so greet aka g\nbark g.\n", 2, 8), ["hello"]);
    let modules = at("so \n", 1, 4);
    assert!(modules.contains(&"nerd".to_string()), "{modules:?}");
    assert!(
        modules.ends_with(&["greet".to_string(), "helper".to_string()]),
        "{modules:?}"
    );
    assert!(!modules.contains(&"main".to_string()));
    assert!(complete(&main, "so helper\nbark helper.\n", 2, 13).is_empty());
}
