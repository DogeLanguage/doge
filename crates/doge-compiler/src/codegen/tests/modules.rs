use super::{gen, two_file_program};
use crate::codegen::generate_program;

#[test]
fn module_func_as_value_constructs_a_function_value() {
    let out = gen("so nerd\nsuch s = nerd.sqrt\nwow\n").unwrap();
    assert!(out.contains("Value::function("));
    assert!(out.contains("\"nerd.sqrt\", vec![]"));
}

#[test]
fn so_math_hints_at_nerd() {
    let err = gen("so math\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very import. much unknown.");
    assert!(err.hint.as_deref().unwrap_or_default().contains("so nerd"));
}

#[test]
fn unknown_module_is_an_error() {
    let err = gen("so bogus\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very import. much unknown.");
    assert_eq!(err.message, "doge has no module named bogus");
    assert!(err
        .hint
        .as_deref()
        .unwrap_or_default()
        .contains("nerd, strings"));
}

#[test]
fn module_call_emits_runtime_fn() {
    let out = gen("so nerd\nbark nerd.sqrt(16)\nwow\n").unwrap();
    assert!(out.contains("nerd_sqrt(&Value::int(16i64))?"));
}

#[test]
fn module_const_emits_value() {
    let out = gen("so nerd\nbark nerd.pi\nwow\n").unwrap();
    assert!(out.contains("Value::Float(std::f64::consts::PI)"));
}

#[test]
fn unknown_member_is_an_error() {
    let err = gen("so nerd\nbark nerd.bogus(1)\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very module. much unknown.");
    assert_eq!(err.message, "nerd has no member bogus");
}

#[test]
fn module_member_arity_error_is_precise() {
    let err = gen("so nerd\nbark nerd.sqrt(1, 2)\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very args. much wrong.");
    assert_eq!(err.message, "nerd.sqrt takes 1 argument, got 2");
    assert_eq!(err.hint.as_deref(), Some("nerd.sqrt(x)"));
}

#[test]
fn module_const_called_is_an_error() {
    let err = gen("so nerd\nbark nerd.pi(1)\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very module. much confuse.");
    assert_eq!(err.message, "nerd.pi is a constant, not a function");
}

#[test]
fn module_as_value_is_an_error() {
    let err = gen("so nerd\nbark nerd\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very module. much confuse.");
    assert_eq!(err.message, "nerd is a module, not a value");
}

#[test]
fn bare_module_func_is_a_value() {
    let out = gen("so nerd\nbark nerd.sqrt\nwow\n").unwrap();
    assert!(out.contains("Value::function("));
    assert!(out.contains("\"nerd.sqrt\", vec![]"));
}

#[test]
fn calling_a_module_is_an_error() {
    let err = gen("so nerd\nbark nerd(1)\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very module. much confuse.");
    assert_eq!(err.message, "nerd is a module, not a function");
}

#[test]
fn assign_to_module_name_is_an_error() {
    let err = gen("so nerd\nnerd = 5\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very module. much fixed.");
}

#[test]
fn assign_into_module_is_an_error() {
    let err = gen("so nerd\nnerd.x = 5\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very module. much fixed.");
    assert_eq!(err.message, "cannot assign into a module");
}

#[test]
fn nested_import_is_an_error() {
    let err = gen("such f:\n    so nerd\nwow\nwow\n").unwrap_err();
    assert_eq!(err.headline, "very nested. much import.");
}

/// Locks the module name-mangling: a module's function is `f1_…`, its constant
/// is a `g1_…` `Env` field, and a multi-file program carries a `FILES` table.
#[test]
fn module_names_are_mangled_by_file_id() {
    let m_src = "so K = 7\nsuch sq much x:\n    return x * x\nwow\nwow\n";
    let e_src = "so m\nbark m.sq(3)\nbark m.K\nwow\n";
    let program = two_file_program(e_src, m_src);

    let out = generate_program(&program).unwrap();
    assert!(
        out.contains("f_1_sq("),
        "module call is file-id mangled:\n{out}"
    );
    assert!(
        out.contains("env.g1_K"),
        "module const is a g1_ field:\n{out}"
    );
    assert!(
        out.contains("static FILES"),
        "multi-file uses a FILES table"
    );
    assert!(out.contains("env.cur_file ="), "multi-file tracks cur_file");
}

/// A caught error binds a structured value whose location is the raise site. A
/// single-file program embeds its one path; a multi-file program reads the path
/// from the `FILES` table by the runtime `cur_file`.
#[test]
fn try_in_multifile_reads_the_file_from_the_files_table() {
    let e_src = "so m\npls\n    such x = 1 // 0\noh no err!\n    bark err\nwow\n";
    let m_src = "so K = 7\nwow\n";
    let program = two_file_program(e_src, m_src);

    let out = generate_program(&program).unwrap();
    assert!(
        out.contains("error_value(&e, FILES[env.cur_file as usize].0, env.cur_line)"),
        "multi-file catch reads the file from the FILES table:\n{out}"
    );
}

/// Objects from every file share one program-wide class-id space, and a module's
/// class is constructed by member. Two files may each define a `Shibe`: the
/// entry's is class 0, the module's is class 1, and `m.Shibe()` builds the latter.
#[test]
fn module_objects_get_global_class_ids() {
    let e_src =
        "so m\nmany Shibe:\n    such woof:\n        return 1\n    wow\nwow\nsuch a = Shibe()\nsuch b = m.Shibe()\nbark a.woof()\nbark b.bork_it()\nwow\n";
    let m_src = "many Shibe:\n    such bork_it:\n        return 2\n    wow\nwow\nwow\n";
    let program = two_file_program(e_src, m_src);

    let out = generate_program(&program).unwrap();
    // The entry's Shibe is class 0, the module's is class 1 — distinct ids.
    assert!(
        out.contains("fn n_0("),
        "entry Shibe constructs via n_0:\n{out}"
    );
    assert!(
        out.contains("fn n_1("),
        "module Shibe constructs via n_1:\n{out}"
    );
    assert!(
        out.contains("fn mf_1_bork_it("),
        "module method is mf_1_:\n{out}"
    );
    // Name resolution is per-file: `Shibe()` in the entry stays n_0, and the
    // module-qualified `m.Shibe()` builds n_1.
    assert!(
        out.contains("Value::object(1u32, \"Shibe\")"),
        "module Shibe tags instances with class id 1:\n{out}"
    );
    // The dispatcher carries an arm for each class's own method.
    assert!(
        out.contains("(0u32, \"woof\")"),
        "class 0 dispatches woof:\n{out}"
    );
    assert!(
        out.contains("(1u32, \"bork_it\")"),
        "class 1 dispatches bork_it:\n{out}"
    );
}

#[test]
fn pack_zoom_emits_the_pup_trampoline() {
    let out = gen(
        "so pack\nsuch w much n:\n    return n\nwow\nsuch p = pack.zoom(w, [1])\nbark pack.fetch(p)\nwow\n",
    )
    .unwrap();
    // zoom is special-cased: it passes the generated trampoline and a globals
    // snapshot, and the trampoline pair is emitted.
    assert!(
        out.contains("pack_zoom(pup_entry, snapshot_env(&*env)"),
        "zoom call passes the trampoline and globals snapshot:\n{out}"
    );
    assert!(
        out.contains("fn snapshot_env(env: &Env) -> Packed {"),
        "snapshot_env is emitted:\n{out}"
    );
    assert!(
        out.contains(
            "fn pup_entry(globals: Packed, f: Packed, args: Vec<Packed>) -> Result<Packed, PackedError> {"
        ),
        "pup_entry trampoline is emitted:\n{out}"
    );
    // The snapshot packs the top-level binding `p`; the trampoline restores it.
    assert!(
        out.contains("pack_snapshot(&env.v_p)"),
        "snapshot_env packs each global:\n{out}"
    );
    // The pup runs the call through the same call_value shim any indirect call uses.
    assert!(
        out.contains("finish_pup(call_value("),
        "the pup runs its call through call_value:\n{out}"
    );
}

#[test]
fn a_program_without_pack_has_no_trampoline() {
    let out = gen("such age = 7\nbark age\nwow\n").unwrap();
    assert!(
        !out.contains("pup_entry") && !out.contains("snapshot_env"),
        "no pup trampoline when pack is unused:\n{out}"
    );
}
