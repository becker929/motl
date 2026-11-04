//! The syntax tree (SPEC.md section 4).

use crate::error::Pos;

pub struct Program {
    pub functions: Vec<Function>,
    /// The end position of the file, for `missing_main`.
    pub end: Pos,
}

pub struct Function {
    pub name: String,
    pub name_pos: Pos,
    pub params: Vec<Param>,
    pub result: Option<TypeName>,
    pub body: Block,
}

pub struct Param {
    pub name: String,
    pub pos: Pos,
    pub ty: TypeName,
}

pub struct TypeName {
    pub name: String,
    pub pos: Pos,
}

pub struct Block {
    pub statements: Vec<Statement>,
    /// The position of the closing `}`.
    pub close: Pos,
}

pub struct Statement {
    pub pos: Pos,
    pub kind: StatementKind,
}

pub enum StatementKind {
    /// `let` (mutable: false) or `var` (mutable: true).
    Declare { mutable: bool, name: String, name_pos: Pos, ty: TypeName, init: Expr },
    Assign { name: String, name_pos: Pos, value: Expr },
    Discard(Expr),
    If { cond: Expr, then: Block, otherwise: Option<Else> },
    While { cond: Expr, body: Block },
    Return(Option<Expr>),
    Call(Call),
}

pub enum Else {
    Block(Block),
    /// An `else if`: the statement is always `StatementKind::If`.
    If(Box<Statement>),
}

pub enum Expr {
    Int(i64, Pos),
    Str(String, Pos),
    Bool(bool, Pos),
    Name(String, Pos),
    Call(Call),
}

pub struct Call {
    pub name: String,
    pub pos: Pos,
    pub args: Vec<Expr>,
}
