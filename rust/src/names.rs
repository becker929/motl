//! `motlc names INPUT`: what each name in a checked program means, for
//! comparing with the name resolution written in MotL (selfhost/names,
//! `make selfhost-names`). It is not part of the language: rust/README.md
//! documents it.
//!
//! It checks the program exactly as `motlc test` does. When the check
//! passes, it prints a table from the checker's own facts
//! (`check::Annot`): for each module, in module order, each name use the
//! checker resolved, in source order. When the first error is a name
//! error (`NAME_CODES`), it prints that error, as `motlc` does. Any other
//! first error isn't a name error, and says so: the MotL side can't be
//! compared there.

use crate::ast::*;
use crate::check::{CallTarget, PathRoot, Program};
use crate::error::Pos;

/// The codes of name errors: SPEC.md section 11.2's `names` row, the
/// `use` and module errors, and the duplicates and reserved names of
/// declarations.
pub const NAME_CODES: &[&str] = &[
    "unknown_word",
    "unknown_type",
    "unknown_name",
    "unknown_field",
    "unknown_variant",
    "shadowing",
    "unused_variable",
    "var_never_assigned",
    "not_assignable",
    "unknown_module",
    "duplicate_use",
    "module_cycle",
    "unused_use",
    "not_public",
    "reserved_name",
    "duplicate_function",
    "duplicate_name",
    "duplicate_test",
    "duplicate_field",
    "duplicate_variant",
];

pub fn is_name_code(code: &str) -> bool {
    NAME_CODES.contains(&code)
}

/// The table: a `module PATH` line for each module, then a line for each
/// name use, by position: `LINE:COLUMN NAME` and what it means.
pub fn table(p: &Program) -> String {
    let mut out = String::new();
    for module in &p.modules {
        out.push_str(&format!("module {}\n", module.path));
        let mut lines = Lines { p, rows: Vec::new() };
        crate::walk::read::module(&mut lines, &module.ast);
        lines.rows.sort_by_key(|row| row.0);
        for (_, row) in lines.rows {
            out.push_str(&row);
            out.push('\n');
        }
    }
    out
}

struct Lines<'a> {
    p: &'a Program,
    rows: Vec<(Pos, String)>,
}

fn at(pos: Pos) -> String {
    format!("{}:{}", pos.line, pos.col)
}

fn kind_word(kind: crate::body::LocalKind) -> &'static str {
    use crate::body::LocalKind;
    match kind {
        LocalKind::Param(_) => "parameter",
        LocalKind::Let => "let",
        LocalKind::Var => "mutable",
        LocalKind::For => "for",
        LocalKind::Binding => "failure",
        LocalKind::Arm => "arm",
    }
}

impl Lines<'_> {
    /// A module's path, for an item of module `m`.
    fn module_path(&self, m: usize) -> &str {
        self.p.modules.get(m).map_or("", |md| md.path.as_str())
    }

    fn root(&self, path: &Path) -> Option<String> {
        let an = &self.p.annot;
        let what = match an.path.get(path.id)? {
            PathRoot::Local => {
                let local = an.local.get(path.id)?;
                format!("local {} {}", at(local.pos), kind_word(local.kind))
            }
            PathRoot::Const(c) => {
                let info = self.p.consts.get(*c)?;
                format!("constant {}.{}", self.module_path(info.module), info.name)
            }
            PathRoot::Variant(e, k) => {
                let info = self.p.enums.get(*e)?;
                let variant = info.variants.get(*k as usize)?;
                match info.module {
                    Some(m) => format!("variant {}.{}.{}", self.module_path(m), info.name, variant),
                    None => format!("variant {}.{}", info.name, variant),
                }
            }
        };
        Some(format!("{} {} {}", at(path.root_pos), path.root, what))
    }
}

impl crate::walk::read::Visit for Lines<'_> {
    fn path(&mut self, path: &Path) {
        if let Some(row) = self.root(path) {
            self.rows.push((path.root_pos, row));
        }
    }

    fn expr(&mut self, e: &Expr) {
        let ExprKind::Call { callee, .. } = &e.kind else { return };
        let what = match self.p.annot.call.get(e.id) {
            Some(CallTarget::User(f)) => match self.p.funcs.get(*f) {
                Some(info) => format!("function {}.{}", self.module_path(info.module), info.name),
                None => return,
            },
            Some(CallTarget::Builtin | CallTarget::NegLiteral) => "built-in".to_string(),
            None => return,
        };
        let row = format!("{} {} {}", at(callee.root_pos), callee.root, what);
        self.rows.push((callee.root_pos, row));
    }
}

/// The table of `motlc names --declarations`, after steps 3 to 5 only:
/// a `module PATH` line for each module, then by position each item
/// (`LINE:COLUMN KIND NAME`), each field and variant, and what each type
/// named in a field means (`LINE:COLUMN type NAME built-in`, or the
/// item's module path and name).
pub fn declarations(p: &Program) -> String {
    let mut out = String::new();
    for (m, module) in p.modules.iter().enumerate() {
        out.push_str(&format!("module {}\n", module.path));
        let mut rows: Vec<(Pos, String)> = Vec::new();
        for item in &module.ast.items {
            let Some((name, pos)) = item.name() else { continue };
            let kind = item.kind().split(' ').next().unwrap_or("");
            rows.push((pos, format!("{} {kind} {name}", at(pos))));
            let fields: Vec<&(String, Pos, TypeExpr)> = match item {
                Item::Struct(s) => s.fields.iter().collect(),
                Item::Enum(e) => {
                    for v in &e.variants {
                        rows.push((v.pos, format!("{} variant {}", at(v.pos), v.name)));
                    }
                    e.variants.iter().flat_map(|v| v.fields.iter()).collect()
                }
                Item::Function(_) | Item::Const(_) | Item::Number(_) | Item::Test(_) => Vec::new(),
            };
            for (field, pos, te) in fields {
                rows.push((*pos, format!("{} field {field}", at(*pos))));
                type_rows(p, m, te, &mut rows);
            }
        }
        rows.sort_by_key(|row| row.0);
        for (_, row) in rows {
            out.push_str(&row);
            out.push('\n');
        }
    }
    out
}

/// A row for each type named in `te`, in module `m`.
fn type_rows(p: &Program, m: usize, te: &TypeExpr, rows: &mut Vec<(Pos, String)>) {
    let (module, name) = match &te.kind {
        TypeExprKind::Array { elem, .. } => return type_rows(p, m, elem, rows),
        TypeExprKind::Slice(e) | TypeExprKind::Optional(e) | TypeExprKind::Queue(e) | TypeExprKind::Table(e) | TypeExprKind::List(e) => {
            return type_rows(p, m, e, rows);
        }
        TypeExprKind::Named { module, name, .. } => (module, name),
    };
    let Some(own) = p.modules.get(m) else { return };
    let (target, written) = match module {
        None if crate::types::builtin_type(name).is_some() => {
            rows.push((te.pos, format!("{} type {name} built-in", at(te.pos))));
            return;
        }
        None => (Some(m), name.clone()),
        Some((use_name, _)) => (own.use_names.get(use_name).copied(), format!("{use_name}.{name}")),
    };
    let Some(target) = target.and_then(|t| p.modules.get(t)) else { return };
    if target.items.contains_key(name) {
        rows.push((te.pos, format!("{} type {written} {}.{name}", at(te.pos), target.path)));
    }
}
