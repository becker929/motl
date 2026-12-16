//! The syntax tree (SPEC.md section 4).

use crate::error::Pos;

/// The number of an expression, unique in the program. The parser numbers
/// nodes as it makes them; the checker's facts about a node are kept in a
/// table under its number (`check::Annot`), never under its address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExprId(pub u32);

/// The number of a statement, unique in the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StmtId(pub u32);

/// The number of a path, unique in the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PathId(pub u32);

/// The next free number of each kind. A program's modules are parsed in
/// turn, each starting where the last one stopped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ids {
    pub expr: u32,
    pub stmt: u32,
    pub path: u32,
}

impl Ids {
    pub fn expr(&mut self) -> ExprId {
        let id = ExprId(self.expr);
        self.expr = self.expr.saturating_add(1);
        id
    }
    pub fn stmt(&mut self) -> StmtId {
        let id = StmtId(self.stmt);
        self.stmt = self.stmt.saturating_add(1);
        id
    }
    pub fn path(&mut self) -> PathId {
        let id = PathId(self.path);
        self.path = self.path.saturating_add(1);
        id
    }
}

pub struct Module {
    pub uses: Vec<Use>,
    pub items: Vec<Item>,
    /// The end position of the file, for `missing_main`.
    pub end: Pos,
    /// The numbers the next module starts from.
    pub ids: Ids,
}

pub struct Use {
    /// Each part of the path and its position.
    pub parts: Vec<(String, Pos)>,
}

impl Use {
    pub fn path(&self) -> String {
        self.parts.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>().join(".")
    }
    /// The position of the first part, where `use` errors are reported.
    pub fn pos(&self) -> Pos {
        self.parts.first().map_or(Pos::START, |(_, pos)| *pos)
    }

    /// The last part: the name the module is used by. The parser never
    /// makes a `use` without one.
    pub fn name(&self) -> &str {
        self.parts.last().map_or("", |(part, _)| part.as_str())
    }
}

pub enum Item {
    Function(Function),
    Struct(StructDecl),
    Enum(EnumDecl),
    Const(ConstDecl),
    /// `number NAME is BASE` (SPEC.md section 5.3).
    Number(NumberDecl),
    Test(TestDecl),
}

impl Item {
    /// The declared name and its position (tests have none).
    pub fn name(&self) -> Option<(&str, Pos)> {
        match self {
            Item::Function(f) => Some((&f.name, f.name_pos)),
            Item::Struct(s) => Some((&s.name, s.name_pos)),
            Item::Enum(e) => Some((&e.name, e.name_pos)),
            Item::Const(c) => Some((&c.name, c.name_pos)),
            Item::Number(n) => Some((&n.name, n.name_pos)),
            Item::Test(_) => None,
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Item::Function(_) => "function",
            Item::Struct(_) => "struct",
            Item::Enum(_) => "choice",
            Item::Const(_) => "constant",
            Item::Number(_) => "number type",
            Item::Test(_) => "test",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    View,
    Edit,
    Sink,
}

impl Mode {
    pub fn word(self) -> &'static str {
        match self {
            Mode::View => "view",
            Mode::Edit => "edit",
            Mode::Sink => "sink",
        }
    }
}

pub struct Function {
    pub public: bool,
    /// Declared `realtime function` (SPEC.md section 8.6).
    pub realtime: bool,
    pub name: String,
    pub name_pos: Pos,
    pub params: Vec<Param>,
    pub result: Option<TypeExpr>,
    pub fails: Option<TypeExpr>,
    /// `recurses N` (SPEC.md section 8.8).
    pub recurses: Option<Recurses>,
    pub body: Block,
}

/// A function's `recurses N`: the limit, as written and its value, and
/// where the keyword and the number are.
pub struct Recurses {
    pub pos: Pos,
    /// The number; 0 when a constant names it, until the checker finds its
    /// value.
    pub value: u64,
    /// `recurses NAME`: a constant of the module gives the limit.
    pub named: bool,
    pub text: String,
    pub value_pos: Pos,
}

pub struct Param {
    pub mode: Mode,
    pub name: String,
    pub pos: Pos,
    pub ty: TypeExpr,
}

pub struct StructDecl {
    pub public: bool,
    pub name: String,
    pub name_pos: Pos,
    pub fields: Vec<(String, Pos, TypeExpr)>,
    /// For each field, where its `edit` is, if it has one (SPEC.md
    /// section 5.4).
    pub edit: Vec<Option<Pos>>,
}

pub struct EnumDecl {
    pub public: bool,
    pub name: String,
    pub name_pos: Pos,
    pub variants: Vec<Variant>,
}

/// A choice's variant, with the fields of its data after `with`, if any.
pub struct Variant {
    pub name: String,
    pub pos: Pos,
    pub fields: Vec<(String, Pos, TypeExpr)>,
}

pub struct ConstDecl {
    pub public: bool,
    pub name: String,
    pub name_pos: Pos,
    pub ty: TypeExpr,
    pub value: Expr,
}

pub struct NumberDecl {
    pub public: bool,
    pub name: String,
    pub name_pos: Pos,
    /// The base type's name as written, and where it is.
    pub base: String,
    pub base_pos: Pos,
}

pub struct TestDecl {
    pub desc: String,
    pub pos: Pos,
    pub body: Block,
}

pub struct TypeExpr {
    pub pos: Pos,
    /// The source text, as written.
    pub text: String,
    pub kind: TypeExprKind,
}

pub enum TypeExprKind {
    /// `[N]T`; the size is `None` when it does not fit a u64 (reported as
    /// `literal_overflow` by the parser, so never seen by the checker).
    Array { size: u64, size_pos: Pos, size_text: String, elem: Box<TypeExpr> },
    Slice(Box<TypeExpr>),
    Optional(Box<TypeExpr>),
    /// `queue of T` (SPEC.md section 9.7).
    Queue(Box<TypeExpr>),
    /// `table of T` (SPEC.md section 9.10)
    Table(Box<TypeExpr>),
    /// `list of T` (SPEC.md section 9.11)
    List(Box<TypeExpr>),
    Named { module: Option<(String, Pos)>, name: String, name_pos: Pos },
}

pub struct Block {
    pub statements: Vec<Statement>,
    pub open: Pos,
    /// The position of the token that ends it: its `end`, or the next
    /// `else if`, `else` or `when`.
    pub close: Pos,
}

pub struct Statement {
    pub id: StmtId,
    pub pos: Pos,
    pub kind: StatementKind,
}

pub enum Binding {
    None,
    /// The handler uses `failure`: the name it binds, and where it is
    /// first used.
    Name(String, Pos),
}

pub struct ElseClause {
    pub pos: Pos,
    pub binding: Binding,
    pub block: Block,
}

pub struct Arm {
    pub values: Vec<Expr>,
    /// `as NAME`: the name given to the variant's data, and its position.
    pub binding: Option<(String, Pos)>,
    pub block: Block,
}

pub enum StatementKind {
    Declare {
        mutable: bool,
        name: String,
        name_pos: Pos,
        ty: TypeExpr,
        init: Expr,
        otherwise: Option<ElseClause>,
    },
    /// `set target to value;`, or with a handler when the target's last
    /// index isn't proven in range.
    Assign { target: Path, eq_pos: Pos, value: Expr, otherwise: Option<ElseClause> },
    /// `_ = value;`, or with a handler when the value can fail.
    Discard { value: Expr, otherwise: Option<ElseClause> },
    /// A call statement: `expr` is always `ExprKind::Call`.
    Call { call: Expr, otherwise: Option<ElseClause> },
    If { cond: Expr, then: Block, otherwise: Option<Else> },
    While { cond: Expr, body: Block },
    /// `for name in lo until hi do`, or with no `hi`, `for name in lo do`:
    /// then `lo` is the array or slice whose values `name` takes.
    For { name: String, name_pos: Pos, lo: Expr, hi: Option<Expr>, body: Block },
    Match { value: Expr, arms: Vec<Arm>, else_arm: Option<(Pos, Block)>, close: Pos },
    /// `return;`, `return value;`, or with a handler when the value can fail.
    Return { value: Option<Expr>, otherwise: Option<ElseClause> },
    Fail(Expr),
    Break,
    Continue,
    /// `together`, calls, `end together` (SPEC.md section 8.7). Each
    /// statement of the block is a `Call` with no handler; the block opens
    /// at `together` and closes at its `end`.
    Together(Block),
}

pub enum Else {
    Block(Block),
    /// An `else if`: the statement is always `StatementKind::If`.
    If(Box<Statement>),
}

pub struct Expr {
    pub id: ExprId,
    pub pos: Pos,
    /// The source text, as written.
    pub text: String,
    pub kind: ExprKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conversion {
    As,
    Truncate,
    Bitcast,
}

impl Conversion {
    /// The name the runtime's C functions use: `motl_as_FROM_TO`.
    pub fn runtime_word(self) -> &'static str {
        match self {
            Conversion::As => "as",
            Conversion::Truncate => "truncate",
            Conversion::Bitcast => "bitcast",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Conversion::As => "convert",
            Conversion::Truncate => "truncate",
            Conversion::Bitcast => "bitcast",
        }
    }
}

pub enum ExprKind {
    Int(u64),
    Float,
    Str(String),
    Bool(bool),
    None,
    Some(Box<Expr>),
    Convert { kind: Conversion, ty: TypeExpr, value: Box<Expr> },
    Array(Vec<Expr>),
    Path(Path),
    /// `close` is the position of the `)`. `made` is the position of `make`
    /// before it, if any: then it should name a struct.
    Call { callee: Path, open: Pos, args: Vec<Arg>, close: Pos, made: Option<Pos> },
    /// `make` and a struct's name (SPEC.md section 8.2). `modes` gives, for
    /// each field, the mode it was written with and that keyword's position.
    /// `made` is false when `make` was left out.
    Struct { name: Path, open: Pos, fields: Vec<(String, Pos, Expr)>, close: Pos, modes: Vec<(Mode, Pos)>, made: bool },
}

pub struct Path {
    pub id: PathId,
    pub root: String,
    pub root_pos: Pos,
    pub parts: Vec<PathPart>,
    pub text: String,
}

pub enum PathPart {
    Field { name: String, pos: Pos },
    Index { index: Box<Expr>, open: Pos },
    Slice { lo: Box<Expr>, hi: Box<Expr>, open: Pos, dots: Pos },
}

pub struct Arg {
    pub mode: Mode,
    /// The position of the argument's value: its mode keyword, if any.
    pub pos: Pos,
    pub expr: Expr,
    pub label: String,
    pub label_pos: Pos,
}
