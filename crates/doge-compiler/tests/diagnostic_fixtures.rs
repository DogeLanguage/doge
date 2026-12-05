//! Each `tests/fixtures/<case>.doge` raises at least one diagnostic, and
//! `<case>.expected` holds the full rendered report, compared exactly. `DOGE_BLESS=1 cargo test -p
//! doge-compiler --test diagnostic_fixtures` rewrites every `.expected` from the
//! current output; review the diff before committing it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const BLESS_ENV: &str = "DOGE_BLESS";

/// Codes no single-file fixture can raise: they need an unreadable file, a
/// project with a `doge.toml`, or a formatter bug, or the program to run (a
/// runtime deprecation). Their own tests cover them.
const CODES_WITHOUT_FIXTURE: &[&str] = &[
    "E0603", "E0605", "E0701", "E0702", "E0703", "E0704", "E0705", "E0706", "E0707", "E0708",
    "E0709", "E0901", "W0801",
];

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

/// The fixture's diagnostic, rendered without colour. It is loaded by its
/// crate-relative path, so an import of `modules/…` resolves and the location
/// line is stable. Runs on a front-end-sized stack, as `doge check` does.
fn rendered(name: &str) -> String {
    let rel = format!("tests/fixtures/{name}.doge");
    let source = std::fs::read_to_string(fixtures_dir().join(format!("{name}.doge")))
        .unwrap_or_else(|err| panic!("fixture {name}.doge should be readable: {err}"));
    std::thread::Builder::new()
        .stack_size(doge_compiler::FRONT_END_STACK_BYTES)
        .spawn(move || {
            let diags = match doge_compiler::load(&rel, &source) {
                Err(diags) => diags,
                Ok(program) => doge_compiler::check_program(&program),
            };
            assert!(
                !diags.is_empty(),
                "{rel} should report, but it loaded and checked clean"
            );
            let diags: Vec<_> = diags
                .into_iter()
                .map(|mut diag| {
                    diag.path = diag.path.replace('\\', "/");
                    diag
                })
                .collect();
            doge_compiler::Diagnostics::from(diags).render()
        })
        .expect("spawn a fixture thread")
        .join()
        .unwrap_or_else(|_| panic!("fixture {name} panicked"))
}

fn check_fixture(name: &str) {
    let actual = rendered(name);
    let expected_path = fixtures_dir().join(format!("{name}.expected"));
    if std::env::var_os(BLESS_ENV).is_some() {
        std::fs::write(&expected_path, &actual).expect("write the blessed .expected");
        return;
    }
    let expected = std::fs::read_to_string(&expected_path)
        .unwrap_or_else(|_| panic!("{name}.doge has no {name}.expected; bless with {BLESS_ENV}=1"))
        .replace("\r\n", "\n");
    assert_eq!(
        actual, expected,
        "{name}: the rendered diagnostic differs from {name}.expected; if the change is \
         intended, rerun with {BLESS_ENV}=1 and review the diff"
    );
}

macro_rules! fixtures {
    ($($name:ident),* $(,)?) => {
        $(#[test]
        fn $name() {
            check_fixture(stringify!($name));
        })*

        const FIXTURES: &[&str] = &[$(stringify!($name)),*];
    };
}

fixtures! {
    after_wow,
    alias_missing,
    alias_reserved,
    alias_taken,
    anyway_colon,
    anyway_escape,
    anyway_lost,
    arity_builtin,
    arity_constructor,
    arity_function,
    arity_local_function,
    arity_missing_parameter,
    arity_optional,
    arity_range,
    arity_spread,
    arity_stdlib,
    arity_super,
    arity_user_module,
    arity_user_module_constructor,
    arity_variadic,
    assign_function,
    assign_module,
    assign_module_member,
    assign_nested_function,
    assign_object,
    augmented_multi_target,
    bad_hex_escape,
    bad_unicode_escape,
    bonk_class,
    bonk_plain_object,
    bork_outside_loop,
    builtin_class_name,
    call_module,
    call_module_constant,
    call_user_module_constant,
    chained_comparison,
    class_const_assign,
    class_const_bare_sibling,
    class_const_later_name,
    class_const_later_sibling,
    class_const_unknown,
    class_member_clash,
    collector_not_last,
    comprehension_clause_order,
    comprehension_filter_first,
    comprehension_repeated_target,
    comprehension_variable_after,
    const_reassign,
    const_rebound,
    const_redeclared,
    continue_outside_loop,
    declared_in_other_function,
    declared_later,
    default_not_literal,
    default_order,
    deprecated_member,
    deprecated_nerd_min,
    did_you_mean,
    duplicate_function,
    duplicate_nested_function,
    emoji_caret,
    equals_params,
    error_limit,
    error_attribute_member,
    error_readonly,
    errors_in_two_files,
    exponent_without_digits,
    float_literal_past_range,
    foreign_blocks,
    foreign_except,
    foreign_finally,
    foreign_names,
    foreign_operators,
    foreign_statements,
    format_confused,
    format_dynamic,
    format_empty,
    format_precision,
    format_too_wide,
    import_cycle,
    import_entry,
    import_interpolated,
    import_path,
    import_shadows_stdlib,
    import_twice,
    import_unknown,
    indent_mismatch,
    inheritance_cycle,
    interp_empty_hole,
    interp_lambda_hole,
    interp_unclosed_hole,
    interp_undeclared,
    isa_not_a_class,
    keyword_builtin_positional,
    keyword_builtin_unknown,
    keyword_spread,
    kwargs_builtin,
    kwargs_local_function,
    kwargs_missing,
    kwargs_order,
    kwargs_repeat,
    kwargs_stdlib,
    kwargs_super,
    kwargs_too_many,
    kwargs_unknown,
    kwargs_user_module_unknown,
    kwargs_vararg,
    lambda_assignment,
    lambda_capture_unset,
    lambda_colon,
    lambda_recursive,
    lambda_repeated_param,
    lambda_return,
    lambda_statement,
    leading_zero,
    loop_variable_after_loop,
    loop_variable_read_by_function,
    loop_variable_reuses_later_name,
    loop_variable_reuses_name,
    missing_block,
    missing_wow,
    mixed_braces,
    mixed_braces_set,
    module_as_value,
    module_loose_statement,
    module_unknown_member,
    module_unknown_member_value,
    multiline_crowded,
    multiline_crowded_open,
    multiline_dangling_backslash,
    multiline_dedent,
    multiline_unterminated,
    nested_import,
    nested_object,
    nested_reads_later_local,
    nested_too_deep,
    not_set_branch,
    not_set_capture,
    not_set_loop_function,
    not_set_shadowed_builtin,
    number_bad_hex_digit,
    number_glued_to_name,
    object_body,
    oh_no_colon_bare,
    parent_from_module,
    parent_shadowed,
    parent_unknown,
    parent_unknown_no_cascade,
    pls_alone,
    python_def,
    raw_unterminated,
    redeclare_such,
    return_outside_function,
    self_outside_method,
    shadows_builtin,
    show_params,
    single_target_comma_value,
    slice_is_not_a_target,
    spread_in_list,
    stdlib_not_imported,
    stray_else,
    super_as_value,
    super_outside_method,
    super_self_rebound,
    super_unknown_method,
    super_did_you_mean,
    super_without_parent,
    syntax_errors_recover,
    syntax_slips,
    tab_indent,
    ternary_needs_else,
    ternary_question_mark,
    unclosed_bracket,
    undeclared_assign,
    undeclared_name,
    unexpected_token,
    unknown_character,
    unknown_escape,
    unpack_without_values,
    unreachable_code,
    unterminated_string,
    unused_comprehension_variable,
    unused_import,
    unused_variable,
    user_module_unknown_member,
    user_module_unknown_member_value,
}

fn stems(dir: &Path, ext: &str) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("{} should be readable: {err}", dir.display()))
        .map(|entry| entry.expect("readable dir entry").path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some(ext))
        .filter_map(|path| path.file_stem()?.to_str().map(str::to_string))
        .collect()
}

#[test]
fn every_fixture_file_is_listed_and_paired() {
    let dir = fixtures_dir();
    let listed: BTreeSet<String> = FIXTURES.iter().map(|name| name.to_string()).collect();
    assert_eq!(
        stems(&dir, "doge"),
        listed,
        "every tests/fixtures/<case>.doge needs a line in the fixtures! list, and every line a file"
    );
    if std::env::var_os(BLESS_ENV).is_none() {
        assert_eq!(
            stems(&dir, "expected"),
            listed,
            "every fixture needs exactly one <case>.expected"
        );
    }
}

#[test]
fn every_diagnostic_code_has_a_fixture() {
    let shown: BTreeSet<&str> = FIXTURES
        .iter()
        .flat_map(|name| {
            let text = std::fs::read_to_string(fixtures_dir().join(format!("{name}.expected")))
                .unwrap_or_default();
            doge_compiler::codes::ALL
                .iter()
                .filter(move |code| text.contains(&format!(" {})", code.id)))
                .map(|code| code.id)
        })
        .collect();
    let missing: Vec<&str> = doge_compiler::codes::ALL
        .iter()
        .map(|code| code.id)
        .filter(|id| !shown.contains(id) && !CODES_WITHOUT_FIXTURE.contains(id))
        .collect();
    assert!(
        missing.is_empty(),
        "add a tests/fixtures case raising each of: {}",
        missing.join(", ")
    );
    for id in CODES_WITHOUT_FIXTURE {
        assert!(
            !shown.contains(id),
            "{id} has a fixture now; drop it from CODES_WITHOUT_FIXTURE"
        );
    }
}
