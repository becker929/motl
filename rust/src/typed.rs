//! `motlc types INPUT`: the type of every value in a checked program, for
//! comparing with the type checks written in MotL (selfhost/types, `make
//! selfhost-types`). It is not part of the language: rust/README.md
//! documents it.
//!
//! It checks the program exactly as `motlc test` does. When the check
//! passes, it prints each type written in the program, resolved, as
//! messages show it: for each module, in module order, a line for each
//! type a declaration, a parameter, a result, `fails`, a constant, a
//! field or a conversion names, and a line `= TYPE` for each value the
//! checks gave a type (`Annot::ty`), by position; at one position a
//! type written comes before a value. When the first error is a
//! name error or a type error (`TYPE_CODES`), it prints that error, as
//! `motlc` does. Any other first error, a parse error or one of the
//! proofs (index proofs, handles, `realtime`, threads), isn't a type
//! error, and says so.

use crate::ast::*;
use crate::check::{Program, TypePlace};
use crate::error::Pos;

/// The codes of type errors: SPEC.md section 11.2's `values`, `modes`,
/// `errors` and `flow` rows, the declarations and program rules that aren't
/// names, and `make`. Left for the proofs: `unproven_index`,
/// `exclusive_access`, `not_realtime`, `together_call`, `handle_copy` and
/// the handle walk's codes.
pub const TYPE_CODES: &[&str] = &[
    "wrong_arity",
    "wrong_label",
    "type_mismatch",
    "void_value",
    "unused_result",
    "literal_range",
    "no_type_context",
    "array_length",
    "missing_field",
    "field_order",
    "bad_conversion",
    "not_callable",
    "not_indexable",
    "variant_data",
    "struct_needs_make",
    "make_not_struct",
    "mode_mismatch",
    "not_a_place",
    "unhandled_error",
    "bad_else",
    "else_not_ending",
    "silent_handler",
    "unreachable_code",
    "missing_return",
    "break_outside",
    "missing_arm",
    "duplicate_arm",
    "match_else",
    "arm_binding",
    "recursive_type",
    "not_constant",
    "bad_array_size",
    "slice_position",
    "handle_in_value",
    "number_base",
    "data_file",
    "missing_main",
    "bad_main",
    "recursion",
    "bad_depth",
];

/// Whether `code` is a name error or a type error.
pub fn is_type_code(code: &str) -> bool {
    TYPE_CODES.contains(&code) || crate::names::is_name_code(code)
}

/// The table: a `module PATH` line for each module, then a line for each
/// type written in it, by position: `LINE:COLUMN TYPE`. A type inside
/// another has no line of its own.
pub fn table(p: &Program) -> String {
    let mut out = String::new();
    for (m, module) in p.modules.iter().enumerate() {
        out.push_str(&format!("module {}\n", module.path));
        let mut lines = Lines { p, m, rows: Vec::new(), inner: Vec::new(), values: Vec::new() };
        crate::walk::read::module(&mut lines, &module.ast);
        let inner = lines.inner;
        let mut rows: Vec<(Pos, String)> = lines.rows.into_iter().filter(|row| !inner.contains(&row.0)).collect();
        rows.extend(lines.values);
        // a stable sort: at one place, a type written before a value
        rows.sort_by_key(|row| row.0);
        for (pos, shown) in rows {
            out.push_str(&format!("{}:{} {shown}\n", pos.line, pos.col));
        }
    }
    out
}

struct Lines<'a> {
    p: &'a Program,
    m: usize,
    rows: Vec<(Pos, String)>,
    /// Where the types inside other types are.
    inner: Vec<Pos>,
    /// The type of each value, by its place: `= TYPE`.
    values: Vec<(Pos, String)>,
}

impl Lines<'_> {
    /// A type as messages show it; an array whose length a constant's
    /// value gives is `array of T`.
    fn shown(&self, t: &TypeExpr) -> String {
        match &t.kind {
            TypeExprKind::Array { size_text, elem, .. } if size_text.is_empty() => {
                format!("array of {}", self.shown(elem))
            }
            TypeExprKind::Array { .. }
            | TypeExprKind::Slice(_)
            | TypeExprKind::Optional(_)
            | TypeExprKind::Queue(_)
            | TypeExprKind::Table(_)
            | TypeExprKind::List(_)
            | TypeExprKind::Named { .. } => self.p.show_bare(&self.p.quiet_type(t, self.m, TypePlace::Value), self.m),
        }
    }
}

impl crate::walk::read::Visit for Lines<'_> {
    fn ty(&mut self, t: &TypeExpr) {
        match &t.kind {
            TypeExprKind::Array { elem, .. }
            | TypeExprKind::Slice(elem)
            | TypeExprKind::Optional(elem)
            | TypeExprKind::Queue(elem)
            | TypeExprKind::Table(elem)
            | TypeExprKind::List(elem) => self.inner.push(elem.pos),
            TypeExprKind::Named { .. } => {}
        }
        let shown = self.shown(t);
        self.rows.push((t.pos, shown));
    }

    fn expr(&mut self, e: &Expr) {
        if let Some(t) = self.p.annot.ty.get(e.id) {
            let shown = self.p.show_bare(t, self.m);
            self.values.push((e.pos, format!("= {shown}")));
        }
    }
}
