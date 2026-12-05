use super::{call_shape, gen, gen_program, two_file_program};

#[test]
fn module_func_as_value_constructs_a_function_value() {
    let out = gen("so nerd\nsuch s = nerd.sqrt\nwow\n");
    assert!(out.contains("Value::function("));
    assert!(out.contains("\"nerd.sqrt\", Vec::new()"));
}

#[test]
fn module_call_emits_runtime_fn() {
    let out = gen("so nerd\nbark nerd.sqrt(16)\nwow\n");
    assert!(out.contains("nerd_sqrt(&Value::int(16i64))?"));
}

#[test]
fn module_const_emits_value() {
    let out = gen("so nerd\nbark nerd.pi\nwow\n");
    assert!(out.contains("nerd_pi()"));
}

#[test]
fn module_func_called_as_a_value_is_one_call_native() {
    let out = gen("so json\nsuch p = json.parse\nbark p(\"1\")\nwow\n");
    let parse = call_shape(
        crate::stdlib::module("json")
            .and_then(|m| m.func("parse"))
            .unwrap()
            .hint,
    );
    assert!(out.contains(&format!("call_native(\"json.parse\", &Signature {{ names: &[\"text\", \"opts\"], required: 1, positional_only: 1, rest: None, {parse} }}, args, natives::json_parse)")));
}

#[test]
fn zoom_called_as_a_value_hands_over_the_trampoline() {
    let out = gen("so pack\nsuch z = pack.zoom\nz(1, [])\nwow\n");
    let zoom = call_shape(
        crate::stdlib::module("pack")
            .and_then(|m| m.func("zoom"))
            .unwrap()
            .hint,
    );
    assert!(out.contains(&format!(
        "call_native(\"pack.zoom\", &Signature {{ names: &[\"f\", \"[args]\"], required: 2, positional_only: 2, rest: None, {zoom} }}, args, |a| natives::pack_zoom(pup_entry, &ZOOM, &zoom_globals(&*env), a))"
    )));
    assert!(out.contains("fn pup_entry("));
}

#[test]
fn bare_module_func_is_a_value() {
    let out = gen("so nerd\nbark nerd.sqrt\nwow\n");
    assert!(out.contains("Value::function("));
    assert!(out.contains("\"nerd.sqrt\", Vec::new()"));
}

/// Locks the module name-mangling: a module's function is `f1_…`, its constant
/// is a `g1_…` `Env` field, and a multi-file program carries a `FILES` table.
#[test]
fn module_names_are_mangled_by_file_id() {
    let m_src = "so K = 7\nsuch sq much x:\n    return x * x\nwow\nwow\n";
    let e_src = "so m\nbark m.sq(3)\nbark m.K\nwow\n";
    let program = two_file_program(e_src, m_src);

    let out = gen_program(&program);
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
}

/// A caught error binds a structured value whose location is the raise site,
/// read from the error's own stack against the `FILES` table.
#[test]
fn try_in_multifile_reads_the_file_from_the_files_table() {
    let e_src = "so m\npls\n    such x = 1 // 0\noh no err!\n    bark err\nwow\n";
    let m_src = "so K = 7\nwow\n";
    let program = two_file_program(e_src, m_src);

    let out = gen_program(&program);
    assert!(
        out.contains("error_value(&e, FILES)"),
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

    let out = gen_program(&program);
    assert!(
        out.contains("fn n_13("),
        "entry Shibe constructs via n_0:\n{out}"
    );
    assert!(
        out.contains("fn n_14("),
        "module Shibe constructs via n_1:\n{out}"
    );
    assert!(
        out.contains("fn mf_14_bork_it("),
        "module method is mf_14_:\n{out}"
    );
    // Name resolution is per-file: `Shibe()` in the entry stays n_13, and the
    // module-qualified `m.Shibe()` builds n_1.
    assert!(
        out.contains("Value::object(14u32, \"Shibe\")"),
        "module Shibe tags instances with class id 1:\n{out}"
    );
    // The dispatch table lists each class's own method under its class id.
    assert!(
        out.contains("        &[Method::new(\"woof\", ma_13_woof)],\n        &[Method::new(\"bork_it\", ma_14_bork_it)],\n"),
        "classes 0 and 1 dispatch woof and bork_it:\n{out}"
    );
}

#[test]
fn pack_zoom_emits_the_pup_trampoline() {
    let out = gen(
        "so pack\nsuch w much n:\n    return n\nwow\nsuch p = pack.zoom(w, [1])\nbark pack.fetch(p)\nwow\n",
    );
    // zoom is special-cased: it passes the generated trampoline, the reach
    // table, and the globals, and the trampoline pair is emitted.
    assert!(
        out.contains("pack_zoom(pup_entry, &ZOOM, &zoom_globals(&*env)"),
        "zoom call passes the trampoline, the table, and the globals:\n{out}"
    );
    assert!(
        out.contains(
            "fn zoom_globals(env: &Env) -> Vec<Option<Value>> {\n    vec![env.v_p.clone()]\n}"
        ),
        "zoom_globals lists each global:\n{out}"
    );
    // `w` (function arm id past the builtins) names nothing global.
    assert!(
        out.contains("Reach { globals: &[], functions: &[], classes: &[], receives: false }"),
        "each function arm has a reach:\n{out}"
    );
    assert!(
        out.contains(
            "fn pup_entry(globals: Vec<Option<Packed>>, f: Packed, args: Vec<Packed>) -> Result<Packed, PackedError> {"
        ),
        "pup_entry trampoline is emitted:\n{out}"
    );
    assert!(
        out.contains("static ZOOM_NAMES: &[&str] = &[\"p\"];"),
        "the table names each global:\n{out}"
    );
    // The pup runs the call through the dispatch table any indirect call uses.
    assert!(
        out.contains("finish_pup(DISPATCH.call_value("),
        "the pup runs its call through DISPATCH:\n{out}"
    );
}

#[test]
fn a_program_without_pack_has_no_trampoline() {
    let out = gen("such age = 7\nbark age\nwow\n");
    assert!(
        !out.contains("pup_entry") && !out.contains("snapshot_env"),
        "no pup trampoline when pack is unused:\n{out}"
    );
}

#[test]
fn the_zoom_table_lists_what_each_function_and_class_names() {
    let out = gen(
        "so pack\nsuch big = [1]\nsuch scale = 2\nsuch times much n:\n    return n * scale\nwow\nmany Dog:\n    such bark_at:\n        return big\n    wow\nwow\nsuch w much n:\n    return times(n)\nwow\nbark pack.fetch(pack.zoom(w, [1]))\nwow\n",
    );
    assert!(
        out.contains("Reach { globals: &[1], functions: &[], classes: &[], receives: false }"),
        "times names scale, the second global:\n{out}"
    );
    assert!(
        out.contains("Reach { globals: &[], functions: &[0], classes: &[], receives: false }"),
        "w names times, function 0:\n{out}"
    );
    assert!(
        out.contains("    Reach { globals: &[0], functions: &[], classes: &[], receives: false }\n];\nstatic ZOOM: "),
        "Dog's method names big:\n{out}"
    );
}
