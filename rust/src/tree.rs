//! `motlc tree FILE`: the syntax tree a file parses to, one node a line,
//! for comparing with the front end written in MotL (selfhost/front,
//! `make selfhost-front`). It is not part of the language: rust/README.md
//! documents it.
//!
//! Each line is a node: its kind, its position, and what it names, one
//! space between. Its children follow, one space further in. A block shows
//! where it opens and where it closes; a call where its `(` and `)` are.

use crate::ast::*;
use crate::error::Pos;

struct Printer {
    out: String,
    depth: usize,
}

impl Printer {
    fn line(&mut self, words: &[&str]) {
        for _ in 0..self.depth {
            self.out.push(' ');
        }
        self.out.push_str(&words.join(" "));
        self.out.push('\n');
    }

    /// A line for a node, then its children, one level in.
    fn node(&mut self, words: &[&str], children: impl FnOnce(&mut Printer)) {
        self.line(words);
        self.depth += 1;
        children(self);
        self.depth -= 1;
    }

    fn module(&mut self, m: &Module) {
        for u in &m.uses {
            let at = at(u.pos());
            self.line(&["use", &at, &u.path()]);
        }
        for item in &m.items {
            self.item(item);
        }
    }

    fn item(&mut self, item: &Item) {
        match item {
            Item::Function(f) => {
                let mut words = vec!["function".to_string(), at(f.name_pos), f.name.clone()];
                if f.public {
                    words.push("public".to_string());
                }
                if f.realtime {
                    words.push("realtime".to_string());
                }
                self.node(&strs(&words), |p| {
                    for q in &f.params {
                        let mut words = vec!["parameter".to_string(), at(q.pos), q.name.clone()];
                        if q.mode != Mode::View {
                            words.push(q.mode.word().to_string());
                        }
                        p.node(&strs(&words), |p| p.ty(&q.ty));
                    }
                    if let Some(t) = &f.result {
                        p.node(&["returns"], |p| p.ty(t));
                    }
                    if let Some(t) = &f.fails {
                        p.node(&["fails"], |p| p.ty(t));
                    }
                    if let Some(r) = &f.recurses {
                        p.line(&["recurses", &at(r.value_pos), &r.text]);
                    }
                    p.block(&f.body);
                });
            }
            Item::Struct(s) => {
                let words = public(vec!["struct".to_string(), at(s.name_pos), s.name.clone()], s.public);
                self.node(&strs(&words), |p| {
                    for ((name, pos, ty), mark) in s.fields.iter().zip(&s.edit) {
                        let mut words = vec!["field".to_string(), at(*pos), name.clone()];
                        if mark.is_some() {
                            words.push("edit".to_string());
                        }
                        p.node(&strs(&words), |p| p.ty(ty));
                    }
                });
            }
            Item::Enum(e) => {
                let words = public(vec!["choice".to_string(), at(e.name_pos), e.name.clone()], e.public);
                self.node(&strs(&words), |p| {
                    for v in &e.variants {
                        p.node(&["variant", &at(v.pos), &v.name], |p| p.fields(&v.fields));
                    }
                });
            }
            Item::Const(c) => {
                let words = public(vec!["constant".to_string(), at(c.name_pos), c.name.clone()], c.public);
                self.node(&strs(&words), |p| {
                    p.ty(&c.ty);
                    p.expr(&c.value);
                });
            }
            Item::Number(n) => {
                let words = vec!["number".to_string(), at(n.name_pos), n.name.clone(), at(n.base_pos), n.base.clone()];
                self.line(&strs(&public(words, n.public)));
            }
            Item::Test(t) => self.node(&["test", &at(t.pos)], |p| p.block(&t.body)),
        }
    }

    fn fields(&mut self, fields: &[(String, Pos, TypeExpr)]) {
        for (name, pos, ty) in fields {
            self.node(&["field", &at(*pos), name], |p| p.ty(ty));
        }
    }

    fn ty(&mut self, t: &TypeExpr) {
        let pos = at(t.pos);
        match &t.kind {
            TypeExprKind::Array { size_text, elem, .. } => {
                let size = if size_text.is_empty() { "-" } else { size_text.as_str() };
                self.node(&["array", &pos, size], |p| p.ty(elem));
            }
            TypeExprKind::Slice(inner) => self.node(&["slice", &pos], |p| p.ty(inner)),
            TypeExprKind::Optional(inner) => self.node(&["optional", &pos], |p| p.ty(inner)),
            TypeExprKind::Queue(inner) => self.node(&["queue", &pos], |p| p.ty(inner)),
            TypeExprKind::Table(inner) => self.node(&["table", &pos], |p| p.ty(inner)),
            TypeExprKind::List(inner) => self.node(&["list", &pos], |p| p.ty(inner)),
            TypeExprKind::Named { module, name, name_pos } => match module {
                Some((module, _)) => self.line(&["name", &pos, &format!("{module}.{name}"), &at(*name_pos)]),
                None => self.line(&["name", &pos, name]),
            },
        }
    }

    fn block(&mut self, b: &Block) {
        self.node(&["block", &at(b.open), &at(b.close)], |p| {
            for s in &b.statements {
                p.statement(s);
            }
        });
    }

    fn handler(&mut self, h: &Option<ElseClause>) {
        let Some(h) = h else { return };
        let mut words = vec!["otherwise".to_string(), at(h.pos)];
        if let Binding::Name(_, pos) = &h.binding {
            words.push("failure".to_string());
            words.push(at(*pos));
        }
        self.node(&strs(&words), |p| p.block(&h.block));
    }

    fn statement(&mut self, s: &Statement) {
        let pos = at(s.pos);
        match &s.kind {
            StatementKind::Declare { mutable, name, ty, init, otherwise, .. } => {
                let word = if *mutable { "mutable" } else { "let" };
                self.node(&[word, &pos, name], |p| {
                    p.ty(ty);
                    p.expr(init);
                    p.handler(otherwise);
                });
            }
            StatementKind::Assign { target, value, otherwise, .. } => self.node(&["set", &pos], |p| {
                p.path(target);
                p.expr(value);
                p.handler(otherwise);
            }),
            StatementKind::Discard { value, otherwise } => self.node(&["discard", &pos], |p| {
                p.expr(value);
                p.handler(otherwise);
            }),
            StatementKind::Call { call, otherwise } => self.node(&["call", &pos], |p| {
                p.expr(call);
                p.handler(otherwise);
            }),
            StatementKind::If { cond, then, otherwise } => self.node(&["if", &pos], |p| {
                p.expr(cond);
                p.block(then);
                match otherwise {
                    Some(Else::Block(b)) => p.node(&["else"], |p| p.block(b)),
                    Some(Else::If(s)) => p.statement(s),
                    None => {}
                }
            }),
            StatementKind::While { cond, body } => self.node(&["while", &pos], |p| {
                p.expr(cond);
                p.block(body);
            }),
            StatementKind::For { name, lo, hi, body, .. } => self.node(&["for", &pos, name], |p| {
                p.expr(lo);
                if let Some(hi) = hi {
                    p.node(&["until"], |p| p.expr(hi));
                }
                p.block(body);
            }),
            StatementKind::Match { value, arms, else_arm, close } => self.node(&["match", &pos, &at(*close)], |p| {
                p.expr(value);
                for arm in arms {
                    p.node(&["when"], |p| {
                        for v in &arm.values {
                            p.expr(v);
                        }
                        if let Some((name, pos)) = &arm.binding {
                            p.line(&["as", &at(*pos), name]);
                        }
                        p.block(&arm.block);
                    });
                }
                if let Some((pos, b)) = else_arm {
                    p.node(&["else", &at(*pos)], |p| p.block(b));
                }
            }),
            StatementKind::Return { value, otherwise } => self.node(&["return", &pos], |p| {
                if let Some(v) = value {
                    p.expr(v);
                }
                p.handler(otherwise);
            }),
            StatementKind::Fail(value) => self.node(&["fail", &pos], |p| p.expr(value)),
            StatementKind::Break => self.line(&["break", &pos]),
            StatementKind::Continue => self.line(&["continue", &pos]),
            StatementKind::Together(b) => self.node(&["together", &pos], |p| p.block(b)),
        }
    }

    fn expr(&mut self, e: &Expr) {
        let pos = at(e.pos);
        match &e.kind {
            ExprKind::Int(value) => self.line(&["integer", &pos, &value.to_string()]),
            ExprKind::Float => self.line(&["float", &pos, &e.text]),
            ExprKind::Str(_) => self.line(&["string", &pos]),
            ExprKind::Bool(value) => self.line(&[if *value { "true" } else { "false" }, &pos]),
            ExprKind::None => self.line(&["none", &pos]),
            ExprKind::Some(inner) => self.node(&["some", &pos], |p| p.expr(inner)),
            ExprKind::Convert { kind, ty, value } => self.node(&[kind.word(), &pos], |p| {
                p.expr(value);
                p.ty(ty);
            }),
            ExprKind::Array(elems) => self.node(&["array", &pos], |p| {
                for e in elems {
                    p.expr(e);
                }
            }),
            ExprKind::Path(path) => self.path(path),
            ExprKind::Call { callee, open, args, close, made } => {
                let mut words = vec!["call".to_string(), pos, at(*open), at(*close)];
                if let Some(made) = made {
                    words.push("make".to_string());
                    words.push(at(*made));
                }
                self.node(&strs(&words), |p| {
                    p.path(callee);
                    for arg in args {
                        let mut words = vec!["argument".to_string(), at(arg.pos)];
                        if arg.mode != Mode::View {
                            words.push(arg.mode.word().to_string());
                        }
                        if !arg.label.is_empty() {
                            words.push(arg.label.clone());
                            words.push(at(arg.label_pos));
                        }
                        p.node(&strs(&words), |p| p.expr(&arg.expr));
                    }
                });
            }
            // The checker makes these from calls; the parser never does.
            ExprKind::Struct { .. } => self.line(&["struct", &pos]),
        }
    }

    fn path(&mut self, path: &Path) {
        self.node(&["path", &at(path.root_pos), &path.root], |p| {
            for part in &path.parts {
                match part {
                    PathPart::Field { name, pos } => p.line(&["field", &at(*pos), name]),
                    PathPart::Index { index, open } => p.node(&["index", &at(*open)], |p| p.expr(index)),
                    PathPart::Slice { lo, hi, open, dots } => p.node(&["slice", &at(*open), &at(*dots)], |p| {
                        p.expr(lo);
                        p.expr(hi);
                    }),
                }
            }
        });
    }
}

fn at(pos: Pos) -> String {
    format!("{}:{}", pos.line, pos.col)
}

fn public(mut words: Vec<String>, public: bool) -> Vec<String> {
    if public {
        words.push("public".to_string());
    }
    words
}

fn strs(words: &[String]) -> Vec<&str> {
    words.iter().map(String::as_str).collect()
}

/// The tree of a file that parses, as text.
pub fn print(module: &Module) -> String {
    let mut p = Printer { out: String::new(), depth: 0 };
    p.module(module);
    p.out
}
