//! C99 emission (SPEC.md section 9). Runs only on a checked program.
//!
//! Every call is evaluated into its own temporary `t_N` (or, for a `void`
//! call, its own statement) in left-to-right order, so each C statement
//! holds at most one call. Operands of C operators are always temporaries,
//! which keeps clang from warning about constant or self comparisons.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use crate::ast::*;
use crate::builtins::{builtin, Emit, Type};

struct Emitter<'a> {
    results: &'a HashMap<&'a str, Type>,
    out: String,
    indent: usize,
    temps: usize,
}

fn type_of(ty: &TypeName) -> Type {
    Type::from_name(&ty.name).expect("checked program has only known types")
}

/// A C string literal for `bytes`: printable ASCII stays as is except `"`,
/// `\` and `?` (which could start a trigraph); everything else is a
/// three-digit octal escape.
fn c_string(value: &str) -> String {
    let mut s = String::from("\"");
    for &b in value.as_bytes() {
        if (0x20..=0x7e).contains(&b) && !matches!(b, b'"' | b'\\' | b'?') {
            s.push(b as char);
        } else {
            let _ = write!(s, "\\{b:03o}");
        }
    }
    s.push('"');
    s
}

impl Emitter<'_> {
    fn line(&mut self, text: &str) {
        for _ in 0..self.indent {
            self.out.push_str("    ");
        }
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn temp(&mut self, ty: Type, value: &str) -> String {
        self.temps += 1;
        let name = format!("t_{}", self.temps);
        self.line(&format!("{} {name} = {value};", ty.c_name()));
        name
    }

    /// An operand that is a temporary: copies anything else into one.
    fn as_temp(&mut self, ty: Type, operand: String) -> String {
        if operand.starts_with("t_") {
            operand
        } else {
            self.temp(ty, &operand)
        }
    }

    /// Emits the statements that evaluate `expr` and returns a C operand
    /// for its value (empty for a `void` call).
    fn expr(&mut self, expr: &Expr) -> String {
        match expr {
            Expr::Int(value, _) => value.to_string(),
            Expr::Bool(value, _) => value.to_string(),
            Expr::Name(name, _) => format!("v_{name}"),
            Expr::Str(..) => unreachable!("strings appear only as the argument of print"),
            Expr::Call(call) => self.call(call),
        }
    }

    fn call(&mut self, call: &Call) -> String {
        if call.name == "print" {
            let Some(Expr::Str(value, _)) = call.args.first() else {
                unreachable!("checked: print takes a string literal")
            };
            self.line(&format!("motl_print({}, {});", c_string(value), value.len()));
            return String::new();
        }
        let args: Vec<String> = call.args.iter().map(|a| self.expr(a)).collect();
        let (callee, result) = match builtin(&call.name) {
            Some(b) => match b.emit {
                Emit::Runtime(f) => (f.to_string(), b.result),
                Emit::Binary(op) => {
                    let operand = b.params[0];
                    let mut args = args.into_iter().map(|a| self.as_temp(operand, a));
                    let (l, r) = (args.next().unwrap_or_default(), args.next().unwrap_or_default());
                    return self.temp(Type::Bool, &format!("{l} {op} {r}"));
                }
                Emit::Not => {
                    let operand = self.as_temp(Type::Bool, args.concat());
                    return self.temp(Type::Bool, &format!("!{operand}"));
                }
            },
            None => (format!("m_{}", call.name), self.results[call.name.as_str()]),
        };
        let invocation = format!("{callee}({})", args.join(", "));
        if result == Type::Void {
            self.line(&format!("{invocation};"));
            String::new()
        } else {
            self.temp(result, &invocation)
        }
    }

    fn block(&mut self, block: &Block) {
        self.indent += 1;
        for statement in &block.statements {
            self.statement(statement);
        }
        self.indent -= 1;
    }

    fn statement(&mut self, statement: &Statement) {
        match &statement.kind {
            StatementKind::Declare { name, ty, init, .. } => {
                let value = self.expr(init);
                self.line(&format!("{} v_{name} = {value};", type_of(ty).c_name()));
            }
            StatementKind::Assign { name, value, .. } => {
                let value = self.expr(value);
                self.line(&format!("v_{name} = {value};"));
            }
            StatementKind::Discard(value) => {
                let value = self.expr(value);
                self.line(&format!("(void){value};"));
            }
            StatementKind::If { .. } => self.if_statement(statement),
            StatementKind::While { cond, body } => {
                self.line("while (1) {");
                self.indent += 1;
                let cond = self.expr(cond);
                self.line(&format!("if (!{cond}) break;"));
                self.indent -= 1;
                self.block(body);
                self.line("}");
            }
            StatementKind::Return(None) => self.line("return;"),
            StatementKind::Return(Some(value)) => {
                let value = self.expr(value);
                self.line(&format!("return {value};"));
            }
            StatementKind::Call(call) => {
                self.call(call);
            }
        }
    }

    fn if_statement(&mut self, statement: &Statement) {
        let StatementKind::If { cond, then, otherwise } = &statement.kind else {
            unreachable!("only called on if statements")
        };
        let cond = self.expr(cond);
        self.line(&format!("if ({cond}) {{"));
        self.block(then);
        match otherwise {
            None => self.line("}"),
            Some(Else::Block(block)) => {
                self.line("} else {");
                self.block(block);
                self.line("}");
            }
            Some(Else::If(nested)) => {
                self.line("} else {");
                self.indent += 1;
                self.if_statement(nested);
                self.indent -= 1;
                self.line("}");
            }
        }
    }
}

fn prototype(f: &Function) -> String {
    let result = f.result.as_ref().map_or(Type::Void, type_of);
    let params = if f.params.is_empty() {
        "void".to_string()
    } else {
        let params: Vec<String> =
            f.params.iter().map(|p| format!("{} v_{}", type_of(&p.ty).c_name(), p.name)).collect();
        params.join(", ")
    };
    format!("static {} m_{}({params})", result.c_name(), f.name)
}

/// Names of user functions that some function calls.
fn called_functions(program: &Program) -> HashSet<String> {
    fn expr(e: &Expr, out: &mut HashSet<String>) {
        if let Expr::Call(c) = e {
            call(c, out);
        }
    }
    fn call(c: &Call, out: &mut HashSet<String>) {
        out.insert(c.name.clone());
        c.args.iter().for_each(|a| expr(a, out));
    }
    fn block(b: &Block, out: &mut HashSet<String>) {
        b.statements.iter().for_each(|s| statement(s, out));
    }
    fn statement(s: &Statement, out: &mut HashSet<String>) {
        match &s.kind {
            StatementKind::Declare { init: e, .. }
            | StatementKind::Assign { value: e, .. }
            | StatementKind::Discard(e)
            | StatementKind::Return(Some(e)) => expr(e, out),
            StatementKind::If { cond, then, otherwise } => {
                expr(cond, out);
                block(then, out);
                match otherwise {
                    Some(Else::Block(b)) => block(b, out),
                    Some(Else::If(s)) => statement(s, out),
                    None => {}
                }
            }
            StatementKind::While { cond, body } => {
                expr(cond, out);
                block(body, out);
            }
            StatementKind::Return(None) => {}
            StatementKind::Call(c) => call(c, out),
        }
    }
    let mut out = HashSet::new();
    program.functions.iter().for_each(|f| block(&f.body, &mut out));
    out
}

pub fn emit(program: &Program) -> String {
    let results: HashMap<&str, Type> = program
        .functions
        .iter()
        .map(|f| (f.name.as_str(), f.result.as_ref().map_or(Type::Void, type_of)))
        .collect();
    let called = called_functions(program);
    let mut e = Emitter { results: &results, out: String::new(), indent: 0, temps: 0 };

    e.line("/* Generated by motlc (Rust). */");
    e.line("#include \"motl_rt.h\"");
    e.line("");
    for f in &program.functions {
        // A function nothing calls would trip -Wunused-function.
        let unused = if f.name != "main" && !called.contains(&f.name) {
            " __attribute__((unused))"
        } else {
            ""
        };
        e.line(&format!("{}{unused};", prototype(f)));
    }
    for f in &program.functions {
        e.line("");
        e.line(&format!("{} {{", prototype(f)));
        e.temps = 0;
        e.block(&f.body);
        e.line("}");
    }
    e.line("");
    e.line("int main(void) {");
    e.line("    motl_start();");
    e.line("    m_main();");
    e.line("    return motl_finish();");
    e.line("}");
    e.out
}
