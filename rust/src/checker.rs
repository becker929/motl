//! Name, type, flow and program rules (SPEC.md sections 5 to 8), with the
//! messages of MESSAGES.md section 7.
//!
//! Checks run in the spec's order: function names, then each function's
//! signature and body in source order, then `main`, then recursion. Within
//! a statement, checks run in position order, so the first error reported
//! is the one with the smallest position.

use std::collections::HashMap;

use crate::ast::*;
use crate::builtins::{builtin, is_future_word, is_reserved, Type, BUILTIN_NAMES};
use crate::error::{CompileError, Pos, Result};

struct Signature {
    index: usize,
    name_pos: Pos,
    /// Each parameter's type and its source text.
    params: Vec<(Type, String)>,
    result: Type,
    /// `name(param: type): type`, in backticks.
    shown: String,
}

/// What the context of an expression asks of it.
enum Want<'a> {
    /// Argument `index` (from 1) of a call to `callee`.
    Arg { callee: &'a str, index: usize, expected: Type, expected_text: &'a str, signature: &'a str },
    /// The condition of `if` or `while`.
    Condition(&'static str),
    /// The value of a `let` or `var`.
    Declaration { name: &'a str, ty: Type },
    /// The new value of a variable.
    Assignment { name: &'a str, ty: Type },
    /// A `return` value.
    Return(Type),
    /// `_ = expr;`: any value.
    Discard,
    /// A call statement: the call must be `void`.
    Statement,
}

fn err<T>(key: &str, pos: Pos, vars: &[(&str, &str)]) -> Result<T> {
    Err(CompileError::new(key, pos, vars))
}

fn resolve_type(ty: &TypeName) -> Type {
    Type::from_name(&ty.name).unwrap_or(Type::Unknown)
}

fn check_type(ty: &TypeName) -> Result<Type> {
    match Type::from_name(&ty.name) {
        Some(t) => Ok(t),
        None => err("unknown_type", ty.pos, &[("name", &ty.name)]),
    }
}

/// How a type is shown in a message (MESSAGES.md section 3).
fn shown(ty: Type, text: &str) -> String {
    match ty {
        Type::Str => "a string".to_string(),
        Type::Unknown => format!("`{text}`"),
        _ => format!("`{}`", ty.name()),
    }
}

fn reserved_error<T>(name: &str, pos: Pos, kind: &str) -> Result<T> {
    let key = if matches!(name, "i64" | "bool" | "str") {
        "reserved_name.type"
    } else if is_future_word(name) {
        "reserved_name.future"
    } else {
        "reserved_name.builtin"
    };
    err(key, pos, &[("name", name), ("kind", kind)])
}

fn levenshtein(a: &[u8], b: &[u8]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, &ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1).min(row[j] + 1).min(diagonal + usize::from(ca != cb));
            diagonal = above;
        }
    }
    row[b.len()]
}

/// The closest candidate within distance 2; ties go to byte order.
fn closest<'a>(name: &str, candidates: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    candidates
        .map(|c| (levenshtein(name.as_bytes(), c.as_bytes()), c))
        .filter(|&(d, _)| d <= 2)
        .min()
        .map(|(_, c)| c)
}

/// The alias table of MESSAGES.md section 7, for calls.
fn alias(name: &str) -> Option<&'static str> {
    Some(match name {
        "println" | "printf" | "puts" | "echo" | "write" | "console_log" => "print",
        "print_int" | "print_num" | "print_number" | "print_integer" => "print_i64",
        "plus" => "add",
        "minus" | "subtract" => "sub",
        "times" | "multiply" => "mul",
        "div" | "divide" => "div_trunc",
        "modulo" => "mod",
        "equals" | "equal" | "is_equal" => "eq",
        "less" | "less_than" => "lt",
        "greater" | "greater_than" => "gt",
        "negate" => "neg",
        "quit" => "exit",
        _ => return None,
    })
}

/// A parameter or local declared anywhere in a function, found before
/// checking it, for the `unknown_name` situations.
struct Declared {
    name: String,
    pos: Pos,
    /// The `}` of the block it is declared in; `None` for parameters.
    block_close: Option<Pos>,
}

fn collect_declared(function: &Function) -> Vec<Declared> {
    fn block(b: &Block, out: &mut Vec<Declared>) {
        for s in &b.statements {
            statement(s, b.close, out);
        }
    }
    fn statement(s: &Statement, close: Pos, out: &mut Vec<Declared>) {
        match &s.kind {
            StatementKind::Declare { name, name_pos, .. } => {
                out.push(Declared { name: name.clone(), pos: *name_pos, block_close: Some(close) })
            }
            StatementKind::If { then, otherwise, .. } => {
                block(then, out);
                match otherwise {
                    Some(Else::Block(b)) => block(b, out),
                    Some(Else::If(s)) => statement(s, close, out),
                    None => {}
                }
            }
            StatementKind::While { body, .. } => block(body, out),
            _ => {}
        }
    }
    let mut out: Vec<Declared> = function
        .params
        .iter()
        .map(|p| Declared { name: p.name.clone(), pos: p.pos, block_close: None })
        .collect();
    block(&function.body, &mut out);
    out
}

#[derive(PartialEq, Eq)]
enum LocalKind {
    Param,
    Let,
    Var,
}

struct Local {
    name: String,
    pos: Pos,
    kind: LocalKind,
    ty: Type,
    ty_text: String,
    read: bool,
    assigned: bool,
}

struct FunctionChecker<'a> {
    signatures: &'a HashMap<String, Signature>,
    calls: &'a mut Vec<(usize, usize, Pos)>,
    current: usize,
    name: &'a str,
    result: Type,
    declared: Vec<Declared>,
    /// The name a `let` or `var` declares while its value is checked.
    declaring: Option<String>,
    locals: Vec<Local>,
    scopes: Vec<Vec<usize>>,
}

impl FunctionChecker<'_> {
    fn declare(&mut self, name: &str, pos: Pos, kind: LocalKind, ty: &TypeName) -> Result<()> {
        let kind_word = if kind == LocalKind::Param { "parameter" } else { "variable" };
        if is_reserved(name) {
            return reserved_error(name, pos, kind_word);
        }
        if let Some(sig) = self.signatures.get(name) {
            return err("shadowing.function", pos, &[("name", name), ("line", &sig.name_pos.line.to_string())]);
        }
        if let Some(earlier) = self.locals.iter().find(|l| l.name == name) {
            return err("shadowing.local", pos, &[("name", name), ("line", &earlier.pos.line.to_string())]);
        }
        let ty_text = ty.name.clone();
        let ty = check_type(ty)?;
        self.locals.push(Local { name: name.to_string(), pos, kind, ty, ty_text, read: false, assigned: false });
        Ok(())
    }

    /// Makes the most recently declared local visible in the current scope.
    fn bring_into_scope(&mut self) {
        let index = self.locals.len() - 1;
        self.scopes.last_mut().expect("a scope is open").push(index);
    }

    fn visible(&self, name: &str) -> Option<usize> {
        self.scopes.iter().flatten().copied().find(|&i| self.locals[i].name == name)
    }

    fn is_function(&self, name: &str) -> bool {
        self.signatures.contains_key(name) || builtin(name).is_some()
    }

    /// `unknown_name` for a name used as a value or assigned to at `pos`.
    fn unknown_value<T>(&self, name: &str, pos: Pos, assign: bool) -> Result<T> {
        let n = ("name", name);
        if !assign && self.is_function(name) {
            return err("unknown_name.function_as_value", pos, &[n]);
        }
        if !assign && self.declaring.as_deref() == Some(name) {
            return err("unknown_name.own_declaration", pos, &[n]);
        }
        if let Some(d) = self.declared.iter().find(|d| d.name == name) {
            let line = d.pos.line.to_string();
            if d.pos > pos {
                return err("unknown_name.before_declaration", pos, &[n, ("line", &line)]);
            }
            if d.block_close.is_some_and(|close| close < pos) {
                return err("unknown_name.out_of_scope", pos, &[n, ("line", &line)]);
            }
        }
        let visible = self.scopes.iter().flatten().map(|&i| self.locals[i].name.as_str());
        if let Some(s) = closest(name, visible) {
            return err("unknown_name.suggest", pos, &[n, ("s", s)]);
        }
        let key = if assign { "unknown_name.assign_target" } else { "unknown_name.value" };
        err(key, pos, &[n])
    }

    /// `unknown_name` for a call to a name that is not a function.
    fn unknown_call<T>(&self, name: &str, pos: Pos) -> Result<T> {
        let n = ("name", name);
        if self.declared.iter().any(|d| d.name == name) {
            return err("unknown_name.call_variable", pos, &[n]);
        }
        let functions = BUILTIN_NAMES.iter().copied().chain(self.signatures.keys().map(String::as_str));
        if let Some(s) = alias(name).or_else(|| closest(name, functions)) {
            return err("unknown_name.call_suggest", pos, &[n, ("s", s)]);
        }
        err("unknown_name.call", pos, &[n])
    }

    fn check_function(&mut self, function: &Function) -> Result<()> {
        self.scopes.push(Vec::new());
        for param in &function.params {
            self.declare(&param.name, param.pos, LocalKind::Param, &param.ty)?;
            self.bring_into_scope();
        }
        if let Some(ty) = &function.result {
            self.result = check_type(ty)?;
        }
        let returns = self.block_in_scope(&function.body)?;
        self.scopes.pop();

        for local in &self.locals {
            let n = ("name", local.name.as_str());
            if !local.read {
                let key = match local.kind {
                    LocalKind::Param => "unused_variable.parameter",
                    _ if local.assigned => "unused_variable.write_only",
                    _ => "unused_variable.local",
                };
                return err(key, local.pos, &[n]);
            }
            if local.kind == LocalKind::Var && !local.assigned {
                return err("var_never_assigned", local.pos, &[n, ("t", &local.ty_text)]);
            }
        }
        if self.result != Type::Void && !returns {
            let ty = shown(self.result, "");
            return err("missing_return", function.body.close, &[("fn", self.name), ("type", &ty)]);
        }
        Ok(())
    }

    /// Checks a block's statements in the current scope; returns whether
    /// the block always returns.
    fn block_in_scope(&mut self, block: &Block) -> Result<bool> {
        let mut returns = false;
        for statement in &block.statements {
            if returns {
                return err("unreachable_code", statement.pos, &[]);
            }
            returns = self.statement(statement)?;
        }
        Ok(returns)
    }

    fn block(&mut self, block: &Block) -> Result<bool> {
        self.scopes.push(Vec::new());
        let returns = self.block_in_scope(block);
        self.scopes.pop();
        returns
    }

    /// Checks one statement; returns whether it always returns.
    fn statement(&mut self, statement: &Statement) -> Result<bool> {
        match &statement.kind {
            StatementKind::Declare { mutable, name, name_pos, ty, init } => {
                let kind = if *mutable { LocalKind::Var } else { LocalKind::Let };
                self.declare(name, *name_pos, kind, ty)?;
                let declared = self.locals.last().expect("just declared").ty;
                self.declaring = Some(name.clone());
                self.expr(init, &Want::Declaration { name, ty: declared })?;
                self.declaring = None;
                self.bring_into_scope();
            }
            StatementKind::Assign { name, name_pos, value } => {
                let ty = self.assign_target(name, *name_pos)?;
                self.expr(value, &Want::Assignment { name, ty })?;
            }
            StatementKind::Discard(value) => self.expr(value, &Want::Discard)?,
            StatementKind::If { cond, then, otherwise } => {
                self.expr(cond, &Want::Condition("if"))?;
                let then_returns = self.block(then)?;
                let else_returns = match otherwise {
                    None => false,
                    Some(Else::Block(block)) => self.block(block)?,
                    Some(Else::If(statement)) => self.statement(statement)?,
                };
                return Ok(then_returns && else_returns);
            }
            StatementKind::While { cond, body } => {
                self.expr(cond, &Want::Condition("while"))?;
                self.block(body)?;
            }
            StatementKind::Return(value) => {
                let f = ("fn", self.name);
                match (value, self.result) {
                    (None, Type::Void) => {}
                    (None, result) => {
                        let ty = shown(result, "");
                        return err("type_mismatch.return_missing", statement.pos, &[f, ("type", &ty)]);
                    }
                    (Some(_), Type::Void) => return err("type_mismatch.return_extra", statement.pos, &[f]),
                    (Some(value), result) => self.expr(value, &Want::Return(result))?,
                }
                return Ok(true);
            }
            StatementKind::Call(call) => self.call(call, &Want::Statement)?,
        }
        Ok(false)
    }

    /// Resolves an assignment's target; returns its type.
    fn assign_target(&mut self, name: &str, pos: Pos) -> Result<Type> {
        let Some(i) = self.visible(name) else {
            if self.is_function(name) {
                return err("not_assignable.function", pos, &[("name", name)]);
            }
            return self.unknown_value(name, pos, true);
        };
        let local = &mut self.locals[i];
        let vars: &[(&str, &str)] =
            &[("name", name), ("t", &local.ty_text), ("line", &local.pos.line.to_string())];
        match local.kind {
            LocalKind::Var => {
                local.assigned = true;
                Ok(local.ty)
            }
            LocalKind::Let => err("not_assignable.let", pos, vars),
            LocalKind::Param => err("not_assignable.parameter", pos, vars),
        }
    }

    /// Checks that a value of type `ty` at `pos` fits what the context wants.
    fn fits(&self, ty: Type, want: &Want, pos: Pos) -> Result<()> {
        let actual = shown(ty, "");
        let a = ("actual", actual.as_str());
        let (wanted, key, vars): (Type, &str, Vec<(&str, &str)>) = match *want {
            Want::Arg { callee: "print", expected, .. } => (expected, "type_mismatch.print_argument", vec![a]),
            Want::Arg { callee, index, expected, expected_text, signature } => {
                let key = if ty == Type::Str { "type_mismatch.string_argument" } else { "type_mismatch.argument" };
                return self.fits_arg(ty, key, expected, expected_text, callee, index, signature, &actual, pos);
            }
            Want::Condition(kw) => (Type::Bool, "type_mismatch.condition", vec![("kw", kw), a]),
            Want::Declaration { name, ty: wanted } => {
                (wanted, "type_mismatch.declaration", vec![("name", name), ("type", shown_static(wanted)), a])
            }
            Want::Assignment { name, ty: wanted } => {
                (wanted, "type_mismatch.assignment", vec![("name", name), ("type", shown_static(wanted)), a])
            }
            Want::Return(wanted) => {
                (wanted, "type_mismatch.return_value", vec![("fn", self.name), ("type", shown_static(wanted)), a])
            }
            Want::Discard | Want::Statement => return Ok(()),
        };
        if ty == wanted || ty == Type::Unknown || wanted == Type::Unknown {
            Ok(())
        } else {
            err(key, pos, &vars)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fits_arg(
        &self,
        ty: Type,
        key: &str,
        expected: Type,
        expected_text: &str,
        callee: &str,
        index: usize,
        signature: &str,
        actual: &str,
        pos: Pos,
    ) -> Result<()> {
        if ty == expected || ty == Type::Unknown || (expected == Type::Unknown && ty != Type::Str) {
            return Ok(());
        }
        let expected = shown(expected, expected_text);
        let index = index.to_string();
        err(
            key,
            pos,
            &[
                ("i", &index),
                ("name", callee),
                ("expected", &expected),
                ("actual", actual),
                ("signature", signature),
            ],
        )
    }

    fn expr(&mut self, expr: &Expr, want: &Want) -> Result<()> {
        match expr {
            Expr::Int(_, pos) => self.fits(Type::I64, want, *pos),
            Expr::Bool(_, pos) => self.fits(Type::Bool, want, *pos),
            Expr::Str(_, pos) => match want {
                Want::Arg { .. } => self.fits(Type::Str, want, *pos),
                _ => err("type_mismatch.string", *pos, &[]),
            },
            Expr::Name(name, pos) => match self.visible(name) {
                Some(i) => {
                    self.locals[i].read = true;
                    self.fits(self.locals[i].ty, want, *pos)
                }
                None => self.unknown_value(name, *pos, false),
            },
            Expr::Call(call) => self.call(call, want),
        }
    }

    fn call(&mut self, call: &Call, want: &Want) -> Result<()> {
        let name = call.name.as_str();
        let (params, result, signature): (Vec<(Type, String)>, Type, String) =
            if let Some(sig) = self.signatures.get(name) {
                self.calls.push((self.current, sig.index, call.pos));
                (sig.params.clone(), sig.result, sig.shown.clone())
            } else if let Some(b) = builtin(name) {
                let params = b.params.iter().map(|&t| (t, t.name().to_string())).collect();
                (params, b.result, b.signature(name))
            } else {
                return self.unknown_call(name, call.pos);
            };
        let n = ("name", name);
        if call.args.len() != params.len() {
            let count = |k: usize| match k {
                0 => "no arguments".to_string(),
                1 => "1 argument".to_string(),
                k => format!("{k} arguments"),
            };
            let (args_n, args_m) = (count(params.len()), count(call.args.len()));
            return err(
                "wrong_arity",
                call.pos,
                &[n, ("args_n", &args_n), ("args_m", &args_m), ("signature", &signature)],
            );
        }
        match want {
            Want::Statement => {
                if result != Type::Void {
                    return err("unused_result", call.pos, &[n]);
                }
            }
            Want::Discard if result == Type::Void => return err("void_value.discard", call.pos, &[n]),
            _ if result == Type::Void => return err("void_value", call.pos, &[n]),
            _ => self.fits(result, want, call.pos)?,
        }
        for (index, (arg, (param, text))) in call.args.iter().zip(&params).enumerate() {
            let want = Want::Arg {
                callee: name,
                index: index + 1,
                expected: *param,
                expected_text: text,
                signature: &signature,
            };
            self.expr(arg, &want)?;
        }
        Ok(())
    }
}

/// `shown` for a known type.
fn shown_static(ty: Type) -> &'static str {
    match ty {
        Type::I64 => "`i64`",
        Type::Bool => "`bool`",
        _ => "a string",
    }
}

/// The first call in source order that is part of a cycle, if any.
fn find_recursion(count: usize, calls: &[(usize, usize, Pos)]) -> Option<(usize, usize, Pos)> {
    let mut edges = vec![Vec::new(); count];
    for &(from, to, _) in calls {
        edges[from].push(to);
    }
    let reaches = |start: usize, goal: usize| {
        let mut seen = vec![false; count];
        let mut stack = vec![start];
        while let Some(f) = stack.pop() {
            if f == goal {
                return true;
            }
            if !std::mem::replace(&mut seen[f], true) {
                stack.extend(&edges[f]);
            }
        }
        false
    };
    calls.iter().find(|&&(from, to, _)| reaches(to, from)).copied()
}

fn signature_of(index: usize, f: &Function) -> Signature {
    let params: Vec<(Type, String)> = f.params.iter().map(|p| (resolve_type(&p.ty), p.ty.name.clone())).collect();
    let listed: Vec<String> = f.params.iter().map(|p| format!("{}: {}", p.name, p.ty.name)).collect();
    let suffix = f.result.as_ref().map_or(String::new(), |t| format!(": {}", t.name));
    Signature {
        index,
        name_pos: f.name_pos,
        params,
        result: f.result.as_ref().map_or(Type::Void, resolve_type),
        shown: format!("`{}({}){suffix}`", f.name, listed.join(", ")),
    }
}

pub fn check(program: &Program) -> Result<()> {
    let mut signatures: HashMap<String, Signature> = HashMap::new();
    for (index, f) in program.functions.iter().enumerate() {
        if is_reserved(&f.name) {
            return reserved_error(&f.name, f.name_pos, "function");
        }
        if let Some(first) = signatures.get(&f.name) {
            let line = first.name_pos.line.to_string();
            return err("duplicate_function", f.name_pos, &[("name", &f.name), ("line", &line)]);
        }
        signatures.insert(f.name.clone(), signature_of(index, f));
    }

    let mut calls = Vec::new();
    for (index, f) in program.functions.iter().enumerate() {
        FunctionChecker {
            signatures: &signatures,
            calls: &mut calls,
            current: index,
            name: &f.name,
            result: Type::Void,
            declared: collect_declared(f),
            declaring: None,
            locals: Vec::new(),
            scopes: Vec::new(),
        }
        .check_function(f)?;
    }

    match program.functions.iter().find(|f| f.name == "main") {
        None => return err("missing_main", program.end, &[]),
        Some(main) if !main.params.is_empty() => return err("bad_main.parameters", main.name_pos, &[]),
        Some(main) if main.result.is_some() => return err("bad_main.result", main.name_pos, &[]),
        Some(_) => {}
    }

    if let Some((from, to, pos)) = find_recursion(program.functions.len(), &calls) {
        let caller = program.functions[from].name.as_str();
        if from == to {
            return err("recursion.self", pos, &[("fn", caller)]);
        }
        let callee = program.functions[to].name.as_str();
        return err("recursion.cycle", pos, &[("fn", caller), ("callee", callee)]);
    }
    Ok(())
}
