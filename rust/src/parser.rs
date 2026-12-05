//! A recursive-descent parser for the grammar in SPEC.md section 4. Each
//! place where parsing can fail reports its own MESSAGES.md entry. A lexing
//! error is an `Error` token at the end of the token list: the parser
//! reports it when it reaches it, so the first error in a file is the one
//! with the smallest position.

use crate::ast::*;
use crate::builtins::is_builtin;
use crate::error::{CompileError, Pos, Result};
use crate::lexer::{Punct, Token, TokenKind};

/// Where a value is being parsed, for the error when there is none.
#[derive(Clone, Copy)]
enum Ctx<'a> {
    /// Right after the `(` or a `,` of a call to this function.
    Argument(&'a str),
    /// After `inout` or `sink` in an argument.
    ModeValue(&'a str),
    Return,
    Fail,
    Other,
}

struct Parser<'a> {
    tokens: Vec<Token>,
    chars: &'a [char],
    lex_error: Option<CompileError>,
    next: usize,
    /// Lines of the `{` of every block that is open, innermost last.
    open_blocks: Vec<u32>,
}

/// `${found}`: how a token is shown in a message (MESSAGES.md section 3).
fn found(token: &Token) -> String {
    match token.kind {
        TokenKind::Str(_) => "a string".to_string(),
        TokenKind::Eof => "the end of the file".to_string(),
        _ => format!("`{}`", token.text),
    }
}

impl Parser<'_> {
    fn peek(&self) -> &Token {
        &self.tokens[self.next]
    }

    fn kind_at(&self, offset: usize) -> &TokenKind {
        let i = (self.next + offset).min(self.tokens.len() - 1);
        &self.tokens[i].kind
    }

    fn advance(&mut self) -> Token {
        let token = self.tokens[self.next].clone();
        if self.next + 1 < self.tokens.len() {
            self.next += 1;
        }
        token
    }

    /// The end offset of the last token consumed.
    fn prev_end(&self) -> usize {
        if self.next == 0 {
            0
        } else {
            self.tokens[self.next - 1].end
        }
    }

    fn text_from(&self, start: usize) -> String {
        let end = self.prev_end().max(start);
        self.chars[start..end].iter().collect()
    }

    /// The syntax error `key` at the next token (or the lexing error, if
    /// the next token is where lexing failed).
    fn error<T>(&self, key: &str, vars: &[(&str, &str)]) -> Result<T> {
        let token = self.peek();
        if token.kind == TokenKind::Error {
            return Err(self.lex_error.clone().expect("an error token has an error"));
        }
        let is_keyword = matches!(token.kind, TokenKind::Keyword(_));
        Err(CompileError::syntax(key, token.pos, &found(token), is_keyword, vars))
    }

    fn is_punct(&self, p: Punct) -> bool {
        self.peek().kind == TokenKind::Punct(p)
    }

    fn is_kw(&self, k: &str) -> bool {
        self.peek().kind == TokenKind::Keyword(kw_static(k))
    }

    fn expect_punct(&mut self, p: Punct, key: &str, vars: &[(&str, &str)]) -> Result<Pos> {
        if self.is_punct(p) {
            Ok(self.advance().pos)
        } else {
            self.error(key, vars)
        }
    }

    fn expect_kw(&mut self, k: &str, key: &str, vars: &[(&str, &str)]) -> Result<Pos> {
        if self.is_kw(k) {
            Ok(self.advance().pos)
        } else {
            self.error(key, vars)
        }
    }

    fn expect_ident(&mut self, key: &str, vars: &[(&str, &str)]) -> Result<(String, Pos)> {
        if let TokenKind::Ident(name) = &self.peek().kind {
            let name = name.clone();
            Ok((name, self.advance().pos))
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
            items.push(self.item()?);
        }
        Ok(Module { uses, items, end: self.peek().pos })
    }

    fn use_decl(&mut self) -> Result<Use> {
        self.advance();
        let mut parts = vec![self.expect_ident("syntax.use_name", &[])?];
        loop {
            if self.is_punct(Punct::Dot) {
                self.advance();
                parts.push(self.expect_ident("syntax.use_name", &[])?);
            } else if self.is_punct(Punct::Semicolon) {
                self.advance();
                return Ok(Use { parts });
            } else {
                return self.error("syntax.use_after", &[]);
            }
        }
    }

    fn item(&mut self) -> Result<Item> {
        let public = self.is_kw("public");
        if public {
            self.advance();
            return match &self.peek().kind {
                TokenKind::Keyword("function") => Ok(Item::Function(self.function(true)?)),
                TokenKind::Keyword("struct") => Ok(Item::Struct(self.struct_decl(true)?)),
                TokenKind::Keyword("choice") => Ok(Item::Enum(self.enum_decl(true)?)),
                TokenKind::Keyword("constant") => Ok(Item::Const(self.const_decl(true)?)),
                _ => self.error("syntax.pub_item", &[]),
            };
        }
        match self.peek().kind.clone() {
            TokenKind::Keyword("function") => Ok(Item::Function(self.function(false)?)),
            TokenKind::Keyword("struct") => Ok(Item::Struct(self.struct_decl(false)?)),
            TokenKind::Keyword("choice") => Ok(Item::Enum(self.enum_decl(false)?)),
            TokenKind::Keyword("constant") => Ok(Item::Const(self.const_decl(false)?)),
            TokenKind::Keyword("test") => Ok(Item::Test(self.test_decl()?)),
            TokenKind::Keyword("use") => self.error("syntax.program_use_late", &[]),
            TokenKind::Ident(name) if old_keyword(&name).is_some() => {
                self.error("syntax.old_keyword", &[("name", &name), ("keyword", old_keyword(&name).unwrap_or(""))])
            }
            TokenKind::Ident(name)
                if matches!(
                    name.as_str(),
                    "def" | "func" | "fun" | "proc" | "sub" | "int" | "void"
                ) =>
            {
                self.error("syntax.program_foreign", &[("name", &name)])
            }
            _ => self.error("syntax.program", &[]),
        }
    }

    fn function(&mut self, public: bool) -> Result<Function> {
        self.advance();
        let (name, name_pos) = self.expect_ident("syntax.fn_name", &[])?;
        let n: &[(&str, &str)] = &[("name", &name)];
        self.expect_punct(Punct::LParen, "syntax.fn_paren", n)?;
        let mut params = Vec::new();
        if self.is_punct(Punct::RParen) {
            self.advance();
        } else {
            let mut key = "syntax.param_first";
            loop {
                let mode = if self.is_kw("inout") {
                    Mode::Inout
                } else if self.is_kw("sink") {
                    Mode::Sink
                } else {
                    Mode::Let
                };
                let (pname, pos) = if mode != Mode::Let {
                    let kw = self.advance().text;
                    self.expect_ident("syntax.param_mode", &[("kw", &kw)])?
                } else {
                    self.expect_ident(key, &[])?
                };
                let p: &[(&str, &str)] = &[("name", &pname)];
                self.expect_punct(Punct::Colon, "syntax.param_colon", p)?;
                let ty = self.type_expr()?;
                params.push(Param { mode, name: pname.clone(), pos, ty });
                if self.is_punct(Punct::Comma) {
                    self.advance();
                } else if self.is_punct(Punct::RParen) {
                    self.advance();
                    break;
                } else {
                    return self.error("syntax.param_after", &[("name", &pname)]);
                }
                key = "syntax.param_next";
            }
        }
        let mut result = None;
        let mut fails = None;
        if self.is_punct(Punct::Colon) {
            self.advance();
            result = Some(self.type_expr()?);
            if self.is_kw("fails") {
                self.advance();
                fails = Some(self.type_expr()?);
                self.expect_punct(Punct::LBrace, "syntax.fn_body_after_fails", n)?;
            } else {
                self.expect_punct(Punct::LBrace, "syntax.fn_body_after_type", n)?;
            }
        } else if self.is_kw("fails") {
            self.advance();
            fails = Some(self.type_expr()?);
            self.expect_punct(Punct::LBrace, "syntax.fn_body_after_fails", n)?;
        } else {
            self.expect_punct(Punct::LBrace, "syntax.fn_body", n)?;
        }
        let body = self.block_after_brace()?;
        Ok(Function { public, name, name_pos, params, result, fails, body })
    }

    fn struct_decl(&mut self, public: bool) -> Result<StructDecl> {
        self.advance();
        let (name, name_pos) = self.expect_ident("syntax.struct_name", &[])?;
        self.expect_punct(Punct::LBrace, "syntax.struct_open", &[("name", &name)])?;
        let mut fields = Vec::new();
        loop {
            let (field, pos) = self.expect_ident("syntax.field_name", &[])?;
            self.expect_punct(Punct::Colon, "syntax.field_colon", &[("name", &field)])?;
            let ty = self.type_expr()?;
            fields.push((field.clone(), pos, ty));
            if self.is_punct(Punct::Comma) {
                self.advance();
            } else if self.is_punct(Punct::RBrace) {
                self.advance();
                break;
            } else {
                return self.error("syntax.field_after", &[("name", &field)]);
            }
        }
        Ok(StructDecl { public, name, name_pos, fields })
    }

    fn enum_decl(&mut self, public: bool) -> Result<EnumDecl> {
        self.advance();
        let (name, name_pos) = self.expect_ident("syntax.enum_name", &[])?;
        self.expect_punct(Punct::LBrace, "syntax.enum_open", &[("name", &name)])?;
        let mut variants = Vec::new();
        loop {
            let (variant, pos) = self.expect_ident("syntax.variant_name", &[])?;
            variants.push((variant.clone(), pos));
            if self.is_punct(Punct::Comma) {
                self.advance();
            } else if self.is_punct(Punct::RBrace) {
                self.advance();
                break;
            } else {
                return self.error("syntax.variant_after", &[("name", &variant)]);
            }
        }
        Ok(EnumDecl { public, name, name_pos, variants })
    }

    fn const_decl(&mut self, public: bool) -> Result<ConstDecl> {
        self.advance();
        let (name, name_pos) = self.expect_ident("syntax.const_name", &[])?;
        self.expect_punct(Punct::Colon, "syntax.const_colon", &[("name", &name)])?;
        let ty = self.type_expr()?;
        self.expect_punct(Punct::Assign, "syntax.const_equals", &[("name", &name), ("type", &ty.text)])?;
        let value = self.expr(Ctx::Other)?;
        self.semicolon()?;
        Ok(ConstDecl { public, name, name_pos, ty, value })
    }

    fn test_decl(&mut self) -> Result<TestDecl> {
        self.advance();
        let (desc, pos) = match &self.peek().kind {
            TokenKind::Str(value) => {
                let value = value.clone();
                (value, self.advance().pos)
            }
            _ => return self.error("syntax.test_name", &[]),
        };
        self.expect_punct(Punct::LBrace, "syntax.test_body", &[])?;
        let body = self.block_after_brace()?;
        Ok(TestDecl { desc, pos, body })
    }

    fn type_expr(&mut self) -> Result<TypeExpr> {
        let first = self.next;
        let pos = self.peek().pos;
        let kind = if self.is_punct(Punct::LBracket) {
            self.advance();
            match self.peek().kind.clone() {
                TokenKind::Int(value) => {
                    let token = self.advance();
                    let Some(size) = value else {
                        return Err(CompileError::new("literal_overflow", token.pos, &[("text", &token.text)]));
                    };
                    self.expect_punct(Punct::RBracket, "syntax.array_close", &[])?;
                    let elem = self.type_expr()?;
                    TypeExprKind::Array { size, size_pos: token.pos, size_text: token.text, elem: Box::new(elem) }
                }
                TokenKind::Punct(Punct::RBracket) => {
                    self.advance();
                    TypeExprKind::Slice(Box::new(self.type_expr()?))
                }
                _ => return self.error("syntax.array_size", &[]),
            }
        } else if self.is_punct(Punct::Question) {
            self.advance();
            TypeExprKind::Optional(Box::new(self.type_expr()?))
        } else if let TokenKind::Ident(name) = self.peek().kind.clone() {
            let name_pos = self.advance().pos;
            if self.is_punct(Punct::Dot) {
                self.advance();
                let (inner, inner_pos) = self.expect_ident("syntax.type_after_dot", &[])?;
                TypeExprKind::Named { module: Some((name, name_pos)), name: inner, name_pos: inner_pos }
            } else {
                TypeExprKind::Named { module: None, name, name_pos }
            }
        } else {
            return self.error("syntax.type", &[]);
        };
        // The type's tokens, with no spaces between them.
        let text: String = self.tokens[first..self.next].iter().map(|t| t.text.as_str()).collect();
        Ok(TypeExpr { pos, text, kind })
    }

    /// The statements and `}` of a block whose `{` was just consumed.
    fn block_after_brace(&mut self) -> Result<Block> {
        let open = self.tokens[self.next - 1].pos;
        self.open_blocks.push(open.line);
        let mut statements = Vec::new();
        while !self.is_punct(Punct::RBrace) {
            statements.push(self.statement()?);
        }
        let close = self.advance().pos;
        self.open_blocks.pop();
        Ok(Block { statements, open, close })
    }

    fn block(&mut self, key: &str, vars: &[(&str, &str)]) -> Result<Block> {
        self.expect_punct(Punct::LBrace, key, vars)?;
        self.block_after_brace()
    }

    fn semicolon(&mut self) -> Result<Pos> {
        self.expect_punct(Punct::Semicolon, "syntax.semicolon", &[])
    }

    fn open_line(&self) -> String {
        self.open_blocks.last().copied().unwrap_or(1).to_string()
    }

    fn statement(&mut self) -> Result<Statement> {
        let pos = self.peek().pos;
        let kind = match self.peek().kind.clone() {
            TokenKind::Keyword(kw @ ("let" | "mutable")) => self.declaration(kw == "mutable")?,
            TokenKind::Keyword("if") => return self.if_statement(),
            TokenKind::Keyword("while") => {
                self.advance();
                let cond = self.expr(Ctx::Other)?;
                let body = self.block("syntax.cond_block", &[("kw", "while")])?;
                StatementKind::While { cond, body }
            }
            TokenKind::Keyword("for") => {
                self.advance();
                let (name, name_pos) = self.expect_ident("syntax.for_name", &[])?;
                let n: &[(&str, &str)] = &[("name", &name)];
                self.expect_kw("in", "syntax.for_in", n)?;
                let lo = self.expr(Ctx::Other)?;
                self.expect_punct(Punct::DotDot, "syntax.for_range", n)?;
                let hi = self.expr(Ctx::Other)?;
                let body = self.block("syntax.for_block", n)?;
                StatementKind::For { name, name_pos, lo, hi, body }
            }
            TokenKind::Keyword("match") => self.match_statement()?,
            TokenKind::Keyword("return") => {
                self.advance();
                let value = if self.is_punct(Punct::Semicolon) { None } else { Some(self.expr(Ctx::Return)?) };
                self.semicolon()?;
                StatementKind::Return(value)
            }
            TokenKind::Keyword("fail") => {
                self.advance();
                let value = self.expr(Ctx::Fail)?;
                self.semicolon()?;
                StatementKind::Fail(value)
            }
            TokenKind::Keyword("break") => {
                self.advance();
                self.semicolon()?;
                StatementKind::Break
            }
            TokenKind::Keyword("continue") => {
                self.advance();
                self.semicolon()?;
                StatementKind::Continue
            }
            TokenKind::Punct(Punct::Underscore) => {
                self.advance();
                self.expect_punct(Punct::Assign, "syntax.discard_equals", &[])?;
                let value = self.expr(Ctx::Other)?;
                self.semicolon()?;
                StatementKind::Discard(value)
            }
            TokenKind::Ident(name) => return self.name_statement(name, pos),
            TokenKind::Eof => {
                let line = self.open_line();
                return self.error("syntax.block_eof", &[("line", &line)]);
            }
            TokenKind::Keyword("function") => {
                let line = self.open_line();
                return self.error("syntax.block_fn", &[("line", &line)]);
            }
            TokenKind::Keyword("struct" | "choice" | "use" | "public" | "test") => {
                let line = self.open_line();
                return self.error("syntax.block_item", &[("line", &line)]);
            }
            TokenKind::Keyword("constant") => return self.error("syntax.local_const", &[]),
            _ => return self.error("syntax.statement", &[]),
        };
        Ok(Statement { pos, kind })
    }

    fn declaration(&mut self, mutable: bool) -> Result<StatementKind> {
        let kw = self.advance().text;
        let (name, name_pos) = self.expect_ident("syntax.decl_name", &[("kw", &kw)])?;
        self.expect_punct(Punct::Colon, "syntax.decl_colon", &[("kw", &kw), ("name", &name)])?;
        let ty = self.type_expr()?;
        let v: &[(&str, &str)] = &[("kw", &kw), ("name", &name), ("type", &ty.text)];
        self.expect_punct(Punct::Assign, "syntax.decl_equals", v)?;
        let init = self.expr(Ctx::Other)?;
        let otherwise = if self.is_punct(Punct::Semicolon) {
            self.advance();
            None
        } else if self.is_kw("else") {
            Some(self.else_clause()?)
        } else {
            return self.error("syntax.decl_end", v);
        };
        Ok(StatementKind::Declare { mutable, name, name_pos, ty, init, otherwise })
    }

    fn else_clause(&mut self) -> Result<ElseClause> {
        let pos = self.advance().pos;
        let binding = match self.peek().kind.clone() {
            TokenKind::Punct(Punct::LBrace) => Binding::None,
            TokenKind::Ident(name) => Binding::Name(name, self.advance().pos),
            TokenKind::Punct(Punct::Underscore) => {
                self.advance();
                Binding::Underscore
            }
            _ => return self.error("syntax.else_clause", &[]),
        };
        let shown = match &binding {
            Binding::None => String::new(),
            Binding::Underscore => "_".to_string(),
            Binding::Name(n, _) => n.clone(),
        };
        let block = self.block("syntax.else_block", &[("name", &shown)])?;
        Ok(ElseClause { pos, binding, block })
    }

    /// A statement that starts with an identifier: an assignment or a call,
    /// or another language's keyword.
    fn name_statement(&mut self, name: String, pos: Pos) -> Result<Statement> {
        let n: &[(&str, &str)] = &[("name", &name)];
        if let Some(keyword) = old_keyword(&name) {
            return self.error("syntax.old_keyword", &[("name", &name), ("keyword", keyword)]);
        }
        let foreign = match name.as_str() {
            "loop" | "do" | "until" | "repeat" | "foreach" => Some("syntax.foreign_loop"),
            "switch" | "case" | "select" => Some("syntax.foreign_switch"),
            "elif" | "elsif" | "elseif" => Some("syntax.foreign_elif"),
            _ => None,
        };
        if let Some(key) = foreign {
            return self.error(key, n);
        }
        let next = self.kind_at(1).clone();
        let call_or_assign = matches!(next, TokenKind::Punct(Punct::LParen | Punct::Assign));
        if !call_or_assign {
            match name.as_str() {
                "final" | "static" | "val" => return self.error("syntax.foreign_const", n),
                "int" | "long" | "short" | "float" | "double" | "string" | "char" | "auto" | "mut" | "integer"
                | "number" | "boolean" => return self.error("syntax.foreign_type", n),
                _ => {}
            }
            if is_builtin(&name) && !matches!(next, TokenKind::Punct(Punct::Dot | Punct::LBracket)) {
                self.advance();
                return self.error("syntax.after_builtin", n);
            }
        }
        let start = self.peek().start;
        let path = self.path()?;
        let last = path_last_name(&path);
        if self.is_punct(Punct::Assign) {
            let eq_pos = self.advance().pos;
            let value = self.expr(Ctx::Other)?;
            self.semicolon()?;
            return Ok(Statement { pos, kind: StatementKind::Assign { target: path, eq_pos, value } });
        }
        if !self.is_punct(Punct::LParen) {
            return self.error("syntax.after_name", &[("name", &last)]);
        }
        let call = self.call_rest(path, start, pos)?;
        let callee = match &call.kind {
            ExprKind::Call { callee, .. } => callee.text.clone(),
            _ => unreachable!("call_rest returns a call"),
        };
        let otherwise = if self.is_punct(Punct::Semicolon) {
            self.advance();
            None
        } else if self.is_kw("else") {
            Some(self.else_clause()?)
        } else {
            return self.error("syntax.call_end", &[("name", &callee)]);
        };
        Ok(Statement { pos, kind: StatementKind::Call { call, otherwise } })
    }

    fn if_statement(&mut self) -> Result<Statement> {
        let pos = self.advance().pos;
        let cond = self.expr(Ctx::Other)?;
        let then = self.block("syntax.cond_block", &[("kw", "if")])?;
        let otherwise = if self.is_kw("else") {
            self.advance();
            if self.is_kw("if") {
                Some(Else::If(Box::new(self.if_statement()?)))
            } else if self.is_punct(Punct::LBrace) {
                self.advance();
                Some(Else::Block(self.block_after_brace()?))
            } else {
                return self.error("syntax.else", &[]);
            }
        } else {
            None
        };
        Ok(Statement { pos, kind: StatementKind::If { cond, then, otherwise } })
    }

    fn match_statement(&mut self) -> Result<StatementKind> {
        self.advance();
        let value = self.expr(Ctx::Other)?;
        self.expect_punct(Punct::LBrace, "syntax.match_open", &[])?;
        let mut arms = Vec::new();
        let mut else_arm = None;
        loop {
            if self.is_kw("when") {
                self.advance();
                let mut values = vec![self.expr(Ctx::Other)?];
                loop {
                    if self.is_punct(Punct::Comma) {
                        self.advance();
                        values.push(self.expr(Ctx::Other)?);
                    } else if self.is_punct(Punct::LBrace) {
                        break;
                    } else {
                        return self.error("syntax.arm_after", &[]);
                    }
                }
                self.advance();
                let block = self.block_after_brace()?;
                arms.push(Arm { values, block });
            } else if self.is_kw("else") && !arms.is_empty() {
                let else_pos = self.advance().pos;
                let block = self.block("syntax.match_else", &[])?;
                else_arm = Some((else_pos, block));
                let close = self.expect_punct(Punct::RBrace, "syntax.match_end", &[])?;
                return Ok(StatementKind::Match { value, arms, else_arm, close });
            } else if self.is_punct(Punct::RBrace) && !arms.is_empty() {
                let close = self.advance().pos;
                return Ok(StatementKind::Match { value, arms, else_arm, close });
            } else {
                return self.error("syntax.match_arm", &[]);
            }
        }
    }

    fn starts_value(&self) -> bool {
        matches!(
            self.peek().kind,
            TokenKind::Int(_)
                | TokenKind::Float
                | TokenKind::Str(_)
                | TokenKind::Ident(_)
                | TokenKind::Punct(Punct::LBracket)
                | TokenKind::Keyword("true" | "false" | "none" | "some" | "as" | "truncate" | "bitcast")
        )
    }

    fn value_error<T>(&self, ctx: Ctx) -> Result<T> {
        if self.is_punct(Punct::LParen) {
            if let Ctx::ModeValue(kw) = ctx {
                return self.error("syntax.mode_value", &[("kw", kw)]);
            }
            return self.error("syntax.value_paren", &[]);
        }
        match ctx {
            Ctx::Argument(name) => self.error("syntax.argument", &[("name", name)]),
            Ctx::ModeValue(kw) => self.error("syntax.mode_value", &[("kw", kw)]),
            Ctx::Return => self.error("syntax.return", &[]),
            Ctx::Fail => self.error("syntax.fail", &[]),
            Ctx::Other => self.error("syntax.value", &[]),
        }
    }

    fn expr(&mut self, ctx: Ctx) -> Result<Expr> {
        if !self.starts_value() {
            return self.value_error(ctx);
        }
        let token = self.peek().clone();
        let start = token.start;
        let pos = token.pos;
        let kind = match token.kind {
            TokenKind::Int(Some(value)) => {
                self.advance();
                ExprKind::Int(value)
            }
            TokenKind::Int(None) => {
                return Err(CompileError::new("literal_overflow", token.pos, &[("text", &token.text)]))
            }
            TokenKind::Float => {
                self.advance();
                ExprKind::Float
            }
            TokenKind::Str(value) => {
                self.advance();
                ExprKind::Str(value)
            }
            TokenKind::Keyword("true") => {
                self.advance();
                ExprKind::Bool(true)
            }
            TokenKind::Keyword("false") => {
                self.advance();
                ExprKind::Bool(false)
            }
            TokenKind::Keyword("none") => {
                self.advance();
                ExprKind::None
            }
            TokenKind::Keyword("some") => {
                self.advance();
                self.expect_punct(Punct::LParen, "syntax.some_paren", &[])?;
                let inner = self.expr(Ctx::Other)?;
                self.expect_punct(Punct::RParen, "syntax.close_paren", &[])?;
                ExprKind::Some(Box::new(inner))
            }
            TokenKind::Keyword(kw @ ("as" | "truncate" | "bitcast")) => {
                self.advance();
                let k: &[(&str, &str)] = &[("kw", kw)];
                self.expect_punct(Punct::LParen, "syntax.convert_paren", k)?;
                let ty = self.type_expr()?;
                self.expect_punct(Punct::Comma, "syntax.convert_comma", k)?;
                let value = self.expr(Ctx::Other)?;
                self.expect_punct(Punct::RParen, "syntax.convert_close", k)?;
                let kind = match kw {
                    "as" => Conversion::As,
                    "truncate" => Conversion::Truncate,
                    _ => Conversion::Bitcast,
                };
                ExprKind::Convert { kind, ty, value: Box::new(value) }
            }
            TokenKind::Punct(Punct::LBracket) => {
                self.advance();
                let mut elems = vec![self.expr(Ctx::Other)?];
                loop {
                    if self.is_punct(Punct::Comma) {
                        self.advance();
                        elems.push(self.expr(Ctx::Other)?);
                    } else if self.is_punct(Punct::RBracket) {
                        self.advance();
                        break;
                    } else {
                        return self.error("syntax.array_after", &[]);
                    }
                }
                ExprKind::Array(elems)
            }
            TokenKind::Ident(_) => {
                let path = self.path()?;
                if self.is_punct(Punct::LParen) {
                    return self.call_rest(path, start, pos);
                }
                if self.is_punct(Punct::LBrace)
                    && matches!(self.kind_at(1), TokenKind::Ident(_))
                    && *self.kind_at(2) == TokenKind::Punct(Punct::Colon)
                {
                    return self.struct_rest(path, start, pos);
                }
                ExprKind::Path(path)
            }
            _ => unreachable!("starts_value checked the token"),
        };
        Ok(Expr { pos, text: self.text_from(start), kind })
    }

    fn path(&mut self) -> Result<Path> {
        let start = self.peek().start;
        let (root, root_pos) = self.expect_ident("syntax.value", &[])?;
        let mut parts = Vec::new();
        loop {
            if self.is_punct(Punct::Dot) {
                self.advance();
                let (name, pos) = self.expect_ident("syntax.after_dot", &[])?;
                parts.push(PathPart::Field { name, pos });
            } else if self.is_punct(Punct::LBracket) {
                let open = self.advance().pos;
                let index = self.expr(Ctx::Other)?;
                if self.is_punct(Punct::RBracket) {
                    self.advance();
                    parts.push(PathPart::Index { index: Box::new(index), open });
                } else if self.is_punct(Punct::DotDot) {
                    let dots = self.advance().pos;
                    let hi = self.expr(Ctx::Other)?;
                    self.expect_punct(Punct::RBracket, "syntax.slice_close", &[])?;
                    parts.push(PathPart::Slice { lo: Box::new(index), hi: Box::new(hi), open, dots });
                } else {
                    return self.error("syntax.index_close", &[]);
                }
            } else {
                break;
            }
        }
        Ok(Path { root, root_pos, parts, text: self.text_from(start) })
    }

    /// The arguments of a call whose callee path was just parsed.
    fn call_rest(&mut self, callee: Path, start: usize, pos: Pos) -> Result<Expr> {
        let open = self.advance().pos;
        let name = callee.text.clone();
        let mut args = Vec::new();
        if self.is_punct(Punct::RParen) {
            self.advance();
        } else {
            loop {
                let arg_pos = self.peek().pos;
                let mode = if self.is_kw("inout") {
                    Mode::Inout
                } else if self.is_kw("sink") {
                    Mode::Sink
                } else {
                    Mode::Let
                };
                let expr = if mode == Mode::Let {
                    self.expr(Ctx::Argument(&name))?
                } else {
                    let kw = self.advance().text;
                    self.expr(Ctx::ModeValue(&kw))?
                };
                args.push(Arg { mode, pos: arg_pos, expr });
                if self.is_punct(Punct::Comma) {
                    self.advance();
                } else if self.is_punct(Punct::RParen) {
                    self.advance();
                    break;
                } else {
                    return self.error("syntax.call_after", &[("name", &name)]);
                }
            }
        }
        Ok(Expr { pos, text: self.text_from(start), kind: ExprKind::Call { callee, open, args } })
    }

    fn struct_rest(&mut self, name: Path, start: usize, pos: Pos) -> Result<Expr> {
        let open = self.advance().pos;
        let mut fields = Vec::new();
        let (mut field, mut field_pos) = self.expect_ident("syntax.struct_field", &[])?;
        loop {
            self.expect_punct(Punct::Colon, "syntax.struct_colon", &[("name", &field)])?;
            let value = self.expr(Ctx::Other)?;
            fields.push((field.clone(), field_pos, value));
            if self.is_punct(Punct::Comma) {
                self.advance();
                (field, field_pos) = self.expect_ident("syntax.struct_field", &[])?;
            } else if self.is_punct(Punct::RBrace) {
                let close = self.advance().pos;
                return Ok(Expr { pos, text: self.text_from(start), kind: ExprKind::Struct { name, open, fields, close } });
            } else {
                return self.error("syntax.struct_after", &[("name", &field)]);
            }
        }
    }
}

/// The last name in a path (its root if it has no `.name` part).
fn path_last_name(path: &Path) -> String {
    path.parts
        .iter()
        .rev()
        .find_map(|p| match p {
            PathPart::Field { name, .. } => Some(name.clone()),
            _ => None,
        })
        .unwrap_or_else(|| path.root.clone())
}

fn kw_static(k: &str) -> &'static str {
    crate::lexer::KEYWORDS.iter().find(|w| **w == k).copied().expect("a keyword")
}

pub fn parse(tokens: Vec<Token>, chars: &[char], lex_error: Option<CompileError>) -> Result<Module> {
    Parser { tokens, chars, lex_error, next: 0, open_blocks: Vec::new() }.module()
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
