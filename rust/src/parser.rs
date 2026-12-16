//! A recursive-descent parser for the grammar in SPEC.md section 4. Each
//! place where parsing can fail reports its own MESSAGES.md entry. A lexing
//! error is an `Error` token at the end of the token list: the parser
//! reports it when it reaches it, so the first error in a file is the one
//! with the smallest position. The layout (section 4.1) is checked as tokens
//! are accepted: line starters by `starter`, every other token that begins a
//! line by `advance`.
//!
//! Every statement, value and type is one level of nesting, and so is each
//! `else_if` (SPEC.md section 4.3). The parser stops past `MAX_LEVEL`, so
//! every pass after it recurses at most that deep.

use crate::ast::*;
use crate::builtins::{is_builtin, is_operation};
use crate::error::{CompileError, Pos, Result};
use crate::lexer::{Punct, Token, TokenKind};

/// The deepest level a statement, value or type may have (SPEC.md 4.3).
pub const MAX_LEVEL: u32 = 200;

/// Where a value is being parsed, for the error when there is none.
#[derive(Clone, Copy)]
enum Ctx<'a> {
    /// After `edit` or `sink` in an argument.
    ModeValue(&'a str),
    Return,
    Fail,
    Other,
}

struct Parser<'a> {
    /// The next free node numbers.
    ids: Ids,
    tokens: Vec<Token>,
    chars: &'a [char],
    lex_error: Option<CompileError>,
    next: usize,
    /// The level of the innermost statement, value or type being parsed.
    level: u32,
    /// The last token, which `peek` returns if `next` is ever out of range.
    last: Token,
    /// Where each line of the stored form begins, for `motlc fmt`.
    layout: Layout,
    /// For each handler being parsed, innermost last: where it first uses
    /// `failure`, if it does.
    handlers: Vec<Option<Pos>>,
}

/// The stored form's lines, as the parser finds them (SPEC.md section 4.1).
#[derive(Default)]
pub struct Layout {
    /// The token that begins each line, and the line's depth in blocks.
    pub lines: Vec<(usize, u32)>,
    /// The tokens that begin items: a blank line goes before each.
    pub items: Vec<usize>,
    /// Labels the stored form leaves out (SPEC.md section 8.1): the label
    /// and its colon.
    pub dropped: Vec<usize>,
}

/// `${found}`: how a token is shown in a message (MESSAGES.md section 3).
fn found(token: &Token) -> String {
    match token.kind {
        TokenKind::Str(_) => "a string".to_string(),
        TokenKind::Char(_) => format!("the character `{}`", token.text),
        TokenKind::Eof => "the end of the file".to_string(),
        TokenKind::Int(_)
        | TokenKind::Float
        | TokenKind::Ident(_)
        | TokenKind::Keyword(_)
        | TokenKind::Punct(_)
        | TokenKind::Error => format!("`{}`", token.text),
    }
}

impl Parser<'_> {
    fn peek(&self) -> &Token {
        self.tokens.get(self.next).unwrap_or(&self.last)
    }

    /// The token `offset` after the next one, or the last token.
    fn token_at(&self, offset: usize) -> &Token {
        self.tokens.get(self.next.saturating_add(offset)).unwrap_or(&self.last)
    }

    fn kind_at(&self, offset: usize) -> &TokenKind {
        &self.token_at(offset).kind
    }

    /// The lexing error, reported at the `Error` token that marks it.
    fn lex_error<T>(&self) -> Result<T> {
        Err(self.lex_error.clone().unwrap_or_else(|| CompileError::bug(self.peek().pos)))
    }

    /// Accept the current token. Whitespace means nothing: SPEC.md section 4.1.
    fn advance(&mut self) -> Result<Token> {
        let token = self.peek().clone();
        if token.kind == TokenKind::Error {
            return self.lex_error();
        }
        if self.next + 1 < self.tokens.len() {
            self.next += 1;
        }
        Ok(token)
    }

    /// The current token begins a statement or item: only a lexing error
    /// here is reported.
    fn starter(&mut self, depth: u32) -> Result<()> {
        if self.peek().kind == TokenKind::Error {
            return self.lex_error();
        }
        if self.layout.lines.last().map(|&(i, _)| i) != Some(self.next) {
            self.layout.lines.push((self.next, depth));
        }
        Ok(())
    }

    /// One level deeper, for the statement, value or type that begins at
    /// the current token (SPEC.md section 4.3).
    fn enter(&mut self) -> Result<()> {
        if self.level >= MAX_LEVEL {
            let token = self.peek();
            if token.kind == TokenKind::Error {
                return self.lex_error();
            }
            return Err(CompileError::new("nesting_too_deep", token.pos, &[]));
        }
        self.level += 1;
        Ok(())
    }

    fn leave(&mut self) {
        self.level = self.level.saturating_sub(1);
    }

    /// The end offset of the last token consumed.
    fn prev_end(&self) -> usize {
        self.next.checked_sub(1).and_then(|i| self.tokens.get(i)).map_or(0, |t| t.end)
    }

    /// The tokens from the one at `start` to the last consumed, spaced as
    /// SPEC.md section 3 says.
    fn text_from(&self, start: usize) -> String {
        let end = self.prev_end().max(start);
        let mut out = String::new();
        let mut prev: Option<&Token> = None;
        // Tokens are in source order, so those from `start` to `end` are a run.
        let first = self.tokens.partition_point(|t| t.start < start);
        let run = self.tokens.get(first..).unwrap_or_default().iter().take_while(|t| t.end <= end);
        for t in run.filter(|t| t.kind != TokenKind::Eof) {
            if let Some(p) = prev {
                if !crate::lexer::no_space(&p.kind, &t.kind) {
                    out.push(' ');
                }
            }
            out.extend(self.chars.get(t.start..t.end).unwrap_or_default());
            prev = Some(t);
        }
        out
    }

    /// The syntax error `key` at the next token (or the lexing error, if
    /// the next token is where lexing failed).
    fn error<T>(&self, key: &str, vars: &[(&str, &str)]) -> Result<T> {
        let token = self.peek();
        if token.kind == TokenKind::Error {
            return self.lex_error();
        }
        let is_keyword = matches!(token.kind, TokenKind::Keyword(_));
        Err(CompileError::syntax(key, token.pos, &found(token), is_keyword, vars))
    }

    fn is_punct(&self, p: Punct) -> bool {
        self.peek().kind == TokenKind::Punct(p)
    }

    fn is_kw(&self, k: &str) -> bool {
        matches!(self.peek().kind, TokenKind::Keyword(kw) if kw == k)
    }

    fn expect_punct(&mut self, p: Punct, key: &str, vars: &[(&str, &str)]) -> Result<Pos> {
        if self.is_punct(p) {
            Ok(self.advance()?.pos)
        } else {
            self.error(key, vars)
        }
    }

    fn expect_kw(&mut self, k: &str, key: &str, vars: &[(&str, &str)]) -> Result<Pos> {
        if self.is_kw(k) {
            Ok(self.advance()?.pos)
        } else {
            self.error(key, vars)
        }
    }

    fn expect_ident(&mut self, key: &str, vars: &[(&str, &str)]) -> Result<(String, Pos)> {
        if let TokenKind::Ident(name) = &self.peek().kind {
            let name = name.clone();
            Ok((name, self.advance()?.pos))
        } else {
            self.error(key, vars)
        }
    }

    fn module(&mut self) -> Result<Module> {
        let mut uses = Vec::new();
        while self.is_kw("use") {
            uses.push(self.use_decl()?);
        }
        let mut items = Vec::new();
        while self.peek().kind != TokenKind::Eof {
            self.layout.items.push(self.next);
            items.push(self.item()?);
        }
        Ok(Module { uses, items, end: self.peek().pos, ids: self.ids })
    }

    fn use_decl(&mut self) -> Result<Use> {
        self.starter(0)?;
        self.advance()?;
        let mut parts = vec![self.expect_ident("syntax.use_name", &[])?];
        loop {
            if self.is_punct(Punct::Dot) {
                self.advance()?;
                parts.push(self.expect_ident("syntax.use_name", &[])?);
            } else if self.is_punct(Punct::Semicolon) {
                self.advance()?;
                return Ok(Use { parts });
            } else {
                return self.error("syntax.use_after", &[]);
            }
        }
    }

    fn item(&mut self) -> Result<Item> {
        let public = self.is_kw("public");
        if public {
            self.starter(0)?;
            self.advance()?;
            return match &self.peek().kind {
                TokenKind::Keyword("function") => Ok(Item::Function(self.function(true, false)?)),
                TokenKind::Keyword("realtime") => {
                    self.advance()?;
                    self.realtime_function(true)
                }
                TokenKind::Keyword("struct") => Ok(Item::Struct(self.struct_decl(true)?)),
                TokenKind::Keyword("choice") => Ok(Item::Enum(self.enum_decl(true)?)),
                TokenKind::Keyword("constant") => Ok(Item::Const(self.const_decl(true)?)),
                TokenKind::Keyword("number") => Ok(Item::Number(self.number_decl(true)?)),
                TokenKind::Int(_)
                | TokenKind::Float
                | TokenKind::Str(_)
                | TokenKind::Char(_)
                | TokenKind::Ident(_)
                | TokenKind::Keyword(_)
                | TokenKind::Punct(_)
                | TokenKind::Eof
                | TokenKind::Error => self.error("syntax.pub_item", &[]),
            };
        }
        match self.peek().kind.clone() {
            TokenKind::Keyword("function") => {
                self.starter(0)?;
                Ok(Item::Function(self.function(false, false)?))
            }
            TokenKind::Keyword("realtime") => {
                self.starter(0)?;
                self.advance()?;
                self.realtime_function(false)
            }
            TokenKind::Keyword("struct") => {
                self.starter(0)?;
                Ok(Item::Struct(self.struct_decl(false)?))
            }
            TokenKind::Keyword("choice") => {
                self.starter(0)?;
                Ok(Item::Enum(self.enum_decl(false)?))
            }
            TokenKind::Keyword("constant") => {
                self.starter(0)?;
                Ok(Item::Const(self.const_decl(false)?))
            }
            TokenKind::Keyword("number") => {
                self.starter(0)?;
                Ok(Item::Number(self.number_decl(false)?))
            }
            TokenKind::Keyword("test") => {
                self.starter(0)?;
                Ok(Item::Test(self.test_decl()?))
            }
            TokenKind::Keyword("use") => self.error("syntax.program_use_late", &[]),
            TokenKind::Ident(name) => {
                if let Some(keyword) = old_keyword(&name) {
                    return self.error("syntax.old_keyword", &[("name", &name), ("keyword", keyword)]);
                }
                if matches!(name.as_str(), "def" | "func" | "fun" | "proc" | "sub" | "int" | "void") {
                    return self.error("syntax.program_foreign", &[("name", &name)]);
                }
                self.error("syntax.program", &[])
            }
            TokenKind::Int(_)
            | TokenKind::Float
            | TokenKind::Str(_)
            | TokenKind::Char(_)
            | TokenKind::Keyword(_)
            | TokenKind::Punct(_)
            | TokenKind::Eof
            | TokenKind::Error => self.error("syntax.program", &[]),
        }
    }

    /// After `realtime`: only `function` may follow (SPEC.md section 8.6).
    fn realtime_function(&mut self, public: bool) -> Result<Item> {
        if self.is_kw("function") {
            Ok(Item::Function(self.function(public, true)?))
        } else {
            self.error("syntax.realtime_item", &[])
        }
    }

    fn function(&mut self, public: bool, realtime: bool) -> Result<Function> {
        let line = self.advance()?.pos.line;
        let (name, name_pos) = self.expect_ident("syntax.fn_name", &[])?;
        if self.is_punct(Punct::LParen) {
            return self.error("syntax.fn_paren", &[("name", &name)]);
        }
        let mut params = Vec::new();
        if self.is_kw("takes") {
            self.advance()?;
            let mut key = "syntax.param_first";
            loop {
                let mode = if self.is_kw("view") {
                    Mode::View
                } else if self.is_kw("edit") {
                    Mode::Edit
                } else if self.is_kw("sink") {
                    Mode::Sink
                } else if let TokenKind::Ident(name) = &self.peek().kind {
                    // every parameter says its mode (SPEC.md section 7.2)
                    return Err(CompileError::new("mode_missing", self.peek().pos, &[("name", name)]));
                } else {
                    return self.error(key, &[]);
                };
                let kw = self.advance()?.text;
                let (pname, pos) = self.expect_ident("syntax.param_mode", &[("kw", &kw)])?;
                let p: &[(&str, &str)] = &[("name", &pname)];
                self.expect_punct(Punct::Colon, "syntax.param_colon", p)?;
                let ty = self.type_expr()?;
                params.push(Param { mode, name: pname.clone(), pos, ty });
                if !self.is_punct(Punct::Comma) {
                    break;
                }
                self.advance()?;
                key = "syntax.param_next";
            }
        }
        let result = if self.is_kw("returns") {
            self.advance()?;
            Some(self.type_expr()?)
        } else {
            None
        };
        let fails = if self.is_kw("fails") {
            self.advance()?;
            Some(self.type_expr()?)
        } else {
            None
        };
        let recurses = if self.is_kw("recurses") { Some(self.recurses()?) } else { None };
        let open = self.peek().pos;
        let mut body = self.body(1, "function", line, &[], open)?;
        body.close = self.end(0, "function", line)?;
        Ok(Function { public, realtime, name, name_pos, params, result, fails, recurses, body })
    }

    /// `recurses INT` or `recurses NAME`, at `recurses` (SPEC.md section
    /// 8.8).
    fn recurses(&mut self) -> Result<Recurses> {
        let pos = self.advance()?.pos;
        let token = self.peek().clone();
        if let TokenKind::Ident(_) = token.kind {
            self.advance()?;
            return Ok(Recurses { pos, value: 0, named: true, text: token.text, value_pos: token.pos });
        }
        let TokenKind::Int(value) = token.kind else {
            return self.error("syntax.recurses_depth", &[]);
        };
        let Some(value) = value else {
            return Err(CompileError::new("literal_overflow", token.pos, &[("text", &token.text)]));
        };
        self.advance()?;
        Ok(Recurses { pos, value, named: false, text: token.text, value_pos: token.pos })
    }

    fn struct_decl(&mut self, public: bool) -> Result<StructDecl> {
        let line = self.advance()?.pos.line;
        let (name, name_pos) = self.expect_ident("syntax.struct_name", &[])?;
        let mut fields = Vec::new();
        let mut edit = Vec::new();
        let mut key = "syntax.field_first";
        loop {
            if self.is_kw("view") {
                return self.error("view_outside_header.field", &[]);
            }
            let marked = self.is_kw("edit");
            if marked || matches!(self.peek().kind, TokenKind::Ident(_)) {
                self.starter(1)?;
            }
            let mark = if marked { Some(self.advance()?.pos) } else { None };
            let (field, pos) = self.expect_ident(key, &[("name", &name)])?;
            self.expect_punct(Punct::Colon, "syntax.field_colon", &[("name", &field)])?;
            let ty = self.type_expr()?;
            fields.push((field.clone(), pos, ty));
            edit.push(mark);
            if self.is_kw("end") {
                break;
            }
            key = "syntax.field_next";
        }
        self.end(0, "struct", line)?;
        Ok(StructDecl { public, name, name_pos, fields, edit })
    }

    fn enum_decl(&mut self, public: bool) -> Result<EnumDecl> {
        let line = self.advance()?.pos.line;
        let (name, name_pos) = self.expect_ident("syntax.enum_name", &[])?;
        let mut variants = Vec::new();
        let mut key = "syntax.variant_first";
        loop {
            if matches!(self.peek().kind, TokenKind::Ident(_)) {
                self.starter(1)?;
            }
            let (variant, pos) = self.expect_ident(key, &[("name", &name)])?;
            let mut fields = Vec::new();
            if self.is_kw("with") {
                self.advance()?;
                loop {
                    let (field, at) = self.expect_ident("syntax.variant_field", &[("name", &variant)])?;
                    self.expect_punct(Punct::Colon, "syntax.field_colon", &[("name", &field)])?;
                    let ty = self.type_expr()?;
                    fields.push((field, at, ty));
                    if !self.is_punct(Punct::Comma) {
                        break;
                    }
                    self.advance()?;
                }
            }
            variants.push(Variant { name: variant, pos, fields });
            if self.is_kw("end") {
                break;
            }
            key = "syntax.variant_next";
        }
        self.end(0, "choice", line)?;
        Ok(EnumDecl { public, name, name_pos, variants })
    }

    fn const_decl(&mut self, public: bool) -> Result<ConstDecl> {
        self.advance()?;
        let (name, name_pos) = self.expect_ident("syntax.const_name", &[])?;
        self.expect_punct(Punct::Colon, "syntax.const_colon", &[("name", &name)])?;
        let ty = self.type_expr()?;
        self.expect_punct(Punct::Assign, "syntax.const_equals", &[("name", &name), ("type", &ty.text)])?;
        let value = self.expr(Ctx::Other)?;
        self.semicolon()?;
        Ok(ConstDecl { public, name, name_pos, ty, value })
    }

    /// `number NAME is BASE` (SPEC.md section 5.3), at `number`.
    fn number_decl(&mut self, public: bool) -> Result<NumberDecl> {
        self.advance()?;
        let (name, name_pos) = self.expect_ident("syntax.number_name", &[])?;
        self.expect_kw("is", "syntax.number_is", &[("name", &name)])?;
        let (base, base_pos) = self.expect_ident("syntax.number_base", &[("name", &name)])?;
        Ok(NumberDecl { public, name, name_pos, base, base_pos })
    }

    fn test_decl(&mut self) -> Result<TestDecl> {
        let line = self.advance()?.pos.line;
        let TokenKind::Str(desc) = self.peek().kind.clone() else {
            return self.error("syntax.test_name", &[]);
        };
        let pos = self.advance()?.pos;
        let mut body = self.body(1, "test", line, &[], pos)?;
        body.close = self.end(0, "test", line)?;
        Ok(TestDecl { desc, pos, body })
    }

    /// A type, one level deeper than what holds it.
    fn type_expr(&mut self) -> Result<TypeExpr> {
        self.enter()?;
        let t = self.type_inner();
        self.leave();
        t
    }

    /// type = "array" [ INT ] "of" type | "slice" "of" type | "optional" type | "queue" "of" type | "table" "of" type | "list" "of" type | IDENT [ "." IDENT ]
    fn type_inner(&mut self) -> Result<TypeExpr> {
        let first = self.peek().start;
        let pos = self.peek().pos;
        let kind = if self.is_kw("array") {
            self.advance()?;
            let token = self.peek().clone();
            if self.is_kw("of") {
                // `array of T`: a constant's length comes from its value
                // (SPEC.md section 8.5). An empty size text marks it.
                self.advance()?;
                let elem = self.type_expr()?;
                let kind = TypeExprKind::Array { size: 0, size_pos: token.pos, size_text: String::new(), elem: Box::new(elem) };
                return Ok(TypeExpr { pos, text: self.text_from(first), kind });
            }
            let TokenKind::Int(value) = token.kind else {
                return self.error("syntax.array_size", &[]);
            };
            let Some(size) = value else {
                return Err(CompileError::new("literal_overflow", token.pos, &[("text", &token.text)]));
            };
            self.advance()?;
            self.expect_kw("of", "syntax.array_of", &[])?;
            let elem = self.type_expr()?;
            TypeExprKind::Array { size, size_pos: token.pos, size_text: token.text, elem: Box::new(elem) }
        } else if self.is_kw("slice") {
            self.advance()?;
            self.expect_kw("of", "syntax.slice_of", &[])?;
            TypeExprKind::Slice(Box::new(self.type_expr()?))
        } else if self.is_kw("optional") {
            self.advance()?;
            TypeExprKind::Optional(Box::new(self.type_expr()?))
        } else if self.is_kw("queue") {
            self.advance()?;
            self.expect_kw("of", "syntax.queue_of", &[])?;
            TypeExprKind::Queue(Box::new(self.type_expr()?))
        } else if self.is_kw("table") {
            self.advance()?;
            self.expect_kw("of", "syntax.table_of", &[])?;
            TypeExprKind::Table(Box::new(self.type_expr()?))
        } else if self.is_kw("list") {
            self.advance()?;
            self.expect_kw("of", "syntax.list_of", &[])?;
            TypeExprKind::List(Box::new(self.type_expr()?))
        } else if let TokenKind::Ident(name) = self.peek().kind.clone() {
            let name_pos = self.advance()?.pos;
            if self.is_punct(Punct::Dot) {
                self.advance()?;
                let (inner, inner_pos) = self.expect_ident("syntax.type_after_dot", &[])?;
                TypeExprKind::Named { module: Some((name, name_pos)), name: inner, name_pos: inner_pos }
            } else {
                TypeExprKind::Named { module: None, name, name_pos }
            }
        } else {
            return self.error("syntax.type", &[]);
        };
        Ok(TypeExpr { pos, text: self.text_from(first), kind })
    }

    /// `{ statement }` at `depth`, until `end` or a keyword in `stops`; the
    /// block is the `word` that opens on `line`. Its close is the token that
    /// ends it.
    fn body(&mut self, depth: u32, word: &str, line: u32, stops: &[&str], open: Pos) -> Result<Block> {
        let mut statements = Vec::new();
        loop {
            let ln = line.to_string();
            let v: &[(&str, &str)] = &[("word", word), ("line", &ln)];
            match self.peek().kind.clone() {
                TokenKind::Keyword("end") => break,
                TokenKind::Keyword(k) if stops.contains(&k) => break,
                TokenKind::Eof => return self.error("syntax.block_eof", v),
                TokenKind::Keyword("function") => return self.error("syntax.block_fn", v),
                TokenKind::Keyword("struct" | "choice" | "number" | "use" | "public" | "test" | "realtime") => {
                    return self.error("syntax.block_item", v)
                }
                TokenKind::Int(_)
                | TokenKind::Float
                | TokenKind::Str(_)
                | TokenKind::Char(_)
                | TokenKind::Ident(_)
                | TokenKind::Keyword(_)
                | TokenKind::Punct(_)
                | TokenKind::Error => statements.push(self.statement(depth)?),
            }
        }
        Ok(Block { statements, open, close: self.peek().pos })
    }

    /// `"end" WORD`, closing the `word` that opened on `line`; end is current.
    fn end(&mut self, depth: u32, word: &str, line: u32) -> Result<Pos> {
        self.starter(depth)?;
        let pos = self.advance()?.pos;
        let ln = line.to_string();
        self.expect_kw(word, "syntax.end_word", &[("word", word), ("line", &ln)])?;
        Ok(pos)
    }

    fn semicolon(&mut self) -> Result<Pos> {
        self.expect_punct(Punct::Semicolon, "syntax.semicolon", &[])
    }

    /// A statement, one level deeper than the statement whose block holds it.
    fn statement(&mut self, depth: u32) -> Result<Statement> {
        self.enter()?;
        let s = self.statement_inner(depth);
        self.leave();
        s
    }

    fn statement_inner(&mut self, depth: u32) -> Result<Statement> {
        let pos = self.peek().pos;
        match self.peek().kind.clone() {
            TokenKind::Ident(name) => return self.name_statement(name, pos, depth),
            TokenKind::Keyword("constant") => return self.error("syntax.local_const", &[]),
            TokenKind::Keyword(
                "let" | "mutable" | "set" | "if" | "while" | "for" | "match" | "return" | "fail" | "break" | "continue"
                | "together",
            )
            | TokenKind::Punct(Punct::Underscore) => self.starter(depth)?,
            TokenKind::Int(_)
            | TokenKind::Float
            | TokenKind::Str(_)
            | TokenKind::Char(_)
            | TokenKind::Keyword(_)
            | TokenKind::Punct(_)
            | TokenKind::Eof
            | TokenKind::Error => return self.error("syntax.statement", &[]),
        }
        let kind = match self.peek().kind.clone() {
            TokenKind::Keyword(kw @ ("let" | "mutable")) => self.declaration(kw == "mutable", depth)?,
            TokenKind::Keyword("set") => {
                self.advance()?;
                if !matches!(self.peek().kind, TokenKind::Ident(_)) {
                    return self.error("syntax.set_target", &[]);
                }
                let target = self.path(false)?;
                if !self.is_kw("to") {
                    return self.error("syntax.set_to", &[("name", &target.text)]);
                }
                let eq_pos = self.advance()?.pos;
                let value = self.expr(Ctx::Other)?;
                let otherwise = self.handled_end(depth)?;
                StatementKind::Assign { target, eq_pos, value, otherwise }
            }
            TokenKind::Keyword("if") => return self.if_statement(depth),
            TokenKind::Keyword("while") => {
                let line = self.advance()?.pos.line;
                let cond = self.expr(Ctx::Other)?;
                self.expect_kw("do", "syntax.cond_do", &[])?;
                let mut body = self.body(depth + 1, "while", line, &[], pos)?;
                body.close = self.end(depth, "while", line)?;
                StatementKind::While { cond, body }
            }
            TokenKind::Keyword("for") => {
                let line = self.advance()?.pos.line;
                let (name, name_pos) = self.expect_ident("syntax.for_name", &[])?;
                let n: &[(&str, &str)] = &[("name", &name)];
                self.expect_kw("in", "syntax.for_in", n)?;
                let lo = self.expr(Ctx::Other)?;
                let hi = if self.is_kw("do") {
                    None
                } else {
                    self.expect_kw("until", "syntax.for_range", n)?;
                    Some(self.expr(Ctx::Other)?)
                };
                self.expect_kw("do", "syntax.for_do", n)?;
                let mut body = self.body(depth + 1, "for", line, &[], pos)?;
                body.close = self.end(depth, "for", line)?;
                StatementKind::For { name, name_pos, lo, hi, body }
            }
            TokenKind::Keyword("match") => self.match_statement(depth)?,
            TokenKind::Keyword("together") => self.together(depth)?,
            TokenKind::Keyword("return") => {
                self.advance()?;
                if self.is_punct(Punct::Semicolon) {
                    self.advance()?;
                    StatementKind::Return { value: None, otherwise: None }
                } else {
                    let value = self.expr(Ctx::Return)?;
                    let otherwise = self.handled_end(depth)?;
                    StatementKind::Return { value: Some(value), otherwise }
                }
            }
            TokenKind::Keyword("fail") => {
                self.advance()?;
                let value = self.expr(Ctx::Fail)?;
                self.semicolon()?;
                StatementKind::Fail(value)
            }
            TokenKind::Keyword("break") => {
                self.advance()?;
                self.semicolon()?;
                StatementKind::Break
            }
            TokenKind::Keyword("continue") => {
                self.advance()?;
                self.semicolon()?;
                StatementKind::Continue
            }
            // The match above let only `_` through to here.
            TokenKind::Int(_)
            | TokenKind::Float
            | TokenKind::Str(_)
            | TokenKind::Char(_)
            | TokenKind::Ident(_)
            | TokenKind::Keyword(_)
            | TokenKind::Punct(_)
            | TokenKind::Eof
            | TokenKind::Error => {
                self.advance()?;
                self.expect_punct(Punct::Assign, "syntax.discard_equals", &[])?;
                let value = self.expr(Ctx::Other)?;
                let otherwise = self.handled_end(depth)?;
                StatementKind::Discard { value, otherwise }
            }
        };
        Ok(Statement { id: self.ids.stmt(), pos, kind })
    }

    /// The end of `_ =` or `return` with a value: `;`, or a handler.
    fn handled_end(&mut self, depth: u32) -> Result<Option<ElseClause>> {
        if self.is_kw("otherwise") {
            return Ok(Some(self.handler(depth)?));
        }
        self.semicolon()?;
        Ok(None)
    }

    fn declaration(&mut self, mutable: bool, depth: u32) -> Result<StatementKind> {
        let kw = self.advance()?.text;
        let (name, name_pos) = self.expect_ident("syntax.decl_name", &[("kw", &kw)])?;
        self.expect_punct(Punct::Colon, "syntax.decl_colon", &[("kw", &kw), ("name", &name)])?;
        let ty = self.type_expr()?;
        let v: &[(&str, &str)] = &[("kw", &kw), ("name", &name), ("type", &ty.text)];
        self.expect_punct(Punct::Assign, "syntax.decl_equals", v)?;
        let init = self.expr(Ctx::Other)?;
        let otherwise = if self.is_punct(Punct::Semicolon) {
            self.advance()?;
            None
        } else if self.is_kw("otherwise") {
            Some(self.handler(depth)?)
        } else {
            return self.error("syntax.decl_end", v);
        };
        Ok(StatementKind::Declare { mutable, name, name_pos, ty, init, otherwise })
    }

    /// handler = "otherwise" ( "fail" ";" | { statement } "end" "otherwise" ),
    /// which grammar.ebnf factors to keep LL(1). `otherwise fail;` fails with
    /// the same failure, and is the stored form of a handler that does only
    /// that (SPEC.md section 8.3).
    fn handler(&mut self, depth: u32) -> Result<ElseClause> {
        let at = self.next;
        let pos = self.advance()?.pos;
        if self.is_kw("fail") && *self.kind_at(1) == TokenKind::Punct(Punct::Semicolon) {
            let fail = self.advance()?.pos;
            let close = self.advance()?.pos;
            let path = Path { id: self.ids.path(), root: "failure".to_string(), root_pos: fail, parts: Vec::new(), text: "failure".to_string() };
            let value = Expr { id: self.ids.expr(), pos: fail, text: "failure".to_string(), kind: ExprKind::Path(path) };
            let statement = Statement { id: self.ids.stmt(), pos: fail, kind: StatementKind::Fail(value) };
            let block = Block { statements: vec![statement], open: pos, close };
            return Ok(ElseClause { pos, binding: Binding::Name("failure".to_string(), fail), block });
        }
        let lines = self.layout.lines.len();
        self.handlers.push(None);
        let body = self.body(depth + 1, "otherwise", pos.line, &[], pos);
        let used = self.handlers.pop().flatten();
        let mut block = body?;
        block.close = self.end(depth, "otherwise", pos.line)?;
        // The long form of `otherwise fail;` is stored short: `fail` and `;`
        // join the `otherwise` line, and `failure`, `end` and `otherwise` go.
        let only_passes_on = matches!(block.statements.as_slice(),
            [Statement { kind: StatementKind::Fail(Expr { kind: ExprKind::Path(p), .. }), .. }]
                if p.root == "failure" && p.parts.is_empty());
        if only_passes_on && self.layout.lines.len() == lines + 2 {
            self.layout.lines.truncate(lines);
            self.layout.dropped.extend([at + 2, self.next - 2, self.next - 1]);
        }
        let binding = match used {
            Some(at) => Binding::Name("failure".to_string(), at),
            None => Binding::None,
        };
        Ok(ElseClause { pos, binding, block })
    }

    /// A statement that starts with an identifier: a call, or another
    /// language's keyword.
    fn name_statement(&mut self, name: String, pos: Pos, depth: u32) -> Result<Statement> {
        let n: &[(&str, &str)] = &[("name", &name)];
        if let Some(keyword) = old_keyword(&name) {
            return self.error("syntax.old_keyword", &[("name", &name), ("keyword", keyword)]);
        }
        let foreign = match name.as_str() {
            "loop" | "repeat" | "foreach" => Some("syntax.foreign_loop"),
            "switch" | "case" | "select" => Some("syntax.foreign_switch"),
            "elif" | "elsif" | "elseif" => Some("syntax.foreign_elif"),
            _ => None,
        };
        if let Some(key) = foreign {
            return self.error(key, n);
        }
        let next = self.kind_at(1).clone();
        let path_next = matches!(next, TokenKind::Punct(Punct::LParen | Punct::Assign | Punct::Dot))
            || next == TokenKind::Keyword("at");
        if !path_next {
            match name.as_str() {
                "final" | "static" | "val" => return self.error("syntax.foreign_const", n),
                "int" | "long" | "short" | "float" | "double" | "string" | "char" | "auto" | "mut" | "integer"
                | "boolean" => return self.error("syntax.foreign_type", n),
                _ => {}
            }
            if is_builtin(&name) {
                let token = self.token_at(1).clone();
                if token.kind == TokenKind::Error {
                    return self.lex_error();
                }
                let is_keyword = matches!(token.kind, TokenKind::Keyword(_));
                return Err(CompileError::syntax("syntax.after_builtin", token.pos, &found(&token), is_keyword, n));
            }
        }
        let (call, callee) = self.call_head(pos, depth)?;
        let otherwise = if self.is_punct(Punct::Semicolon) {
            self.advance()?;
            None
        } else if self.is_kw("otherwise") {
            Some(self.handler(depth)?)
        } else {
            return self.error("syntax.call_end", &[("name", &callee)]);
        };
        Ok(Statement { id: self.ids.stmt(), pos, kind: StatementKind::Call { call, otherwise } })
    }

    /// A call statement up to its `)`: the call, and the callee as written.
    fn call_head(&mut self, pos: Pos, depth: u32) -> Result<(Expr, String)> {
        self.starter(depth)?;
        let start = self.peek().start;
        let path = self.path(true)?;
        let last = path_last_name(&path);
        if self.is_punct(Punct::Assign) {
            return self.error("syntax.old_assign", &[("name", &last)]);
        }
        if !self.is_punct(Punct::LParen) {
            return self.error("syntax.after_name", &[("name", &last)]);
        }
        let callee = path.text.clone();
        Ok((self.call_rest(path, start, pos, None)?, callee))
    }

    /// together_stmt = "together" together_call { together_call } "end" "together";
    /// together_call = IDENT { "." IDENT } args ";". Each call is kept as a
    /// call statement with no handler (SPEC.md section 8.7).
    fn together(&mut self, depth: u32) -> Result<StatementKind> {
        let open = self.advance()?.pos;
        let ln = open.line.to_string();
        let mut statements = Vec::new();
        loop {
            match self.peek().kind {
                TokenKind::Keyword("end") if !statements.is_empty() => break,
                TokenKind::Ident(_) => {}
                TokenKind::Eof => return self.error("syntax.block_eof", &[("word", "together"), ("line", &ln)]),
                TokenKind::Int(_)
                | TokenKind::Float
                | TokenKind::Str(_)
                | TokenKind::Char(_)
                | TokenKind::Keyword(_)
                | TokenKind::Punct(_)
                | TokenKind::Error => return self.error("syntax.together_call", &[]),
            }
            self.enter()?;
            let pos = self.peek().pos;
            let head = self.call_head(pos, depth + 1);
            self.leave();
            let (call, callee) = head?;
            if !self.is_punct(Punct::Semicolon) {
                return self.error("syntax.together_end", &[("name", &callee)]);
            }
            self.advance()?;
            statements.push(Statement { id: self.ids.stmt(), pos, kind: StatementKind::Call { call, otherwise: None } });
        }
        let close = self.end(depth, "together", open.line)?;
        Ok(StatementKind::Together(Block { statements, open, close }))
    }

    /// if_stmt = "if" expr "then" { statement } [ "else" else_tail ] "end" "if";
    /// `else` then `if` always continues the chain.
    fn if_statement(&mut self, depth: u32) -> Result<Statement> {
        let pos = self.advance()?.pos;
        let line = pos.line;
        let mut stmt = self.if_branch(depth, line, pos, "if")?;
        self.end(depth, "if", line)?;
        stmt.pos = pos;
        Ok(stmt)
    }

    /// The condition, statements and the rest of an `if` or `else_if`. Each
    /// `else_if` is one level deeper than the branch before it.
    fn if_branch(&mut self, depth: u32, line: u32, pos: Pos, kw: &str) -> Result<Statement> {
        let cond = self.expr(Ctx::Other)?;
        self.expect_kw("then", "syntax.cond_then", &[("kw", kw)])?;
        let then = self.body(depth + 1, "if", line, &["else", "else_if"], pos)?;
        let otherwise = if self.is_kw("else_if") {
            self.starter(depth)?;
            self.enter()?;
            let at = self.advance()?.pos;
            let branch = self.if_branch(depth, line, at, "else_if");
            self.leave();
            Some(Else::If(Box::new(branch?)))
        } else if self.is_kw("else") {
            self.starter(depth)?;
            let at = self.advance()?.pos;
            Some(Else::Block(self.body(depth + 1, "if", line, &[], at)?))
        } else {
            None
        };
        Ok(Statement { id: self.ids.stmt(), pos, kind: StatementKind::If { cond, then, otherwise } })
    }

    /// match_stmt = "match" expr arm { arm } [ "else" { statement } ] "end" "match"
    fn match_statement(&mut self, depth: u32) -> Result<StatementKind> {
        let line = self.advance()?.pos.line;
        let value = self.expr(Ctx::Other)?;
        if !self.is_kw("when") {
            return self.error("syntax.match_open", &[]);
        }
        let mut arms = Vec::new();
        while self.is_kw("when") {
            self.starter(depth + 1)?;
            let at = self.advance()?.pos;
            let mut values = vec![self.expr(Ctx::Other)?];
            let mut binding = None;
            loop {
                if self.is_punct(Punct::Comma) {
                    self.advance()?;
                    values.push(self.expr(Ctx::Other)?);
                } else if self.is_kw("as") {
                    self.advance()?;
                    binding = Some(self.expect_ident("syntax.arm_as", &[])?);
                    if !self.is_kw("then") {
                        return self.error("syntax.arm_after_as", &[]);
                    }
                    break;
                } else if self.is_kw("then") {
                    break;
                } else {
                    return self.error("syntax.arm_after", &[]);
                }
            }
            self.advance()?;
            let block = self.body(depth + 2, "match", line, &["when", "else"], at)?;
            arms.push(Arm { values, binding, block });
        }
        let else_arm = if self.is_kw("else") {
            self.starter(depth + 1)?;
            let else_pos = self.advance()?.pos;
            Some((else_pos, self.body(depth + 2, "match", line, &[], else_pos)?))
        } else {
            None
        };
        let close = self.end(depth, "match", line)?;
        Ok(StatementKind::Match { value, arms, else_arm, close })
    }

    fn value_error<T>(&self, ctx: Ctx) -> Result<T> {
        if self.is_punct(Punct::LParen) {
            if let Ctx::ModeValue(kw) = ctx {
                return self.error("syntax.mode_value", &[("kw", kw)]);
            }
            return self.error("syntax.value_paren", &[]);
        }
        match ctx {
            Ctx::ModeValue(kw) => self.error("syntax.mode_value", &[("kw", kw)]),
            Ctx::Return => self.error("syntax.return", &[]),
            Ctx::Fail => self.error("syntax.fail", &[]),
            Ctx::Other => self.error("syntax.value", &[]),
        }
    }

    /// A value, one level deeper than what holds it.
    fn expr(&mut self, ctx: Ctx) -> Result<Expr> {
        self.enter()?;
        let e = self.value(ctx);
        self.leave();
        e
    }

    fn value(&mut self, ctx: Ctx) -> Result<Expr> {
        let token = self.peek().clone();
        let start = token.start;
        let pos = token.pos;
        let kind = match token.kind {
            TokenKind::Int(Some(value)) => {
                self.advance()?;
                ExprKind::Int(value)
            }
            TokenKind::Int(None) => {
                return Err(CompileError::new("literal_overflow", token.pos, &[("text", &token.text)]))
            }
            TokenKind::Float => {
                self.advance()?;
                ExprKind::Float
            }
            TokenKind::Str(value) => {
                self.advance()?;
                ExprKind::Str(value)
            }
            // A character literal is an integer of type u8 (SPEC.md section 3).
            TokenKind::Char(value) => {
                self.advance()?;
                ExprKind::Int(u64::from(value))
            }
            TokenKind::Keyword("true") => {
                self.advance()?;
                ExprKind::Bool(true)
            }
            TokenKind::Keyword("false") => {
                self.advance()?;
                ExprKind::Bool(false)
            }
            TokenKind::Keyword("none") => {
                self.advance()?;
                ExprKind::None
            }
            TokenKind::Keyword("failure") => {
                let Some(used) = self.handlers.last_mut() else {
                    return self.error("syntax.failure_outside", &[]);
                };
                used.get_or_insert(pos);
                self.advance()?;
                let path = Path { id: self.ids.path(), root: "failure".to_string(), root_pos: pos, parts: Vec::new(), text: "failure".to_string() };
                ExprKind::Path(path)
            }
            TokenKind::Keyword("make") => {
                self.advance()?;
                let name_pos = self.peek().pos;
                if !matches!(self.peek().kind, TokenKind::Ident(_)) {
                    return self.error("syntax.make_name", &[]);
                }
                let path = self.path(true)?;
                if !self.is_punct(Punct::LParen) {
                    return self.error("syntax.make_paren", &[("name", &path.text)]);
                }
                return self.call_rest(path, start, name_pos, Some(pos));
            }
            TokenKind::Keyword("some") => {
                self.advance()?;
                let inner = self.expr(Ctx::Other)?;
                ExprKind::Some(Box::new(inner))
            }
            TokenKind::Keyword(kw @ ("convert" | "truncate" | "bitcast")) => {
                self.advance()?;
                let value = self.expr(Ctx::Other)?;
                self.expect_kw("to", "syntax.convert_to", &[("kw", kw)])?;
                let ty = self.type_expr()?;
                let kind = match kw {
                    "convert" => Conversion::As,
                    "truncate" => Conversion::Truncate,
                    _ => Conversion::Bitcast,
                };
                ExprKind::Convert { kind, ty, value: Box::new(value) }
            }
            TokenKind::Keyword("array") => {
                self.advance()?;
                self.expect_punct(Punct::LParen, "syntax.array_paren", &[])?;
                let mut elems = vec![self.expr(Ctx::Other)?];
                loop {
                    if self.is_punct(Punct::Comma) {
                        self.advance()?;
                        elems.push(self.expr(Ctx::Other)?);
                    } else if self.is_punct(Punct::RParen) {
                        self.advance()?;
                        break;
                    } else {
                        return self.error("syntax.array_after", &[]);
                    }
                }
                ExprKind::Array(elems)
            }
            TokenKind::Ident(_) => {
                // IDENT { "." IDENT } ( args | place_rest )
                let path = self.path(false)?;
                let names = path.parts.iter().all(|p| matches!(p, PathPart::Field { .. }));
                if names && self.is_punct(Punct::LParen) {
                    return self.call_rest(path, start, pos, None);
                }
                ExprKind::Path(path)
            }
            TokenKind::Keyword(_) | TokenKind::Punct(_) | TokenKind::Eof | TokenKind::Error => {
                return self.value_error(ctx)
            }
        };
        Ok(Expr { id: self.ids.expr(), pos, text: self.text_from(start), kind })
    }

    /// index = INT | IDENT [ args ]: a value, even when it is a name.
    fn index(&mut self) -> Result<Expr> {
        self.enter()?;
        let e = self.index_inner();
        self.leave();
        e
    }

    fn index_inner(&mut self) -> Result<Expr> {
        let token = self.peek().clone();
        match token.kind {
            TokenKind::Int(_) => self.value(Ctx::Other),
            TokenKind::Ident(_) => {
                // A name, a field of it (`line.path_low`), or a call on them.
                let path = self.path(true)?;
                if self.is_punct(Punct::LParen) {
                    return self.call_rest(path, token.start, token.pos, None);
                }
                Ok(Expr { id: self.ids.expr(), pos: token.pos, text: self.text_from(token.start), kind: ExprKind::Path(path) })
            }
            TokenKind::Float
            | TokenKind::Str(_)
            | TokenKind::Char(_)
            | TokenKind::Keyword(_)
            | TokenKind::Punct(_)
            | TokenKind::Eof
            | TokenKind::Error => self.error("syntax.index", &[]),
        }
    }

    /// place = IDENT { "." IDENT } ( "of" element | place_rest ) ;
    /// element = IDENT { "." IDENT } place_rest ;
    /// place_rest = { "at" index } [ "from" expr "until" expr ] ;
    /// With `names_only`, only IDENT { "." IDENT }.
    ///
    /// `FIELD of PLACE` (SPEC.md section 7.3) is kept as the path PLACE
    /// with FIELD's names after its last index: the parts in the order
    /// they are taken, so the checker and the emitters walk it as any path.
    fn path(&mut self, names_only: bool) -> Result<Path> {
        let start = self.peek().start;
        let (root, root_pos) = self.expect_ident("syntax.value", &[])?;
        let mut parts = Vec::new();
        self.field_names(&mut parts)?;
        if !names_only {
            if self.is_kw("of") {
                return self.field_of(start, root, root_pos, parts);
            }
            self.place_rest(start, &mut parts)?;
        }
        Ok(Path { id: self.ids.path(), root, root_pos, parts, text: self.text_from(start) })
    }

    /// { "." IDENT }
    fn field_names(&mut self, parts: &mut Vec<PathPart>) -> Result<()> {
        while self.is_punct(Punct::Dot) {
            self.advance()?;
            let (name, pos) = self.expect_ident("syntax.after_dot", &[])?;
            parts.push(PathPart::Field { name, pos });
        }
        Ok(())
    }

    /// place_rest = { "at" index } [ "from" expr "until" expr ]
    fn place_rest(&mut self, start: usize, parts: &mut Vec<PathPart>) -> Result<()> {
        self.indexes(start, parts)?;
        if self.is_kw("from") {
            let open = self.advance()?.pos;
            let lo = self.expr(Ctx::Other)?;
            if !self.is_kw("until") {
                return self.error("syntax.slice_to", &[]);
            }
            let dots = self.advance()?.pos;
            let hi = self.expr(Ctx::Other)?;
            parts.push(PathPart::Slice { lo: Box::new(lo), hi: Box::new(hi), open, dots });
        }
        Ok(())
    }

    /// { "at" index }. A `.` after an index is `field_of.after_index`: a
    /// field of an element is written before it, with `of`. `start` is
    /// where the path began.
    fn indexes(&mut self, start: usize, parts: &mut Vec<PathPart>) -> Result<()> {
        while self.is_kw("at") {
            let open = self.advance()?.pos;
            let index = self.index()?;
            parts.push(PathPart::Index { index: Box::new(index), open });
            if self.is_punct(Punct::Dot) {
                return self.error("field_of.after_index", &[("name", &self.text_from(start))]);
            }
        }
        Ok(())
    }

    /// `FIELD of PLACE`, after FIELD: PLACE must end in `at INDEX`.
    fn field_of(&mut self, start: usize, name: String, pos: Pos, fields: Vec<PathPart>) -> Result<Path> {
        let field = self.text_from(start);
        let of = self.advance()?;
        let inner = self.peek().start;
        let (root, root_pos) = self.expect_ident("syntax.of_place", &[])?;
        let mut parts = Vec::new();
        self.field_names(&mut parts)?;
        let named = self.text_from(inner);
        self.indexes(inner, &mut parts)?;
        if self.is_kw("from") {
            return self.error("field_of.slice", &[("field", &field)]);
        }
        if !matches!(parts.last(), Some(PathPart::Index { .. })) {
            let vars = [("field", field.as_str()), ("name", named.as_str())];
            return Err(CompileError::syntax("field_of.not_element", of.pos, &found(&of), false, &vars));
        }
        parts.push(PathPart::Field { name, pos });
        parts.extend(fields);
        Ok(Path { id: self.ids.path(), root, root_pos, parts, text: self.text_from(start) })
    }

    /// args = "(" [ arg { "," arg } ] ")" ;
    /// arg = arg_mode IDENT ( ":" expr | name_tail ) | IDENT ( ":" expr | name_tail ) | value ;
    /// a label not written is "". `made` is the position of `make`, if any.
    fn call_rest(&mut self, callee: Path, start: usize, pos: Pos, made: Option<Pos>) -> Result<Expr> {
        let open = self.advance()?.pos;
        let name = callee.text.clone();
        let mut args = Vec::new();
        let close;
        if self.is_punct(Punct::RParen) {
            close = self.advance()?.pos;
        } else {
            loop {
                if self.is_kw("view") {
                    return self.error("view_outside_header", &[]);
                }
                let arg_pos = self.peek().pos;
                let mode = if self.is_kw("edit") {
                    Mode::Edit
                } else if self.is_kw("sink") {
                    Mode::Sink
                } else {
                    Mode::View
                };
                let kw = if mode == Mode::View { String::new() } else { self.advance()?.text };
                let labeled = matches!(
                    (&self.peek().kind, self.kind_at(1)),
                    (TokenKind::Ident(_), TokenKind::Punct(Punct::Colon))
                );
                let starts_arg = matches!(
                    self.peek().kind,
                    TokenKind::Ident(_)
                        | TokenKind::Int(_)
                        | TokenKind::Float
                        | TokenKind::Str(_)
                        | TokenKind::Char(_)
                        | TokenKind::Keyword(
                            "true" | "false" | "none" | "some" | "convert" | "truncate" | "bitcast" | "array"
                                | "failure" | "make",
                        )
                );
                let label_at = self.next;
                let (label, label_pos) = if labeled {
                    let label = self.advance()?;
                    self.advance()?;
                    (label.text, label.pos)
                } else if starts_arg || mode != Mode::View {
                    (String::new(), self.peek().pos)
                } else {
                    return self.error("syntax.argument", &[("name", &name)]);
                };
                if labeled && self.is_kw("view") {
                    return self.error("view_outside_header", &[]);
                }
                if labeled && matches!(self.peek().kind, TokenKind::Keyword("edit" | "sink")) {
                    let kw = self.peek().text.clone();
                    return self.error("syntax.mode_after_label", &[("kw", &kw), ("label", &label)]);
                }
                let arg_pos = if mode == Mode::View { self.peek().pos } else { arg_pos };
                let expr = if mode == Mode::View { self.expr(Ctx::Other)? } else { self.expr(Ctx::ModeValue(&kw))? };
                let same_name = matches!(&expr.kind, ExprKind::Path(p) if p.parts.is_empty() && p.root == label);
                if labeled && (same_name || (callee.parts.is_empty() && is_operation(&callee.root))) {
                    self.layout.dropped.extend([label_at, label_at + 1]);
                }
                args.push(Arg { mode, pos: arg_pos, expr, label, label_pos });
                if self.is_punct(Punct::Comma) {
                    self.advance()?;
                } else if self.is_punct(Punct::RParen) {
                    close = self.advance()?.pos;
                    break;
                } else {
                    return self.error("syntax.call_after", &[("name", &name)]);
                }
            }
        }
        Ok(Expr { id: self.ids.expr(), pos, text: self.text_from(start), kind: ExprKind::Call { callee, open, args, close, made } })
    }
}

/// The last name in a path (its root if it has no `.name` part).
fn path_last_name(path: &Path) -> String {
    path.parts
        .iter()
        .rev()
        .find_map(|p| match p {
            PathPart::Field { name, .. } => Some(name.clone()),
            PathPart::Index { .. } | PathPart::Slice { .. } => None,
        })
        .unwrap_or_else(|| path.root.clone())
}

/// Parses a module, numbering its nodes from `ids`.
pub fn parse(tokens: Vec<Token>, chars: &[char], lex_error: Option<CompileError>, ids: Ids) -> Result<Module> {
    let mut p = parser(tokens, chars, lex_error);
    p.ids = ids;
    p.module()
}

fn parser(tokens: Vec<Token>, chars: &[char], lex_error: Option<CompileError>) -> Parser<'_> {
    let end = chars.len();
    let last = tokens.last().cloned().unwrap_or(Token {
        kind: TokenKind::Eof,
        pos: Pos::START,
        text: String::new(),
        start: end,
        end,
    });
    Parser { tokens, chars, lex_error, next: 0, level: 0, last, layout: Layout::default(), handlers: Vec::new(), ids: Ids::default() }
}

/// The stored form's lines of a file that parses, for `motlc fmt`.
pub fn layout(tokens: Vec<Token>, chars: &[char], lex_error: Option<CompileError>) -> Result<Layout> {
    let mut p = parser(tokens, chars, lex_error);
    p.module()?;
    Ok(p.layout)
}



/// MotL's keywords before they became whole words, and what they are now.
fn old_keyword(word: &str) -> Option<&'static str> {
    match word {
        "fn" => Some("function"),
        "pub" => Some("public"),
        "const" => Some("constant"),
        "enum" => Some("choice"),
        "var" => Some("mutable"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses on the stack the compiler runs on: a test thread's own is too
    /// small for 200 levels in a debug build.
    fn parse_text(text: &str) -> Result<Module> {
        let text = text.to_string();
        crate::on_big_stack(move || {
            let source = crate::source::load(text.as_bytes()).expect("a valid file");
            let (tokens, lex_error) = crate::lexer::lex(&source);
            parse(tokens, &source.chars, lex_error, Ids::default())
        })
        .expect("no panic")
    }

    fn error_at(text: &str) -> (String, u32, u32) {
        let e = parse_text(text).err().expect("an error");
        (e.code, e.pos.line, e.pos.col)
    }

    /// `print_i64(value: ...)` with `n` calls of `add` nested in it, the
    /// innermost on `inner`.
    fn nested_adds(n: usize, inner: &str) -> String {
        format!("function main\n print_i64(value: {}{inner}{});\nend function\n", "add(1, ".repeat(n), ")".repeat(n))
    }

    #[test]
    fn items_and_statements() {
        let m = parse_text("use net.http;\n\nfunction main\n let count: i64 = 1;\n print_i64(value: count);\nend function\n")
            .expect("parses");
        assert_eq!(m.uses.len(), 1);
        assert_eq!(m.uses.first().map(Use::path).as_deref(), Some("net.http"));
        let Some(Item::Function(f)) = m.items.first() else { panic!("a function") };
        assert_eq!(f.name, "main");
        assert_eq!(f.body.statements.len(), 2);
    }

    #[test]
    fn expression_text_is_in_the_stored_form() {
        let m = parse_text("constant limit: i64 = add( 1 ,multiply(2,3) );\n").expect("parses");
        let Some(Item::Const(c)) = m.items.first() else { panic!("a constant") };
        assert_eq!(c.value.text, "add(1, multiply(2, 3))");
    }

    #[test]
    fn syntax_errors_name_what_was_found() {
        assert_eq!(error_at("function main\n let = 1;\nend function\n"), ("syntax_error".to_string(), 2, 6));
        assert_eq!(error_at("function main\n"), ("syntax_error".to_string(), 1, 14));
        assert_eq!(error_at("fn main\nend function\n"), ("syntax_error".to_string(), 1, 1));
    }

    #[test]
    fn values_nest_up_to_the_limit() {
        // print_i64's argument is level 2; 198 adds put the literals at 200.
        assert!(parse_text(&nested_adds(198, "1")).is_ok());
        let (code, line, col) = error_at(&nested_adds(199, "1"));
        assert_eq!((code.as_str(), line), ("nesting_too_deep", 2));
        // ` print_i64(value: ` is 18 columns, each `add(1, ` 7, and the
        // innermost `add(` 4 more.
        assert_eq!(col, 18 + 198 * 7 + 4 + 1, "at the innermost add's first argument");
    }

    #[test]
    fn a_name_used_as_an_index_is_a_level() {
        let deep = nested_adds(198, "values at index");
        let (code, _, col) = error_at(&deep);
        assert_eq!(code, "nesting_too_deep");
        assert_eq!(col, 18 + 198 * 7 + "values at ".len() as u32 + 1);
    }

    #[test]
    fn a_lexing_error_there_wins() {
        let (code, _, _) = error_at(&nested_adds(198, "negate($1)"));
        assert_eq!(code, "ascii_operator");
    }

    #[test]
    fn blocks_and_else_if_chains_are_levels() {
        let ifs = |n: usize| {
            format!("function main\n{}return;\n{}end function\n", "if true then\n".repeat(n), "end if\n".repeat(n))
        };
        assert!(parse_text(&ifs(199)).is_ok());
        assert_eq!(error_at(&ifs(200)).0, "nesting_too_deep");
        let chain = |n: usize| {
            format!("function main\nif false then\n{}end if\nend function\n", "else_if false then\n".repeat(n))
        };
        // The k-th else_if is at level 1 + k and its condition one deeper.
        assert!(parse_text(&chain(198)).is_ok());
        assert_eq!(error_at(&chain(199)).0, "nesting_too_deep");
    }

    #[test]
    fn types_nest_too() {
        let typed = |n: usize| format!("constant grid: {}i64 = 1;\n", "array 1 of ".repeat(n));
        assert!(parse_text(&typed(199)).is_ok(), "the constant's type is level 1");
        assert_eq!(error_at(&typed(200)), ("nesting_too_deep".to_string(), 1, 16 + 200 * 11));
    }

    #[test]
    fn past_the_limit_is_an_error() {
        assert_eq!(error_at(&nested_adds(1_000, "1")).0, "nesting_too_deep");
    }

    #[test]
    #[ignore = "long tier, about half a second: make test-long"]
    fn far_past_the_limit_is_still_an_error_not_a_crash() {
        assert_eq!(error_at(&nested_adds(100_000, "1")).0, "nesting_too_deep");
    }
}
