//! Every way control leaves a block: `pls`/`oh no`/`anyway`, `bonk`, `amaze`,
//! `return`, `bork`, and `continue`.

use super::*;

/// A `pls` with an `anyway` block being emitted: `jumpN` records a `return`,
/// `bork`, or `continue` leaving it, by a break out of the labeled block `'pM`
/// (the body's, then the handler's). Which jumps were routed decides the code
/// that resumes them.
pub(super) struct Cleanup {
    jump: u32,
    block: u32,
    /// How many loops enclose the `pls`: a `bork` with no loop of its own
    /// inside leaves through the cleanup.
    loops: usize,
    returns: bool,
    breaks: bool,
    continues: bool,
}

impl Cleanup {
    fn new(label: u32, loops: usize) -> Self {
        Cleanup {
            jump: label,
            block: label,
            loops,
            returns: false,
            breaks: false,
            continues: false,
        }
    }

    fn any(&self) -> bool {
        self.returns || self.breaks || self.continues
    }
}

impl Codegen {
    /// `pls`: the body is a labeled block a failure breaks out of with its
    /// error, which `oh no` binds as an `Error` value. With an `anyway` block,
    /// a `return`, `bork`, or `continue` leaving the body or handler breaks out
    /// too, recording the jump in `jumpN`; the cleanup runs (unless the program
    /// is stopping), then the pending error is raised again or the jump resumed.
    pub(super) fn try_block(
        &self,
        body: &[Stmt],
        (catch, cleanup): (Option<&Catch>, Option<&[Stmt]>),
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        let inner = "    ".repeat(level + 1);
        let label = self.next_label(emit);
        let declare_at = out.len();
        if cleanup.is_some() {
            emit.cleanup_stack
                .push(Cleanup::new(label, emit.loop_stack.len()));
        }
        out.push_str(&format!(
            "{pad}let attempt{label}: DogeResult<()> = 'p{label}: {{\n"
        ));
        emit.try_stack.push(label);
        self.block(body, level, emit, out);
        emit.try_stack.pop();
        out.push_str(&format!("{inner}Ok(())\n"));
        out.push_str(&format!("{pad}}};\n"));
        if let Some(catch) = catch {
            self.catch_block(catch, label, cleanup.is_some(), level, emit, out);
        }
        let Some(cleanup) = cleanup else {
            return;
        };
        let routed = emit
            .cleanup_stack
            .pop()
            .expect("compiler bug: an anyway block without its cleanup entry");
        if routed.any() {
            out.insert_str(
                declare_at,
                &format!("{pad}let mut jump{label} = Jump::Normal;\n"),
            );
        }
        out.push_str(&format!("{pad}if !stopping() {{\n"));
        self.block(cleanup, level, emit, out);
        out.push_str(&format!("{pad}}}\n"));
        out.push_str(&format!(
            "{pad}if let Err(e) = attempt{label} {{ {}; }}\n",
            self.rethrow(emit, "e")
        ));
        if routed.any() {
            let mut arms = vec!["Jump::Normal => {}".to_string()];
            if routed.returns {
                arms.push(format!(
                    "Jump::Return(v) => {}",
                    self.leave_return(emit, "v")
                ));
            }
            if routed.breaks {
                arms.push(format!("Jump::Break => {}", self.leave_loop("break", emit)));
            }
            if routed.continues {
                arms.push(format!(
                    "Jump::Continue => {}",
                    self.leave_loop("continue", emit)
                ));
            }
            if !(routed.returns && routed.breaks && routed.continues) {
                arms.push("_ => {}".to_string());
            }
            out.push_str(&format!(
                "{pad}match jump{label} {{ {} }}\n",
                arms.join(", ")
            ));
        }
    }

    /// The `oh no` handler of the `pls` whose result is `attemptN`. Under an
    /// `anyway` the handler is a labeled block too, whose result replaces
    /// `attemptN`, so a failure in it still reaches the cleanup.
    fn catch_block(
        &self,
        catch: &Catch,
        label: u32,
        cleans_up: bool,
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        let inner = "    ".repeat(level + 1);
        let error = if catch.name.is_some() { "e" } else { "_" };
        if !cleans_up {
            out.push_str(&format!("{pad}if let Err({error}) = attempt{label} {{\n"));
            self.bind_caught(catch, level + 1, emit, out);
            self.block(&catch.body, level, emit, out);
            out.push_str(&format!("{pad}}}\n"));
            return;
        }
        let handler = self.next_label(emit);
        if let Some(routed) = emit.cleanup_stack.last_mut() {
            routed.block = handler;
        }
        out.push_str(&format!(
            "{pad}let attempt{label}: DogeResult<()> = match attempt{label} {{\n"
        ));
        out.push_str(&format!(
            "{inner}Err({error}) if !stopping() => 'p{handler}: {{\n"
        ));
        self.bind_caught(catch, level + 2, emit, out);
        emit.try_stack.push(handler);
        self.block(&catch.body, level + 1, emit, out);
        emit.try_stack.pop();
        out.push_str(&format!("{inner}    Ok(())\n"));
        out.push_str(&format!("{inner}}}\n"));
        out.push_str(&format!("{inner}other => other,\n"));
        out.push_str(&format!("{pad}}};\n"));
    }

    /// Binds the caught error `e` to the handler's name, when it has one.
    fn bind_caught(&self, catch: &Catch, level: usize, emit: &mut Emit, out: &mut String) {
        if let Some(name) = &catch.name {
            let pad = "    ".repeat(level);
            out.push_str(&format!(
                "{pad}{}\n",
                self.emit_bind(
                    emit,
                    (name, catch.slot, Bind::Fresh),
                    "error_value(&e, FILES)"
                )
            ));
        }
    }

    pub(super) fn return_stmt(
        &self,
        expr: Option<&Expr>,
        level: usize,
        emit: &mut Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        let value = match expr {
            Some(expr) => self.expr(expr, emit),
            None => "Value::None".to_string(),
        };
        out.push_str(&format!("{pad}{};\n", self.leave_return(emit, &value)));
    }

    /// Leave the function with `value`: through the innermost `anyway` around
    /// here first, if there is one.
    fn leave_return(&self, emit: &mut Emit, value: &str) -> String {
        match emit.cleanup_stack.last_mut() {
            Some(routed) => {
                routed.returns = true;
                format!(
                    "{{ jump{} = Jump::Return({value}); break 'p{} Ok(()) }}",
                    routed.jump, routed.block
                )
            }
            None => format!("return Ok({value})"),
        }
    }

    /// `jump` (`break` or `continue`) to the innermost loop: through an `anyway`
    /// block first when the loop is outside it.
    fn leave_loop(&self, jump: &str, emit: &mut Emit) -> String {
        let loops = emit.loop_stack.len();
        if let Some(routed) = emit
            .cleanup_stack
            .last_mut()
            .filter(|routed| routed.loops == loops)
        {
            let variant = if jump == "break" {
                routed.breaks = true;
                "Break"
            } else {
                routed.continues = true;
                "Continue"
            };
            return format!(
                "{{ jump{} = Jump::{variant}; break 'p{} Ok(()) }}",
                routed.jump, routed.block
            );
        }
        let label = emit
            .loop_stack
            .last()
            .expect("compiler bug: the checker rejects bork or continue outside a loop");
        format!("{jump} 'l{label}")
    }

    /// Raise the error held in `error` again, as it is: to the innermost `pls`
    /// around here, or out of the function.
    fn rethrow(&self, emit: &Emit, error: &str) -> String {
        match emit.try_stack.last() {
            Some(label) => format!("break 'p{label} Err({error})"),
            None => format!("return Err({error})"),
        }
    }

    pub(super) fn bonk(
        &self,
        expr: &Expr,
        whole: Span,
        level: usize,
        emit: &Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        let error = format!("bonk_error(&{}, {})", self.expr(expr, emit), emit.engine());
        out.push_str(&format!("{pad}{};\n", self.raise(emit, &error, whole)));
    }

    /// `amaze`: the message is built inside the failure branch, so only a
    /// failing assertion evaluates it.
    pub(super) fn amaze(
        &self,
        cond: &Expr,
        message: Option<&Expr>,
        whole: Span,
        level: usize,
        emit: &Emit,
        out: &mut String,
    ) {
        let pad = "    ".repeat(level);
        let cond = self.expr(cond, emit);
        let message = match message {
            Some(message) => format!("Some(&{})", self.expr(message, emit)),
            None => "None".to_string(),
        };
        let raise = self.raise(
            emit,
            &format!("assert_error({message}, {})", emit.engine()),
            whole,
        );
        out.push_str(&format!("{pad}if !({cond}).truthy() {{ {raise}; }}\n"));
    }

    /// `bork` (`break`) or `continue`, aimed at the innermost loop's label.
    pub(super) fn loop_jump(&self, jump: &str, level: usize, emit: &mut Emit, out: &mut String) {
        let pad = "    ".repeat(level);
        out.push_str(&format!("{pad}{};\n", self.leave_loop(jump, emit)));
    }

    /// Leave with the `DogeError` expression `error`, raised at `span`: a break
    /// to the innermost `pls` label inside a try body, a `return` otherwise.
    pub(super) fn raise(&self, emit: &Emit, error: &str, span: Span) -> String {
        let error = match self.site(emit, span) {
            Some(site) => format!("{error}.at(SITES[{site}].clone())"),
            None => error.to_string(),
        };
        match emit.try_stack.last() {
            Some(label) => format!("break 'p{label} Err({error})"),
            None => format!("return Err({error})"),
        }
    }
}
