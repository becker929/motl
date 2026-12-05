//! A recursive-descent parser for the grammar in SPEC.md section 4. Each
//! place where parsing can fail reports its own MESSAGES.md entry. A lexing
//! error is an `Error` token at the end of the token list: the parser
//! reports it when it reaches it, so the first error in a file is the one
//! with the smallest position. The layout (section 4.1) is checked as tokens
//! are accepted: line starters by `starter`, every other token that begins a
//! line by `advance`.

use crate::ast::*;
use crate::builtins::is_builtin;
use crate::error::{CompileError, Pos, Result};
use crate::lexer::{Punct, Token, TokenKind};

/// Where a value is being parsed, for the error when there is none.
#[derive(Clone, Copy)]
enum Ctx<'a> {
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
    /// The depth of the last line starter, and the index of that token.
    line_depth: u32,
    started: usize,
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

    fn layout<T>(&self, token: &Token, key: &str, expected: u32) -> Result<T> {
        let col = token.pos.col.to_string();
        let expected = expected.to_string();
        Err(CompileError::new(key, token.pos, &[("found", &found(token)), ("col", &col), ("expected", &expected)]))
    }

    fn lex_error<T>(&self) -> Result<T> {
        Err(self.lex_error.clone().expect("an error token has an error"))
    }

    /// Accept the current token: SPEC.md section 4.1, rule 3.
    fn advance(&mut self) -> Result<Token> {
        let token = self.tokens[self.next].clone();
        if token.kind == TokenKind::Error {
            return self.lex_error();
        }
        if self.next + 1 < self.tokens.len() {
            let want = 1 + 4 * (self.line_depth + 1);
            if token.first && self.started != self.next && token.pos.col != want {
                return self.layout(&token, "bad_layout.continue", want);
            }
            self.next += 1;
        }
        Ok(token)
    }

    /// The current token is a line starter at `depth`: rules 1 and 2.
    fn starter(&mut self, depth: u32) -> Result<()> {
        let token = self.peek().clone();
        if token.kind == TokenKind::Error {
            return self.lex_error();
        }
        if !token.first {
            return self.layout(&token, "bad_layout.new_line", 0);
        }
        if token.pos.col != 1 + 4 * depth {
            return self.layout(&token, "bad_layout.indent", 1 + 4 * depth);
        }
        self.line_depth = depth;
        self.started = self.next;
        Ok(())
    }

    /// The end offset of the last token consumed.
    fn prev_end(&self) -> usize {
        if self.next == 0 {
            0
        } else {
            self.tokens[self.next - 1].end
        }
    }

    /// The tokens from the one at `start` to the last consumed, spaced as
    /// SPEC.md section 3 says.
    fn text_from(&self, start: usize) -> String {
        let end = self.prev_end().max(start);
        let mut out = String::new();
        let mut prev: Option<&Token> = None;
        for t in self.tokens.iter().filter(|t| t.start >= start && t.end <= end && t.kind != TokenKind::Eof) {
            if let Some(p) = prev {
                if !crate::lexer::no_space(&p.kind, &t.kind) {
                    out.push(' ');
                }
            }
            out.extend(&self.chars[t.start..t.end]);
            prev = Some(t);
        }
        out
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
            items.push(self.item()?);
        }
        Ok(Module { uses, items, end: self.peek().pos })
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
                TokenKind::Keyword("function") => Ok(Item::Function(self.function(true)?)),
                TokenKind::Keyword("struct") => Ok(Item::Struct(self.struct_decl(true)?)),
                TokenKind::Keyword("choice") => Ok(Item::Enum(self.enum_decl(true)?)),
                TokenKind::Keyword("constant") => Ok(Item::Const(self.const_decl(true)?)),
                _ => self.error("syntax.pub_item", &[]),
            };
        }
        match self.peek().kind.clone() {
            TokenKind::Keyword("function" | "struct" | "choice" | "constant" | "test") => self.starter(0)?,
            TokenKind::Keyword("use") => return self.error("syntax.program_use_late", &[]),
            TokenKind::Ident(name) if old_keyword(&name).is_some() => {
                return self
                    .error("syntax.old_keyword", &[("name", &name), ("keyword", old_keyword(&name).unwrap_or(""))])
            }
            TokenKind::Ident(name)
                if matches!(name.as_str(), "def" | "func" | "fun" | "proc" | "sub" | "int" | "void") =>
            {
                return self.error("syntax.program_foreign", &[("name", &name)])
            }
            _ => return self.error("syntax.program", &[]),
        }
        match self.peek().kind.clone() {
            TokenKind::Keyword("function") => Ok(Item::Function(self.function(false)?)),
            TokenKind::Keyword("struct") => Ok(Item::Struct(self.struct_decl(false)?)),
            TokenKind::Keyword("choice") => Ok(Item::Enum(self.enum_decl(false)?)),
            TokenKind::Keyword("constant") => Ok(Item::Const(self.const_decl(false)?)),
            _ => Ok(Item::Test(self.test_decl()?)),
        }
    }

    fn function(&mut self, public: bool) -> Result<Function> {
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
                let mode = if self.is_kw("inout") {
                    Mode::Inout
                } else if self.is_kw("sink") {
                    Mode::Sink
                } else {
                    Mode::Let
                };
                let (pname, pos) = if mode != Mode::Let {
                    let kw = self.advance()?.text;
                    self.expect_ident("syntax.param_mode", &[("kw", &kw)])?
                } else {
                    self.expect_ident(key, &[])?
                };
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
        let open = self.peek().pos;
        let mut body = self.body(1, "function", line, &[], open)?;
        body.close = self.end(0, "function", line)?;
        Ok(Function { public, name, name_pos, params, result, fails, body })
    }

    fn struct_decl(&mut self, public: bool) -> Result<StructDecl> {
        let line = self.advance()?.pos.line;
        let (name, name_pos) = self.expect_ident("syntax.struct_name", &[])?;
        let mut fields = Vec::new();
        let mut key = "syntax.field_first";
        loop {
            if matches!(self.peek().kind, TokenKind::Ident(_)) {
                self.starter(1)?;
            }
            let (field, pos) = self.expect_ident(key, &[("name", &name)])?;
            self.expect_punct(Punct::Colon, "syntax.field_colon", &[("name", &field)])?;
            let ty = self.type_expr()?;
            fields.push((field.clone(), pos, ty));
            if self.is_kw("end") {
                break;
            }
            key = "syntax.field_next";
        }
        self.end(0, "struct", line)?;
        Ok(StructDecl { public, name, name_pos, fields })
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
            variants.push((variant.clone(), pos));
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

    fn test_decl(&mut self) -> Result<TestDecl> {
        let line = self.advance()?.pos.line;
        let (desc, pos) = match &self.peek().kind {
            TokenKind::Str(value) => {
                let value = value.clone();
                (value, self.advance()?.pos)
            }
            _ => return self.error("syntax.test_name", &[]),
        };
        let mut body = self.body(1, "test", line, &[], pos)?;
        body.close = self.end(0, "test", line)?;
        Ok(TestDecl { desc, pos, body })
    }

    /// type = "array" INT "of" type | "slice" "of" type | "optional" type | IDENT [ "." IDENT ]
    fn type_expr(&mut self) -> Result<TypeExpr> {
        let first = self.peek().start;
        let pos = self.peek().pos;
        let kind = if self.is_kw("array") {
            self.advance()?;
            match self.peek().kind.clone() {
                TokenKind::Int(value) => {
                    let token = self.peek().clone();
                    let Some(size) = value else {
                        return Err(CompileError::new("literal_overflow", token.pos, &[("text", &token.text)]));
                    };
                    self.advance()?;
                    self.expect_kw("of", "syntax.array_of", &[])?;
                    let elem = self.type_expr()?;
                    TypeExprKind::Array { size, size_pos: token.pos, size_text: token.text, elem: Box::new(elem) }
                }
                _ => return self.error("syntax.array_size", &[]),
            }
        } else if self.is_kw("slice") {
            self.advance()?;
            self.expect_kw("of", "syntax.slice_of", &[])?;
            TypeExprKind::Slice(Box::new(self.type_expr()?))
        } else if self.is_kw("optional") {
            self.advance()?;
            TypeExprKind::Optional(Box::new(self.type_expr()?))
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
                TokenKind::Keyword("struct" | "choice" | "use" | "public" | "test") => {
                    return self.error("syntax.block_item", v)
                }
                _ => statements.push(self.statement(depth)?),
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

    fn statement(&mut self, depth: u32) -> Result<Statement> {
        let pos = self.peek().pos;
        match self.peek().kind.clone() {
            TokenKind::Ident(name) => return self.name_statement(name, pos, depth),
            TokenKind::Keyword("constant") => return self.error("syntax.local_const", &[]),
            TokenKind::Keyword(
                "let" | "mutable" | "set" | "if" | "while" | "for" | "match" | "return" | "fail" | "break" | "continue",
            )
            | TokenKind::Punct(Punct::Underscore) => self.starter(depth)?,
            _ => return self.error("syntax.statement", &[]),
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
                self.semicolon()?;
                StatementKind::Assign { target, eq_pos, value }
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
                self.expect_kw("to", "syntax.for_range", n)?;
                let hi = self.expr(Ctx::Other)?;
                self.expect_kw("do", "syntax.for_do", n)?;
                let mut body = self.body(depth + 1, "for", line, &[], pos)?;
                body.close = self.end(depth, "for", line)?;
                StatementKind::For { name, name_pos, lo, hi, body }
            }
            TokenKind::Keyword("match") => self.match_statement(depth)?,
            TokenKind::Keyword("return") => {
                self.advance()?;
                let value = if self.is_punct(Punct::Semicolon) { None } else { Some(self.expr(Ctx::Return)?) };
                self.semicolon()?;
                StatementKind::Return(value)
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
            _ => {
                self.advance()?;
                self.expect_punct(Punct::Assign, "syntax.discard_equals", &[])?;
                let value = self.expr(Ctx::Other)?;
                self.semicolon()?;
                StatementKind::Discard(value)
            }
        };
        Ok(Statement { pos, kind })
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
        } else if self.is_kw("else") {
            Some(self.else_clause(depth)?)
        } else {
            return self.error("syntax.decl_end", v);
        };
        Ok(StatementKind::Declare { mutable, name, name_pos, ty, init, otherwise })
    }

    fn else_clause(&mut self, depth: u32) -> Result<ElseClause> {
        let pos = self.advance()?.pos;
        let binding = if self.is_kw("as") {
            self.advance()?;
            let (name, at) = self.expect_ident("syntax.else_as", &[])?;
            Binding::Name(name, at)
        } else {
            Binding::None
        };
        let mut block = self.body(depth + 1, "else", pos.line, &[], pos)?;
        block.close = self.end(depth, "else", pos.line)?;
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
            "loop" | "until" | "repeat" | "foreach" => Some("syntax.foreign_loop"),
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
                | "number" | "boolean" => return self.error("syntax.foreign_type", n),
                _ => {}
            }
            if is_builtin(&name) {
                let token = self.tokens[(self.next + 1).min(self.tokens.len() - 1)].clone();
                if token.kind == TokenKind::Error {
                    return self.lex_error();
                }
                let is_keyword = matches!(token.kind, TokenKind::Keyword(_));
                return Err(CompileError::syntax("syntax.after_builtin", token.pos, &found(&token), is_keyword, n));
            }
        }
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
        let call = self.call_rest(path, start, pos)?;
        let callee = match &call.kind {
            ExprKind::Call { callee, .. } => callee.text.clone(),
            _ => unreachable!("call_rest returns a call"),
        };
        let otherwise = if self.is_punct(Punct::Semicolon) {
            self.advance()?;
            None
        } else if self.is_kw("else") {
            Some(self.else_clause(depth)?)
        } else {
            return self.error("syntax.call_end", &[("name", &callee)]);
        };
        Ok(Statement { pos, kind: StatementKind::Call { call, otherwise } })
    }

    /// if_stmt = "if" expr "then" { statement } { "else if" ... } [ "else" ... ] "end" "if"
    fn if_statement(&mut self, depth: u32) -> Result<Statement> {
        let pos = self.advance()?.pos;
        let line = pos.line;
        let mut stmt = self.if_branch(depth, line, pos, "if")?;
        self.end(depth, "if", line)?;
        stmt.pos = pos;
        Ok(stmt)
    }

    /// The condition, statements and the rest of an `if` or `else if`.
    fn if_branch(&mut self, depth: u32, line: u32, pos: Pos, kw: &str) -> Result<Statement> {
        let cond = self.expr(Ctx::Other)?;
        self.expect_kw("then", "syntax.cond_then", &[("kw", kw)])?;
        let then = self.body(depth + 1, "if", line, &["else", "else if"], pos)?;
        let otherwise = if self.is_kw("else if") {
            self.starter(depth)?;
            let at = self.advance()?.pos;
            Some(Else::If(Box::new(self.if_branch(depth, line, at, "else if")?)))
        } else if self.is_kw("else") {
            self.starter(depth)?;
            let at = self.advance()?.pos;
            Some(Else::Block(self.body(depth + 1, "if", line, &[], at)?))
        } else {
            None
        };
        Ok(Statement { pos, kind: StatementKind::If { cond, then, otherwise } })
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
            loop {
                if self.is_punct(Punct::Comma) {
                    self.advance()?;
                    values.push(self.expr(Ctx::Other)?);
                } else if self.is_kw("then") {
                    break;
                } else {
                    return self.error("syntax.arm_after", &[]);
                }
            }
            self.advance()?;
            let block = self.body(depth + 2, "match", line, &["when", "else"], at)?;
            arms.push(Arm { values, block });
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

    fn starts_value(&self) -> bool {
        matches!(
            self.peek().kind,
            TokenKind::Int(_)
                | TokenKind::Float
                | TokenKind::Str(_)
                | TokenKind::Ident(_)
                | TokenKind::Keyword("true" | "false" | "none" | "some" | "convert" | "truncate" | "bitcast" | "array")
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
                    return self.call_rest(path, start, pos);
                }
                ExprKind::Path(path)
            }
            _ => unreachable!("starts_value checked the token"),
        };
        Ok(Expr { pos, text: self.text_from(start), kind })
    }

    /// index = INT | IDENT [ args ]
    fn index(&mut self) -> Result<Expr> {
        let token = self.peek().clone();
        match token.kind {
            TokenKind::Int(_) => self.expr(Ctx::Other),
            TokenKind::Ident(root) => {
                self.advance()?;
                let path = Path { root: root.clone(), root_pos: token.pos, parts: Vec::new(), text: root };
                if self.is_punct(Punct::LParen) {
                    return self.call_rest(path, token.start, token.pos);
                }
                Ok(Expr { pos: token.pos, text: token.text, kind: ExprKind::Path(path) })
            }
            _ => self.error("syntax.index", &[]),
        }
    }

    /// place = IDENT { "." IDENT } place_rest ;
    /// place_rest = { "at" index { "." IDENT } } [ "from" expr "to" expr ] ;
    /// With `names_only`, only IDENT { "." IDENT }.
    fn path(&mut self, names_only: bool) -> Result<Path> {
        let start = self.peek().start;
        let (root, root_pos) = self.expect_ident("syntax.value", &[])?;
        let mut parts = Vec::new();
        loop {
            if self.is_punct(Punct::Dot) {
                self.advance()?;
                let (name, pos) = self.expect_ident("syntax.after_dot", &[])?;
                parts.push(PathPart::Field { name, pos });
            } else if self.is_kw("at") && !names_only {
                let open = self.advance()?.pos;
                let index = self.index()?;
                parts.push(PathPart::Index { index: Box::new(index), open });
            } else {
                break;
            }
        }
        if self.is_kw("from") && !names_only {
            let open = self.advance()?.pos;
            let lo = self.expr(Ctx::Other)?;
            if !self.is_kw("to") {
                return self.error("syntax.slice_to", &[]);
            }
            let dots = self.advance()?.pos;
            let hi = self.expr(Ctx::Other)?;
            parts.push(PathPart::Slice { lo: Box::new(lo), hi: Box::new(hi), open, dots });
        }
        Ok(Path { root, root_pos, parts, text: self.text_from(start) })
    }

    /// args = "(" [ arg { "," arg } ] ")" ; arg = IDENT ":" [ "inout" | "sink" ] expr
    fn call_rest(&mut self, callee: Path, start: usize, pos: Pos) -> Result<Expr> {
        let open = self.advance()?.pos;
        let name = callee.text.clone();
        let mut args = Vec::new();
        let close;
        if self.is_punct(Punct::RParen) {
            close = self.advance()?.pos;
        } else {
            loop {
                let (label, label_pos) = self.expect_ident("syntax.label", &[("name", &name)])?;
                self.expect_punct(Punct::Colon, "syntax.label_colon", &[("label", &label)])?;
                let arg_pos = self.peek().pos;
                let mode = if self.is_kw("inout") {
                    Mode::Inout
                } else if self.is_kw("sink") {
                    Mode::Sink
                } else {
                    Mode::Let
                };
                let expr = if mode == Mode::Let {
                    self.expr(Ctx::Other)?
                } else {
                    let kw = self.advance()?.text;
                    self.expr(Ctx::ModeValue(&kw))?
                };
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
        Ok(Expr { pos, text: self.text_from(start), kind: ExprKind::Call { callee, open, args, close } })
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
    Parser { tokens, chars, lex_error, next: 0, line_depth: 0, started: usize::MAX }.module()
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
