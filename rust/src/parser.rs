//! A recursive-descent parser for the grammar in SPEC.md section 4. Each
//! place where parsing can fail reports its own MESSAGES.md entry.

use crate::ast::*;
use crate::error::{CompileError, Pos, Result};
use crate::builtins::builtin;
use crate::lexer::{Keyword, Punct, Token, TokenKind};

/// Where a value is being parsed, for the error when there is none.
#[derive(Clone, Copy)]
enum ValueContext<'a> {
    /// An argument of a call to this function.
    Argument(&'a str),
    /// After `return` (where `;` would also do).
    Return,
    /// Anywhere else.
    Other,
}

/// A statement starting with `name` that is another language's keyword,
/// whatever follows it.
fn foreign_statement_key(name: &str) -> Option<&'static str> {
    Some(match name {
        "for" | "loop" | "do" | "until" | "repeat" | "foreach" => "syntax.foreign_loop",
        "switch" | "match" | "case" | "select" => "syntax.foreign_switch",
        "elif" | "elsif" | "elseif" => "syntax.foreign_elif",
        _ => return None,
    })
}

/// A statement starting with `name` not followed by `(` or `=`: the entry,
/// and whether it points at the name itself (the `syntax.foreign_*`
/// entries) rather than at the token after it.
fn after_name_key(name: &str) -> (&'static str, bool) {
    match name {
        "const" | "final" | "static" | "val" => ("syntax.foreign_const", true),
        "int" | "long" | "short" | "float" | "double" | "string" | "char" | "auto" | "mut"
        | "integer" | "number" | "boolean" => ("syntax.foreign_type", true),
        _ if builtin(name).is_some() => ("syntax.after_builtin", false),
        _ => ("syntax.after_name", false),
    }
}

struct Parser {
    tokens: Vec<Token>,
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

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.next]
    }

    fn peek_kind_at(&self, offset: usize) -> &TokenKind {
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

    /// The syntax error `key` at the next token.
    fn error<T>(&self, key: &str, vars: &[(&str, &str)]) -> Result<T> {
        let token = self.peek();
        let is_keyword = matches!(token.kind, TokenKind::Keyword(_));
        Err(CompileError::syntax(key, token.pos, &found(token), is_keyword, vars))
    }

    fn is_punct(&self, p: Punct) -> bool {
        self.peek().kind == TokenKind::Punct(p)
    }

    fn is_keyword(&self, k: Keyword) -> bool {
        self.peek().kind == TokenKind::Keyword(k)
    }

    fn expect_punct(&mut self, p: Punct, key: &str, vars: &[(&str, &str)]) -> Result<Pos> {
        if self.is_punct(p) {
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

    fn program(&mut self) -> Result<Program> {
        let mut functions = Vec::new();
        while self.peek().kind != TokenKind::Eof {
            if !self.is_keyword(Keyword::Fn) {
                if let TokenKind::Ident(name) = &self.peek().kind {
                    if matches!(
                        name.as_str(),
                        "def" | "func" | "function" | "fun" | "proc" | "sub" | "int" | "void"
                    ) {
                        return self.error("syntax.program_foreign", &[("name", name)]);
                    }
                }
                return self.error("syntax.program", &[]);
            }
            functions.push(self.function()?);
        }
        Ok(Program { functions, end: self.peek().pos })
    }

    fn function(&mut self) -> Result<Function> {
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
                let (name, pos) = self.expect_ident(key, &[])?;
                let p: &[(&str, &str)] = &[("name", &name)];
                self.expect_punct(Punct::Colon, "syntax.param_colon", p)?;
                let ty = self.type_name()?;
                if self.is_punct(Punct::Comma) {
                    self.advance();
                } else if self.is_punct(Punct::RParen) {
                    self.advance();
                    params.push(Param { name, pos, ty });
                    break;
                } else {
                    return self.error("syntax.param_after", p);
                }
                params.push(Param { name, pos, ty });
                key = "syntax.param_next";
            }
        }
        let result = if self.is_punct(Punct::Colon) {
            self.advance();
            let ty = self.type_name()?;
            self.expect_punct(Punct::LBrace, "syntax.fn_body_after_type", n)?;
            Some(ty)
        } else {
            self.expect_punct(Punct::LBrace, "syntax.fn_body", n)?;
            None
        };
        let body = self.block_after_brace()?;
        Ok(Function { name, name_pos, params, result, body })
    }

    fn type_name(&mut self) -> Result<TypeName> {
        let (name, pos) = self.expect_ident("syntax.type", &[])?;
        Ok(TypeName { name, pos })
    }

    /// A block whose `{` (just consumed) was expected with error `key`.
    fn block(&mut self, key: &str, vars: &[(&str, &str)]) -> Result<Block> {
        self.expect_punct(Punct::LBrace, key, vars)?;
        self.block_after_brace()
    }

    /// The statements and `}` of a block whose `{` was just consumed.
    fn block_after_brace(&mut self) -> Result<Block> {
        let open = self.tokens[self.next - 1].pos.line;
        self.open_blocks.push(open);
        let mut statements = Vec::new();
        while !self.is_punct(Punct::RBrace) {
            statements.push(self.statement()?);
        }
        let close = self.advance().pos;
        self.open_blocks.pop();
        Ok(Block { statements, close })
    }

    fn statement(&mut self) -> Result<Statement> {
        let pos = self.peek().pos;
        let kind = match self.peek().kind.clone() {
            TokenKind::Keyword(k @ (Keyword::Let | Keyword::Var)) => {
                let kw = self.advance().text;
                let (name, name_pos) = self.expect_ident("syntax.decl_name", &[("kw", &kw)])?;
                let v: &[(&str, &str)] = &[("kw", &kw), ("name", &name)];
                self.expect_punct(Punct::Colon, "syntax.decl_colon", v)?;
                let ty = self.type_name()?;
                let v: &[(&str, &str)] = &[("kw", &kw), ("name", &name), ("type", &ty.name)];
                self.expect_punct(Punct::Assign, "syntax.decl_equals", v)?;
                let init = self.expr(ValueContext::Other)?;
                self.semicolon()?;
                StatementKind::Declare { mutable: k == Keyword::Var, name, name_pos, ty, init }
            }
            TokenKind::Keyword(Keyword::If) => return self.if_statement(),
            TokenKind::Keyword(Keyword::While) => {
                self.advance();
                let cond = self.expr(ValueContext::Other)?;
                let body = self.block("syntax.cond_block", &[("kw", "while")])?;
                StatementKind::While { cond, body }
            }
            TokenKind::Keyword(Keyword::Return) => {
                self.advance();
                let value =
                    if self.is_punct(Punct::Semicolon) { None } else { Some(self.expr(ValueContext::Return)?) };
                self.semicolon()?;
                StatementKind::Return(value)
            }
            TokenKind::Punct(Punct::Underscore) => {
                self.advance();
                self.expect_punct(Punct::Assign, "syntax.discard_equals", &[])?;
                let value = self.expr(ValueContext::Other)?;
                self.semicolon()?;
                StatementKind::Discard(value)
            }
            TokenKind::Ident(name) if foreign_statement_key(&name).is_some() => {
                let key = foreign_statement_key(&name).unwrap_or("syntax.after_name");
                return self.error(key, &[("name", &name)]);
            }
            TokenKind::Ident(name) => match self.peek_kind_at(1) {
                TokenKind::Punct(Punct::Assign) => {
                    self.advance();
                    self.advance();
                    let value = self.expr(ValueContext::Other)?;
                    self.semicolon()?;
                    StatementKind::Assign { name, name_pos: pos, value }
                }
                TokenKind::Punct(Punct::LParen) => {
                    let call = self.call()?;
                    self.semicolon()?;
                    StatementKind::Call(call)
                }
                _ => {
                    let (key, at_name) = after_name_key(&name);
                    if !at_name {
                        self.advance();
                    }
                    return self.error(key, &[("name", &name)]);
                }
            },
            TokenKind::Eof => {
                let line = self.open_blocks.last().copied().unwrap_or(1).to_string();
                return self.error("syntax.block_eof", &[("line", &line)]);
            }
            TokenKind::Keyword(Keyword::Fn) => {
                let line = self.open_blocks.last().copied().unwrap_or(1).to_string();
                return self.error("syntax.block_fn", &[("line", &line)]);
            }
            _ => return self.error("syntax.statement", &[]),
        };
        Ok(Statement { pos, kind })
    }

    fn semicolon(&mut self) -> Result<Pos> {
        self.expect_punct(Punct::Semicolon, "syntax.semicolon", &[])
    }

    fn if_statement(&mut self) -> Result<Statement> {
        let pos = self.advance().pos;
        let cond = self.expr(ValueContext::Other)?;
        let then = self.block("syntax.cond_block", &[("kw", "if")])?;
        let otherwise = if self.is_keyword(Keyword::Else) {
            self.advance();
            if self.is_keyword(Keyword::If) {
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

    fn expr(&mut self, context: ValueContext) -> Result<Expr> {
        let token = self.peek().clone();
        let expr = match token.kind {
            TokenKind::Int(Some(value)) => Expr::Int(value, token.pos),
            TokenKind::Int(None) => {
                return Err(CompileError::new("literal_overflow", token.pos, &[("text", &token.text)]))
            }
            TokenKind::Str(value) => Expr::Str(value, token.pos),
            TokenKind::Keyword(Keyword::True) => Expr::Bool(true, token.pos),
            TokenKind::Keyword(Keyword::False) => Expr::Bool(false, token.pos),
            TokenKind::Ident(name) => {
                if *self.peek_kind_at(1) == TokenKind::Punct(Punct::LParen) {
                    return Ok(Expr::Call(self.call()?));
                }
                Expr::Name(name, token.pos)
            }
            TokenKind::Float => return self.error("syntax.value_float", &[]),
            TokenKind::Punct(Punct::LParen) => return self.error("syntax.value_paren", &[]),
            _ => {
                return match context {
                    ValueContext::Argument(name) => self.error("syntax.argument", &[("name", name)]),
                    ValueContext::Return => self.error("syntax.return", &[]),
                    ValueContext::Other => self.error("syntax.value", &[]),
                }
            }
        };
        self.advance();
        Ok(expr)
    }

    /// A call: the name (an identifier) is known to be followed by `(`.
    fn call(&mut self) -> Result<Call> {
        let token = self.advance();
        let name = token.text;
        self.advance();
        let mut args = Vec::new();
        if self.is_punct(Punct::RParen) {
            self.advance();
        } else {
            loop {
                args.push(self.expr(ValueContext::Argument(&name))?);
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
        Ok(Call { name, pos: token.pos, args })
    }
}

pub fn parse(tokens: Vec<Token>) -> Result<Program> {
    Parser { tokens, next: 0, open_blocks: Vec::new() }.program()
}
