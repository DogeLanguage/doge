use super::*;

/// A throwaway directory under the system temp dir, cleaned up on drop.
struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("doge-modtest-{tag}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        TempDir(dir)
    }
    fn write(&self, name: &str, contents: &str) -> String {
        let path = self.0.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create fixture dir");
        }
        std::fs::write(&path, contents).expect("write fixture");
        path.to_string_lossy().into_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The program, or the first error loading it reports.
fn load(entry: &str) -> Result<Program, Diagnostic> {
    load_all(entry).map_err(|diags| diags[0].clone())
}

fn load_all(entry: &str) -> Result<Program, Diagnostics> {
    let source = std::fs::read_to_string(entry).unwrap();
    load_program(entry, &source)
}

fn loaded(entry: &str) -> Program {
    load(entry).unwrap_or_else(|e| panic!("{entry} should load: {}", e.render()))
}

fn rejected(entry: &str) -> Diagnostic {
    match load(entry) {
        Err(e) => e,
        Ok(_) => panic!("{entry} should fail to load"),
    }
}

fn assert_import_cycle(err: &Diagnostic) {
    assert_eq!(err.headline(), "very loop. much import.");
    assert!(err.message.contains("import cycle"));
}

#[test]
fn loads_transitive_modules_deps_first() {
    let dir = TempDir::new("transitive");
    dir.write(
        "helpers.doge",
        "such double much n:\n    return n + n\nwow\nwow\n",
    );
    dir.write(
        "utils.doge",
        "so helpers\nsuch quad much n:\n    return helpers.double(helpers.double(n))\nwow\nwow\n",
    );
    let entry = dir.write("app.doge", "so utils\nbark utils.quad(1)\nwow\n");
    let program = loaded(&entry);
    assert_eq!(program.files.len(), 3, "entry + two modules");
    assert!(program.files[0].is_entry);
    assert_eq!(program.files[0].file_id, 0);
    // Constants initialize deps-first: helpers before utils.
    let names: Vec<&str> = program
        .init_order
        .iter()
        .map(|id| program.files[*id as usize].name.as_str())
        .collect();
    assert_eq!(names, vec!["helpers", "utils"]);
}

#[test]
fn a_shared_module_loads_once() {
    let dir = TempDir::new("shared");
    dir.write("shared.doge", "so K = 1\nwow\n");
    dir.write(
        "a.doge",
        "so shared\nsuch fa:\n    return shared.K\nwow\nwow\n",
    );
    dir.write(
        "b.doge",
        "so shared\nsuch fb:\n    return shared.K\nwow\nwow\n",
    );
    let entry = dir.write("app.doge", "so a\nso b\nbark a.fa()\nwow\n");
    let program = loaded(&entry);
    // entry + a + b + shared, with shared loaded a single time.
    assert_eq!(program.files.len(), 4);
}

#[test]
fn a_cycle_is_reported() {
    let dir = TempDir::new("cycle");
    dir.write("a.doge", "so b\nsuch fa:\n    return 1\nwow\nwow\n");
    dir.write("b.doge", "so a\nsuch fb:\n    return 1\nwow\nwow\n");
    let entry = dir.write("app.doge", "so a\nbark a.fa()\nwow\n");
    assert_import_cycle(&rejected(&entry));
}

#[test]
fn a_missing_user_module_is_unknown() {
    let dir = TempDir::new("missing");
    let entry = dir.write("app.doge", "so nope\nbark nope.x(1)\nwow\n");
    let err = rejected(&entry);
    assert_eq!(err.headline(), "very import. much unknown.");
    assert_eq!(err.message, "doge has no module named nope");
}

#[test]
fn a_path_import_loads_a_module_from_a_subdirectory() {
    let dir = TempDir::new("path-subdir");
    dir.write(
        "lib/shibe_math.doge",
        "such square much n:\n    return n * n\nwow\nwow\n",
    );
    let entry = dir.write(
        "app.doge",
        "so \"lib/shibe_math.doge\"\nbark shibe_math.square(4)\nwow\n",
    );
    let program = loaded(&entry);
    assert_eq!(program.files.len(), 2, "entry + one subdir module");
    assert_eq!(program.files[1].name, "shibe_math");
}

#[test]
fn a_path_import_can_climb_with_dotdot() {
    let dir = TempDir::new("path-dotdot");
    dir.write("shared.doge", "such id much n:\n    return n\nwow\nwow\n");
    dir.write(
        "app/main.doge",
        "so \"../shared.doge\"\nbark shared.id(7)\nwow\n",
    );
    let entry = dir.0.join("app/main.doge").to_string_lossy().into_owned();
    let program = loaded(&entry);
    assert_eq!(program.files.len(), 2);
    assert_eq!(program.files[1].name, "shared");
}

#[test]
fn the_same_file_via_two_routes_loads_once() {
    let dir = TempDir::new("path-dedup");
    dir.write("lib/util.doge", "so K = 1\nwow\n");
    dir.write(
        "a.doge",
        "so \"lib/util.doge\"\nsuch fa:\n    return util.K\nwow\nwow\n",
    );
    dir.write(
        "b.doge",
        "so \"./lib/util.doge\"\nsuch fb:\n    return util.K\nwow\nwow\n",
    );
    let entry = dir.write("app.doge", "so a\nso b\nbark a.fa()\nwow\n");
    let program = loaded(&entry);
    // entry + a + b + util, with util (reached as "lib/util.doge" and
    // "./lib/util.doge") loaded a single time.
    assert_eq!(program.files.len(), 4);
}

#[test]
fn two_different_files_may_share_a_stem() {
    let dir = TempDir::new("path-samestem");
    dir.write("one/util.doge", "so K = 1\nwow\n");
    dir.write("two/util.doge", "so K = 2\nwow\n");
    let entry = dir.write(
        "app.doge",
        "so \"one/util.doge\"\nso \"two/util.doge\"\nbark 1\nwow\n",
    );

    // The two modules share the stem `util`; they are distinct files, so both
    // load. (A duplicate binding name in one file is a separate check.)
    let program = loaded(&entry);
    assert_eq!(program.files.len(), 3, "entry + two distinct util modules");
}

#[test]
fn a_cycle_through_a_path_import_is_reported() {
    let dir = TempDir::new("path-cycle");
    dir.write(
        "lib/a.doge",
        "so \"b.doge\"\nsuch fa:\n    return 1\nwow\nwow\n",
    );
    dir.write(
        "lib/b.doge",
        "so \"a.doge\"\nsuch fb:\n    return 1\nwow\nwow\n",
    );
    let entry = dir.write("app.doge", "so \"lib/a.doge\"\nbark a.fa()\nwow\n");
    assert_import_cycle(&rejected(&entry));
}

#[test]
fn a_missing_path_module_names_the_path() {
    let dir = TempDir::new("path-missing");
    let entry = dir.write("app.doge", "so \"lib/nope.doge\"\nbark 1\nwow\n");
    let err = rejected(&entry);
    assert_eq!(err.headline(), "very import. much unknown.");
    assert!(err.message.contains("lib/nope.doge"));
}

#[test]
fn importing_the_entry_script_is_rejected() {
    let dir = TempDir::new("path-self");
    let entry = dir.write("app.doge", "so \"app.doge\"\nbark 1\nwow\n");
    let err = rejected(&entry);
    assert_eq!(err.headline(), "very import. much self.");
}

#[test]
fn a_path_import_stem_may_not_shadow_a_stdlib_module() {
    let dir = TempDir::new("path-shadow");
    dir.write("lib/nerd.doge", "so K = 1\nwow\n");
    let entry = dir.write("app.doge", "so \"lib/nerd.doge\"\nbark 1\nwow\n");
    let err = rejected(&entry);
    assert_eq!(err.headline(), "very shadow. much confuse.");
}

#[test]
fn a_dependency_import_resolves_to_its_entry() {
    let dir = TempDir::new("dep-basic");
    dir.write(
        "dep/doge.toml",
        "[package]\nname = \"greet\"\nentry = \"main.doge\"\n",
    );
    dir.write("dep/main.doge", "such hi much n:\n    return n\nwow\nwow\n");
    dir.write(
        "app/doge.toml",
        "[package]\nname = \"app\"\n\n[dependencies]\ngreet = { path = \"../dep\" }\n",
    );
    let entry = dir.write("app/main.doge", "so greet\nbark greet.hi(1)\nwow\n");
    let source = std::fs::read_to_string(&entry).unwrap();

    let app_root = std::fs::canonicalize(dir.0.join("app")).unwrap();
    let dep_root = std::fs::canonicalize(dir.0.join("dep")).unwrap();
    let dep_entry = std::fs::canonicalize(dir.0.join("dep/main.doge")).unwrap();
    let mut deps = DependencyMap::new();
    deps.insert(app_root, aliases(&[("greet", dep_entry)], false));
    deps.insert(dep_root, aliases(&[], false));

    let program = match load_program_with_deps(&entry, &source, deps) {
        Ok(program) => program,
        Err(e) => panic!("should load: {}", e.render()),
    };
    assert_eq!(program.files.len(), 2, "entry + the dependency's entry");
    assert_eq!(program.files[1].name, "greet");
}

fn aliases(pairs: &[(&str, std::path::PathBuf)], from_git: bool) -> crate::ResolvedPackage {
    crate::ResolvedPackage {
        aliases: pairs
            .iter()
            .map(|(alias, entry)| (alias.to_string(), entry.clone()))
            .collect(),
        from_git,
        shown_as: String::new(),
    }
}

/// A runtime report names a project file by its path inside the project and a
/// dependency's file under `<name>-<version>`, never by a directory of the
/// machine; a compile diagnostic keeps the path the file was read from.
#[test]
fn shown_paths_start_at_the_package_root() {
    let dir = TempDir::new("dep-shown-paths");
    dir.write(
        "dep/doge.toml",
        "[package]\nname = \"greet\"\nversion = \"1.2.0\"\nentry = \"src/main.doge\"\n",
    );
    dir.write(
        "dep/src/main.doge",
        "such hi much n:\n    return n\nwow\nwow\n",
    );
    dir.write(
        "app/doge.toml",
        "[package]\nname = \"app\"\n\n[dependencies]\ngreet = { path = \"../dep\" }\n",
    );
    dir.write("app/lib/util.doge", "so K = 1\nwow\n");
    let entry = dir.write(
        "app/bin/main.doge",
        "so greet\nso \"../lib/util.doge\"\nbark greet.hi(util.K)\nwow\n",
    );
    let source = std::fs::read_to_string(&entry).unwrap();
    let app = dir.0.join("app");
    let deps = crate::resolve_project(&app, &mut |_: &str, _: &crate::GitRev| {
        Err::<std::path::PathBuf, String>("no git here".to_string())
    })
    .unwrap();

    let program = load_program_with_deps(&entry, &source, deps).unwrap();
    let shown: Vec<&str> = program
        .files
        .iter()
        .map(|f| f.shown_path.as_str())
        .collect();
    assert_eq!(
        shown,
        [
            "bin/main.doge",
            "greet-1.2.0/src/main.doge",
            "lib/util.doge"
        ]
    );
    assert_eq!(program.files[0].path, entry);
}

/// Outside every project a file is shown as it was given.
#[test]
fn a_bare_script_is_shown_as_given() {
    let dir = TempDir::new("bare-shown-paths");
    dir.write("helper.doge", "so K = 1\nwow\n");
    let entry = dir.write("app.doge", "so helper\nbark helper.K\nwow\n");
    let source = std::fs::read_to_string(&entry).unwrap();
    let program = load_program(&entry, &source).unwrap();
    assert_eq!(program.files[0].shown_path, program.files[0].path);
    assert_eq!(program.files[1].shown_path, program.files[1].path);
}

/// A package from git keeps its warnings to itself, as cargo's `--cap-lints` does
/// for a dependency that is not local; its errors still show, and so does
/// everything in a path dependency.
#[test]
fn warnings_in_a_git_dependency_are_hidden_but_its_errors_are_not() {
    let dir = TempDir::new("dep-git-warnings");
    let unused = "so nerd\nsuch hi much n:\n    such unused = 1\n    return n\nwow\nwow\n";
    dir.write("git/doge.toml", "[package]\nname = \"cool\"\n");
    dir.write("git/main.doge", unused);
    dir.write("near/doge.toml", "[package]\nname = \"near\"\n");
    dir.write("near/main.doge", unused);
    let entry = dir.write(
        "app/main.doge",
        "so cool\nso near\nbark cool.hi(1) + near.hi(2)\nwow\n",
    );
    let source = std::fs::read_to_string(&entry).unwrap();
    let canon = |path: &str| std::fs::canonicalize(dir.0.join(path)).unwrap();
    let deps = |git_source: &str| {
        std::fs::write(dir.0.join("git/main.doge"), git_source).unwrap();
        let mut deps = DependencyMap::new();
        let app = [
            ("cool", canon("git/main.doge")),
            ("near", canon("near/main.doge")),
        ];
        deps.insert(canon("app"), aliases(&app, false));
        deps.insert(canon("git"), aliases(&[], true));
        deps.insert(canon("near"), aliases(&[], false));
        deps
    };

    let program = load_program_with_deps(&entry, &source, deps(unused)).unwrap();
    let git = &program.files[1];
    assert!(git.from_git && !program.files[2].from_git && !program.files[0].from_git);
    let diags = crate::check_program(&program);
    assert!(
        diags.iter().all(|diag| diag.path != git.path),
        "{}",
        diags.render()
    );
    assert_eq!(
        diags.warning_count(),
        2,
        "near's two warnings: {}",
        diags.render()
    );

    let broken = "such hi much n:\n    such unused = 1\n    return nope\nwow\nwow\n";
    let program = load_program_with_deps(&entry, &source, deps(broken)).unwrap();
    let diags = crate::check_program(&program);
    let in_git: Vec<_> = diags
        .iter()
        .filter(|diag| diag.path == program.files[1].path)
        .collect();
    assert_eq!(in_git.len(), 1, "{}", diags.render());
    assert_eq!(in_git[0].severity(), crate::Severity::Error);
}

#[test]
fn a_dependency_colliding_with_a_sibling_is_ambiguous() {
    let dir = TempDir::new("dep-conflict");
    dir.write("dep/doge.toml", "[package]\nname = \"greet\"\n");
    dir.write("dep/main.doge", "such hi:\n    return 1\nwow\nwow\n");
    // A sibling file of the same name as the dependency alias.
    dir.write("app/greet.doge", "such hi:\n    return 2\nwow\nwow\n");
    dir.write(
        "app/doge.toml",
        "[package]\nname = \"app\"\n\n[dependencies]\ngreet = { path = \"../dep\" }\n",
    );
    let entry = dir.write("app/main.doge", "so greet\nbark greet.hi()\nwow\n");
    let source = std::fs::read_to_string(&entry).unwrap();

    let app_root = std::fs::canonicalize(dir.0.join("app")).unwrap();
    let dep_entry = std::fs::canonicalize(dir.0.join("dep/main.doge")).unwrap();
    let mut deps = DependencyMap::new();
    deps.insert(app_root, aliases(&[("greet", dep_entry)], false));

    let err = match load_program_with_deps(&entry, &source, deps) {
        Err(e) => e[0].clone(),
        Ok(_) => panic!("a dependency/sibling collision should fail"),
    };
    assert_eq!(err.headline(), "very ambiguous. much confuse.");
}

#[test]
fn single_file_program_rejects_an_unknown_stdlib_module() {
    let script = crate::parser::parse("t.doge", "so bogus\nwow\n").unwrap();
    let err = match single_file_program("t.doge", "so bogus\nwow\n", script) {
        Err(e) => e[0].clone(),
        Ok(_) => panic!("unknown module should fail"),
    };
    assert_eq!(err.headline(), "very import. much unknown.");
    assert!(err.hint.as_deref().unwrap_or_default().contains("nerd"));
}

#[test]
fn an_unknown_import_close_to_a_stdlib_module_names_it() {
    let script = crate::parser::parse("t.doge", "so nerdd\nwow\n").unwrap();
    let Err(diags) = single_file_program("t.doge", "so nerdd\nwow\n", script) else {
        panic!("unknown module should fail");
    };
    assert_eq!(diags[0].hint.as_deref(), Some("did you mean so nerd?"));
}

#[test]
fn an_unreadable_module_reads_in_plain_words() {
    let dir = TempDir::new("unreadable-module");
    std::fs::create_dir_all(dir.0.join("pup.doge")).expect("create the directory");
    let main = dir.write("main.doge", "so pup\nwow\n");
    let Err(err) = load(&main) else {
        panic!("a directory is no module");
    };
    assert_eq!(
        err.message,
        "doge found pup.doge but could not read it: it is a directory, not a file"
    );
    assert!(!err.hint.clone().unwrap_or_default().contains("os error"));
}
