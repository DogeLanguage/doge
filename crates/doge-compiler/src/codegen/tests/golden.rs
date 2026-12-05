use super::gen_with_sites as gen;

#[test]
fn golden_hello_output() {
    let out = gen("such age = 7\nbark \"age is \" + str(age)\nwow\n");
    let expected = [
        r#"#![allow(warnings)]
#![forbid(unsafe_code)]
use doge_runtime::*;

static SITES: [Frame; 3] = [
    site(0, 2, 22, 2, 25, ""),
    site(0, 2, 6, 2, 26, ""),
    site(0, 2, 1, 2, 26, ""),
];
static L0: &[&str] = &[
    "such age = 7",
    "bark \"age is \" + str(age)",
    "wow",
    "",
];
static FILES: &[(&str, &[&str])] = &[
    ("examples/hello.doge", L0),
];

"#,
        &str_pool(&["age is "]),
        r#"struct Env {
    depth: usize,
    v_age: Option<Value>,
}

fn main() -> std::process::ExitCode {
    run_main(|| {
        let mut env = Env {
            depth: 0,
            v_age: None,
        };
        let result = run(&mut env);
        finish_run(result, FILES)
    })
}

fn run(env: &mut Env) -> DogeResult<()> {
    env.v_age = Some(Value::int(7i64));
    let _ = bark(&add(&str_const(0), &to_str(global_ref(&env.v_age, "age").at(&SITES[0])?)).at(&SITES[1])?).at(&SITES[2])?;
    Ok(())
}
"#,
    ]
    .concat();
    assert_eq!(out, expected);
}

#[test]
fn golden_function_shape() {
    let out = gen("such greet much name:\n    return name\nwow\nbark greet(\"kabosu\")\nwow\n");
    let expected = [
        r#"#![allow(warnings)]
#![forbid(unsafe_code)]
use doge_runtime::*;

static SITES: [Frame; 2] = [
    site(0, 4, 6, 4, 21, ""),
    site(0, 4, 1, 4, 21, ""),
];
static L0: &[&str] = &[
    "such greet much name:",
    "    return name",
    "wow",
    "bark greet(\"kabosu\")",
    "wow",
    "",
];
static FILES: &[(&str, &[&str])] = &[
    ("examples/hello.doge", L0),
];

"#,
        &str_pool(&["kabosu"]),
        r#"struct Env {
    depth: usize,
}

fn main() -> std::process::ExitCode {
    run_main(|| {
        let mut env = Env {
            depth: 0,
        };
        let result = run(&mut env);
        finish_run(result, FILES)
    })
}

fn run(env: &mut Env) -> DogeResult<()> {
    let _ = bark(&f_greet(str_const(0), &mut *env).at(&SITES[0])?).at(&SITES[1])?;
    Ok(())
}

mod u_0 {
    use super::*;

    pub(crate) fn f_greet(v_name: Value, env: &mut Env) -> DogeResult<Value> {
        enter_call(&mut env.depth)?;
        let result = b_greet(v_name, env);
        exit_call(&mut env.depth);
        result
    }

    pub(crate) fn b_greet(mut v_name: Value, env: &mut Env) -> DogeResult<Value> {
        return Ok(v_name.clone());
        Ok(Value::None)
    }
}
use u_0::*;
"#,
    ]
    .concat();
    assert_eq!(out, expected);
}

#[test]
fn object_golden_shape() {
    let src = "many Shibe:\n    such init much name, age:\n        self.name = name\n        self.age = age\n    wow\n\n    such speak:\n        bark self.name + \" says bork\"\n    wow\nwow\n\nsuch kabosu = Shibe(\"kabosu\", 18)\nkabosu.speak()\nwow\n";
    let out = gen(src);
    let expected = [
        r#"#![allow(warnings)]
#![forbid(unsafe_code)]
use doge_runtime::*;

static SITES: [Frame; 8] = [
    site(0, 12, 15, 12, 34, ""),
    site(0, 13, 1, 13, 7, ""),
    site(0, 13, 1, 13, 15, ""),
    site(0, 3, 9, 3, 18, "Shibe.init"),
    site(0, 4, 9, 4, 17, "Shibe.init"),
    site(0, 8, 14, 8, 23, "Shibe.speak"),
    site(0, 8, 14, 8, 38, "Shibe.speak"),
    site(0, 8, 9, 8, 38, "Shibe.speak"),
];
static L0: &[&str] = &[
    "many Shibe:",
    "    such init much name, age:",
    "        self.name = name",
    "        self.age = age",
    "    wow",
    "",
    "    such speak:",
    "        bark self.name + \" says bork\"",
    "    wow",
    "wow",
    "",
    "such kabosu = Shibe(\"kabosu\", 18)",
    "kabosu.speak()",
    "wow",
    "",
];
static FILES: &[(&str, &[&str])] = &[
    ("examples/hello.doge", L0),
];

"#,
        &str_pool(&["kabosu", " says bork"]),
        r#"struct Env {
    depth: usize,
    v_kabosu: Option<Value>,
}

fn main() -> std::process::ExitCode {
    run_main(|| {
        let mut env = Env {
            depth: 0,
            v_kabosu: None,
        };
        let result = run(&mut env);
        finish_run(result, FILES)
    })
}

fn run(env: &mut Env) -> DogeResult<()> {
    env.v_kabosu = Some(n_13(str_const(0), Value::int(18i64), &mut *env).at(&SITES[0])?);
    let _ = call_method(global_get(&env.v_kabosu, "kabosu").at(&SITES[1])?, "speak", vec![], &mut *env).at(&SITES[2])?;
    Ok(())
}

mod u_0 {
    use super::*;

    pub(crate) fn n_13(v_name: Value, v_age: Value, env: &mut Env) -> DogeResult<Value> {
        let obj = Value::object(13u32, "Shibe");
        mf_13_init(obj.clone(), v_name, v_age, env)?;
        Ok(obj)
    }

    pub(crate) fn mf_13_init(v_self: Value, v_name: Value, v_age: Value, env: &mut Env) -> DogeResult<Value> {
        enter_call(&mut env.depth)?;
        let result = mb_13_init(v_self, v_name, v_age, env);
        exit_call(&mut env.depth);
        result
    }

    pub(crate) fn mb_13_init(mut v_self: Value, mut v_name: Value, mut v_age: Value, env: &mut Env) -> DogeResult<Value> {
        attr_set(&v_self.clone(), "name", v_name.clone()).at(&SITES[3])?;
        attr_set(&v_self.clone(), "age", v_age.clone()).at(&SITES[4])?;
        Ok(Value::None)
    }

    pub(crate) fn mf_13_speak(v_self: Value, env: &mut Env) -> DogeResult<Value> {
        enter_call(&mut env.depth)?;
        let result = mb_13_speak(v_self, env);
        exit_call(&mut env.depth);
        result
    }

    pub(crate) fn mb_13_speak(mut v_self: Value, env: &mut Env) -> DogeResult<Value> {
        let _ = bark(&{ let mut chain = attr_get_or_bind(&v_self, "name", &class_has_method).at(&SITES[5])?; chain = add(&chain, &str_const(1)).at(&SITES[6])?; chain }).at(&SITES[7])?;
        Ok(Value::None)
    }
}
use u_0::*;

mod u_1 {
    use super::*;

    pub(crate) fn mf_0_init(recv: Value, message: Value, _env: &mut Env) -> DogeResult<Value> {
        error_init(&recv, &message)
    }
}
use u_1::*;

static DISPATCH: Dispatch<Env> = Dispatch {
    classes: &[
        &[Method::new("init", ma_0_init)],
        &[Method::new("init", ma_0_init)],
        &[Method::new("init", ma_0_init)],
        &[Method::new("init", ma_0_init)],
        &[Method::new("init", ma_0_init)],
        &[Method::new("init", ma_0_init)],
        &[Method::new("init", ma_0_init)],
        &[Method::new("init", ma_0_init)],
        &[Method::new("init", ma_0_init)],
        &[Method::new("init", ma_0_init)],
        &[Method::new("init", ma_0_init)],
        &[Method::new("init", ma_0_init)],
        &[Method::new("init", ma_0_init)],
        &[Method::new("init", ma_13_init), Method::new("speak", ma_13_speak)],
    ],
    lineage: &[
        Lineage { parent: None, ctor: 20u32 },
        Lineage { parent: Some(0u32), ctor: 21u32 },
        Lineage { parent: Some(0u32), ctor: 22u32 },
        Lineage { parent: Some(0u32), ctor: 23u32 },
        Lineage { parent: Some(0u32), ctor: 24u32 },
        Lineage { parent: Some(0u32), ctor: 25u32 },
        Lineage { parent: Some(0u32), ctor: 26u32 },
        Lineage { parent: Some(0u32), ctor: 27u32 },
        Lineage { parent: Some(0u32), ctor: 28u32 },
        Lineage { parent: Some(0u32), ctor: 29u32 },
        Lineage { parent: Some(0u32), ctor: 30u32 },
        Lineage { parent: Some(0u32), ctor: 31u32 },
        Lineage { parent: Some(0u32), ctor: 32u32 },
        Lineage { parent: None, ctor: 19u32 },
    ],
    functions: &[],
};

fn call_method(recv: Value, name: &str, args: Vec<Value>, env: &mut Env) -> DogeResult<Value> {
    DISPATCH.call_method(recv, name, args, env)
}

fn class_has_method(class_id: u32, name: &str) -> bool {
    DISPATCH.has_method(class_id, name)
}

fn ma_0_init(recv: Value, args: Vec<Value>, env: &mut Env) -> DogeResult<Value> {
    let [b0] = bind_positional("Error.init", args, 0usize, &[|| Ok(Value::None)], false)?;
    mf_0_init(recv, b0, env)
}

fn ma_13_init(recv: Value, args: Vec<Value>, env: &mut Env) -> DogeResult<Value> {
    let [b0, b1] = bind_positional("Shibe.init", args, 2usize, &[], false)?;
    mf_13_init(recv, b0, b1, env)
}

fn ma_13_speak(recv: Value, args: Vec<Value>, env: &mut Env) -> DogeResult<Value> {
    let [] = bind_positional("Shibe.speak", args, 0usize, &[], false)?;
    mf_13_speak(recv, env)
}
"#,
    ]
    .concat();
    assert_eq!(out, expected);
}

#[test]
fn lines_static_escapes_quotes() {
    let out = gen("bark \"hi\"\nwow\n");
    assert!(out.contains("static L0: &[&str] = &["));
    assert!(out.contains(r#"    "bark \"hi\"","#));
}

/// The Str constant pool a generated program emits for `texts`.
fn str_pool(texts: &[&str]) -> String {
    let entries: String = texts.iter().map(|t| format!("    \"{t}\",\n")).collect();
    format!(
        "static STRS: [&str; {}] = [\n{entries}];\nthread_local! {{\n    static STR_POOL: Vec<Value> = \
         STRS.iter().map(|text| Value::str(text)).collect();\n}}\nfn str_const(at: usize) -> Value \
         {{\n    STR_POOL.with(|pool| pool[at].clone())\n}}\n\n",
        texts.len()
    )
}
