//! One walk over the syntax tree, for the passes that only need to see
//! every node: which names a module mentions, which functions a body calls,
//! which names a body declares, and turning calls of a struct's name into
//! struct literals. A visitor overrides the hooks it needs.
//!
//! The walk is written once and made twice by `walker!`: `read` borrows the
//! tree, `write` may change it. The passes that follow control flow (the
//! checker in `body.rs`, the handle walk, the emitter) keep their own walks,
//! because each statement means something different to them.

use crate::ast::*;
use crate::error::Pos;

macro_rules! walker {
    ($($m:tt)?) => {
        /// The hooks. Each does nothing unless overridden.
        pub trait Visit {
            /// A type, before the types inside it.
            fn ty(&mut self, _t: &$($m)? TypeExpr) {}
            /// A path, before the expressions in its indexes.
            fn path(&mut self, _p: &$($m)? Path) {}
            /// An expression, after everything inside it.
            fn expr(&mut self, _e: &$($m)? Expr) {}
            /// A statement, before anything inside it. `close` is the end of
            /// the block it is in.
            fn statement(&mut self, _s: &$($m)? Statement, _close: Pos) {}
        }

        pub fn module<V: Visit + ?Sized>(v: &mut V, m: &$($m)? Module) {
            for i in &$($m)? m.items {
                item(v, i);
            }
        }

        pub fn item<V: Visit + ?Sized>(v: &mut V, i: &$($m)? Item) {
            match i {
                Item::Function(f) => {
                    for q in &$($m)? f.params {
                        ty(v, &$($m)? q.ty);
                    }
                    if let Some(t) = &$($m)? f.result {
                        ty(v, t);
                    }
                    if let Some(t) = &$($m)? f.fails {
                        ty(v, t);
                    }
                    block(v, &$($m)? f.body);
                }
                Item::Struct(s) => {
                    for field in &$($m)? s.fields {
                        ty(v, &$($m)? field.2);
                    }
                }
                Item::Const(c) => {
                    ty(v, &$($m)? c.ty);
                    expr(v, &$($m)? c.value);
                }
                Item::Test(t) => block(v, &$($m)? t.body),
                // its base is a built-in type's name
                Item::Number(_) => {}
                Item::Enum(e) => {
                    for variant in &$($m)? e.variants {
                        for field in &$($m)? variant.fields {
                            ty(v, &$($m)? field.2);
                        }
                    }
                }
            }
        }

        pub fn ty<V: Visit + ?Sized>(v: &mut V, t: &$($m)? TypeExpr) {
            v.ty(t);
            match &$($m)? t.kind {
                TypeExprKind::Array { elem, .. }
                | TypeExprKind::Slice(elem)
                | TypeExprKind::Optional(elem)
                | TypeExprKind::Queue(elem)
                | TypeExprKind::Table(elem)
                | TypeExprKind::List(elem) => ty(v, elem),
                TypeExprKind::Named { .. } => {}
            }
        }

        pub fn block<V: Visit + ?Sized>(v: &mut V, b: &$($m)? Block) {
            let close = b.close;
            for s in &$($m)? b.statements {
                statement(v, s, close);
            }
        }

        fn handler<V: Visit + ?Sized>(v: &mut V, o: &$($m)? Option<ElseClause>) {
            if let Some(o) = o {
                block(v, &$($m)? o.block);
            }
        }

        pub fn statement<V: Visit + ?Sized>(v: &mut V, s: &$($m)? Statement, close: Pos) {
            v.statement(s, close);
            match &$($m)? s.kind {
                StatementKind::Declare { ty: t, init, otherwise, .. } => {
                    ty(v, t);
                    expr(v, init);
                    handler(v, otherwise);
                }
                StatementKind::Assign { target, value, otherwise, .. } => {
                    path(v, target);
                    expr(v, value);
                    handler(v, otherwise);
                }
                StatementKind::Discard { value: x, otherwise } | StatementKind::Return { value: Some(x), otherwise } => {
                    expr(v, x);
                    handler(v, otherwise);
                }
                StatementKind::Call { call, otherwise } => {
                    expr(v, call);
                    handler(v, otherwise);
                }
                StatementKind::Fail(x) => expr(v, x),
                StatementKind::If { cond, then, otherwise } => {
                    expr(v, cond);
                    block(v, then);
                    match otherwise {
                        Some(Else::Block(b)) => block(v, b),
                        Some(Else::If(s)) => statement(v, s, close),
                        None => {}
                    }
                }
                StatementKind::While { cond, body } => {
                    expr(v, cond);
                    block(v, body);
                }
                StatementKind::For { lo, hi, body, .. } => {
                    expr(v, lo);
                    if let Some(hi) = hi {
                        expr(v, hi);
                    }
                    block(v, body);
                }
                StatementKind::Match { value, arms, else_arm, .. } => {
                    expr(v, value);
                    for a in arms {
                        for x in &$($m)? a.values {
                            expr(v, x);
                        }
                        block(v, &$($m)? a.block);
                    }
                    if let Some((_, b)) = else_arm {
                        block(v, b);
                    }
                }
                StatementKind::Together(calls) => block(v, calls),
                StatementKind::Return { value: None, .. } | StatementKind::Break | StatementKind::Continue => {}
            }
        }

        pub fn path<V: Visit + ?Sized>(v: &mut V, p: &$($m)? Path) {
            v.path(p);
            for part in &$($m)? p.parts {
                match part {
                    PathPart::Index { index, .. } => expr(v, index),
                    PathPart::Slice { lo, hi, .. } => {
                        expr(v, lo);
                        expr(v, hi);
                    }
                    PathPart::Field { .. } => {}
                }
            }
        }

        pub fn expr<V: Visit + ?Sized>(v: &mut V, e: &$($m)? Expr) {
            match &$($m)? e.kind {
                ExprKind::Some(x) => expr(v, x),
                ExprKind::Convert { ty: t, value, .. } => {
                    ty(v, t);
                    expr(v, value);
                }
                ExprKind::Array(xs) => {
                    for x in xs {
                        expr(v, x);
                    }
                }
                ExprKind::Path(p) => path(v, p),
                ExprKind::Call { callee, args, .. } => {
                    path(v, callee);
                    for a in args {
                        expr(v, &$($m)? a.expr);
                    }
                }
                ExprKind::Struct { name, fields, .. } => {
                    path(v, name);
                    for f in fields {
                        expr(v, &$($m)? f.2);
                    }
                }
                ExprKind::Int(_) | ExprKind::Float | ExprKind::Str(_) | ExprKind::Bool(_) | ExprKind::None => {}
            }
            v.expr(e);
        }
    };
}

/// The walk that borrows the tree.
pub mod read {
    use super::*;
    walker!();
}

/// The walk that may change the tree.
pub mod write {
    use super::*;
    walker!(mut);
}
