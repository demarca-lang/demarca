// Copyright (c) 2026 King Abdullah University of Science and Technology (KAUST)
// SPDX-License-Identifier: Apache-2.0

use crate::ast::*;
use crate::lexer::{lex, Token, TokenKind};
use crate::span::{Diagnostic, Span};

pub struct Parser<'a> {
    src: &'a str,
    tokens: Vec<Token>,
    pos: usize,
}

pub fn parse_str(file: &str, src: &str) -> Result<Program, Diagnostic> {
    let tokens = lex(file, src)?;
    let mut parser = Parser {
        src,
        tokens,
        pos: 0,
    };
    parser.parse_program()
}

impl<'a> Parser<'a> {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn peek_at(&self, offset: usize) -> &Token {
        let idx = (self.pos + offset).min(self.tokens.len() - 1);
        &self.tokens[idx]
    }

    fn advance(&mut self) -> Token {
        let tok = self.tokens[self.pos].clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn check(&self, kind: &TokenKind) -> bool {
        std::mem::discriminant(&self.peek().kind) == std::mem::discriminant(kind)
    }

    fn expect(&mut self, expected: TokenKind, label: &str) -> Result<Token, Diagnostic> {
        if self.check(&expected) {
            Ok(self.advance())
        } else {
            Err(Diagnostic::error(
                "E_PARSE_UNEXPECTED",
                format!("expected {}, found `{:?}`", label, self.peek().kind),
                self.peek().span.clone(),
            ))
        }
    }

    fn expect_ident(&mut self, label: &str) -> Result<(String, Span), Diagnostic> {
        match &self.peek().kind {
            TokenKind::Ident(s) => {
                let s = s.clone();
                let tok = self.advance();
                Ok((s, tok.span))
            }
            _ => Err(Diagnostic::error(
                "E_PARSE_IDENT",
                format!("expected {}, found `{:?}`", label, self.peek().kind),
                self.peek().span.clone(),
            )),
        }
    }

    fn expect_param_ident(&mut self, label: &str) -> Result<(String, Span), Diagnostic> {
        let tok = self.peek().clone();
        match &tok.kind {
            TokenKind::Ident(s) => {
                let s = s.clone();
                self.advance();
                Ok((s, tok.span))
            }
            // Allow contextual declaration keywords as parameter names (e.g. `OnLinkState(s: Switch, port: Int, up: Bool)`).
            TokenKind::Port
            | TokenKind::State
            | TokenKind::Secret
            | TokenKind::Objective
            | TokenKind::Assume
            | TokenKind::Guarantee => {
                let raw = self.src[tok.byte_start..tok.byte_end].to_string();
                self.advance();
                Ok((raw, tok.span))
            }
            _ => Err(Diagnostic::error(
                "E_PARSE_IDENT",
                format!("expected {}, found `{:?}`", label, tok.kind),
                tok.span,
            )),
        }
    }

    fn parse_program(&mut self) -> Result<Program, Diagnostic> {
        let mut boundaries = Vec::new();
        while !matches!(self.peek().kind, TokenKind::Eof) {
            boundaries.push(self.parse_boundary()?);
        }
        if boundaries.is_empty() {
            return Err(Diagnostic::error(
                "E_PARSE_EMPTY",
                "expected at least one `boundary` declaration",
                self.peek().span.clone(),
            ));
        }
        Ok(Program { boundaries })
    }

    fn parse_boundary(&mut self) -> Result<BoundaryDecl, Diagnostic> {
        let start = self.expect(TokenKind::Boundary, "`boundary`")?.span;
        let (name, _) = self.expect_ident("boundary name")?;

        let mut params = Vec::new();
        if matches!(self.peek().kind, TokenKind::LBracket) {
            self.advance();
            if !matches!(self.peek().kind, TokenKind::RBracket) {
                loop {
                    params.push(self.parse_param_decl()?);
                    if matches!(self.peek().kind, TokenKind::Comma) {
                        self.advance();
                        if matches!(self.peek().kind, TokenKind::RBracket) {
                            break;
                        }
                    } else {
                        break;
                    }
                }
            }
            self.expect(TokenKind::RBracket, "`]`")?;
        }

        self.expect(TokenKind::LBrace, "`{`")?;
        let mut items = Vec::new();
        while !matches!(self.peek().kind, TokenKind::RBrace | TokenKind::Eof) {
            match &self.peek().kind {
                TokenKind::Compose => items.push(BoundaryItem::Compose(self.parse_compose()?)),
                TokenKind::Port => {
                    let ports = self.parse_port_list()?;
                    for p in ports {
                        items.push(BoundaryItem::Port(p));
                    }
                }
                TokenKind::State => {
                    let states = self.parse_state_list()?;
                    for s in states {
                        items.push(BoundaryItem::State(s));
                    }
                }
                TokenKind::Secret => {
                    let secrets = self.parse_secret_list()?;
                    for s in secrets {
                        items.push(BoundaryItem::Secret(s));
                    }
                }
                TokenKind::Assume => items.push(BoundaryItem::Assume(self.parse_assume()?)),
                TokenKind::Guarantee => {
                    items.push(BoundaryItem::Guarantee(self.parse_guarantee()?))
                }
                TokenKind::Objective => {
                    items.push(BoundaryItem::Objective(self.parse_objective()?))
                }
                other => {
                    return Err(Diagnostic::error(
                        "E_PARSE_ITEM",
                        format!(
                            "unexpected token `{:?}` inside boundary `{}`; expected compose/port/state/secret/assume/guarantee/objective",
                            other, name
                        ),
                        self.peek().span.clone(),
                    ));
                }
            }
        }
        let end = self.expect(TokenKind::RBrace, "`}`")?.span;
        Ok(BoundaryDecl {
            name,
            params,
            items,
            span: start.merge(&end),
        })
    }

    /// Strictly requires canonical `name: Type` syntax for boundary parameters.
    fn parse_param_decl(&mut self) -> Result<ParamDecl, Diagnostic> {
        let (name, name_span) = self.expect_ident("boundary parameter name")?;
        if !matches!(self.peek().kind, TokenKind::Colon) {
            return Err(Diagnostic::error(
                "E_PARSE_MISSING_TYPE",
                format!(
                    "expected `: Type` after boundary parameter `{}` (use canonical `name: Type` syntax)",
                    name
                ),
                self.peek().span.clone(),
            ));
        }
        self.advance(); // consume `:`
        let (ty, ty_span) = self.parse_type_expr()?;
        Ok(ParamDecl {
            name,
            ty,
            span: name_span.merge(&ty_span),
        })
    }

    /// Parses full `TypeExpr`:
    /// - Primitives: `Bool | Int | Float | String | Bytes | Unit` (or `()` as `Unit`)
    /// - Generics: `Name<T1, T2, ...>`
    /// - Sum / variant types: `Variant1(T1, ...) | Variant2(T2, ...) | BareVariant`
    /// - Named opaque domain types: `Thread`, `Switch`, `Packet`, ...
    fn parse_type_expr(&mut self) -> Result<(TypeExpr, Span), Diagnostic> {
        let (first_ty, first_span, first_variant) = self.parse_type_atom()?;
        if !matches!(self.peek().kind, TokenKind::Pipe) {
            if let Some(v) = first_variant {
                // Single variant with payload like `Ok(Bytes)` without `|` is still a 1-variant sum type
                return Ok((TypeExpr::Sum { variants: vec![v] }, first_span));
            }
            return Ok((first_ty, first_span));
        }

        // Sum / variant type: V1 | V2 | ...
        let mut variants = Vec::new();
        let v0 = match first_variant {
            Some(v) => v,
            None => match first_ty {
                TypeExpr::Named { name } => VariantDecl {
                    name,
                    payload: Vec::new(),
                },
                TypeExpr::Primitive { name } => VariantDecl {
                    name: name.as_str().to_string(),
                    payload: Vec::new(),
                },
                other => {
                    return Err(Diagnostic::error(
                        "E_PARSE_SUM_TYPE",
                        format!(
                            "sum type alternative must be a variant name or `Variant(T1, ...)`, found `{}`",
                            other.canonical()
                        ),
                        first_span,
                    ));
                }
            },
        };
        variants.push(v0);
        let mut end = first_span.clone();

        while matches!(self.peek().kind, TokenKind::Pipe) {
            self.advance();
            let (v_name, v_start) = self.expect_ident("sum type variant name")?;
            let mut v_end = v_start.clone();
            let mut payload = Vec::new();
            if matches!(self.peek().kind, TokenKind::LParen) {
                self.advance();
                if !matches!(self.peek().kind, TokenKind::RParen) {
                    loop {
                        let (pt, _) = self.parse_type_expr()?;
                        payload.push(pt);
                        if matches!(self.peek().kind, TokenKind::Comma) {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                }
                v_end = self.expect(TokenKind::RParen, "`)`")?.span;
            }
            end = v_end;
            variants.push(VariantDecl {
                name: v_name,
                payload,
            });
        }

        Ok((TypeExpr::Sum { variants }, first_span.merge(&end)))
    }

    fn parse_type_atom(&mut self) -> Result<(TypeExpr, Span, Option<VariantDecl>), Diagnostic> {
        // Support `()` as shorthand for `Unit`
        if matches!(self.peek().kind, TokenKind::LParen)
            && matches!(self.peek_at(1).kind, TokenKind::RParen)
        {
            let s = self.advance().span;
            let e = self.advance().span;
            return Ok((
                TypeExpr::Primitive {
                    name: PrimitiveType::Unit,
                },
                s.merge(&e),
                None,
            ));
        }

        let (name, start) = self.expect_ident("type name")?;

        // Variant with payload: `Ok(Bytes)` or `Err(Int, String)`
        if matches!(self.peek().kind, TokenKind::LParen) {
            self.advance();
            let mut payload = Vec::new();
            if !matches!(self.peek().kind, TokenKind::RParen) {
                loop {
                    let (pt, _) = self.parse_type_expr()?;
                    payload.push(pt);
                    if matches!(self.peek().kind, TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
            }
            let end = self.expect(TokenKind::RParen, "`)`")?.span;
            let v = VariantDecl {
                name: name.clone(),
                payload,
            };
            return Ok((
                TypeExpr::Sum {
                    variants: vec![v.clone()],
                },
                start.merge(&end),
                Some(v),
            ));
        }

        // Generic type: `Name<T1, T2, ...>`
        if matches!(self.peek().kind, TokenKind::Lt) {
            self.advance();
            let mut args = Vec::new();
            if matches!(self.peek().kind, TokenKind::Gt) {
                return Err(Diagnostic::error(
                    "E_PARSE_TYPE_ARGS",
                    format!(
                        "generic type `{}` requires at least one type argument",
                        name
                    ),
                    self.peek().span.clone(),
                ));
            }
            loop {
                let (arg_ty, _) = self.parse_type_expr()?;
                args.push(arg_ty);
                if matches!(self.peek().kind, TokenKind::Comma) {
                    self.advance();
                } else {
                    break;
                }
            }
            let end = self
                .expect(TokenKind::Gt, "`>` closing generic type arguments")?
                .span;
            return Ok((TypeExpr::Generic { name, args }, start.merge(&end), None));
        }

        if let Some(prim) = PrimitiveType::from_name(&name) {
            Ok((TypeExpr::Primitive { name: prim }, start, None))
        } else {
            Ok((TypeExpr::Named { name }, start, None))
        }
    }

    fn parse_compose(&mut self) -> Result<ComposeDecl, Diagnostic> {
        let start = self.expect(TokenKind::Compose, "`compose`")?.span;
        let (target, mut end) = self.expect_ident("composed boundary name")?;

        let mut args = Vec::new();
        if matches!(self.peek().kind, TokenKind::LBracket) {
            self.advance();
            if !matches!(self.peek().kind, TokenKind::RBracket) {
                loop {
                    args.push(self.parse_expr()?);
                    if matches!(self.peek().kind, TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
            }
            end = self.expect(TokenKind::RBracket, "`]`")?.span;
        }

        let mut for_var = None;
        let mut for_set = None;
        if matches!(self.peek().kind, TokenKind::For) {
            self.advance();
            let (v, _) = self.expect_ident("index variable after `for`")?;
            self.expect(TokenKind::In, "`in`")?;
            let (s, s_span) = self.expect_ident("set name after `in`")?;
            for_var = Some(v);
            for_set = Some(s);
            end = s_span;
        }

        Ok(ComposeDecl {
            target,
            args,
            for_var,
            for_set,
            span: start.merge(&end),
        })
    }

    fn parse_port_list(&mut self) -> Result<Vec<PortDecl>, Diagnostic> {
        self.expect(TokenKind::Port, "`port`")?;
        let mut ports = Vec::new();
        loop {
            let (name, start) = self.expect_ident("port name")?;
            self.expect(TokenKind::LParen, "`(`")?;
            let mut params = Vec::new();
            if !matches!(self.peek().kind, TokenKind::RParen) {
                loop {
                    let (arg_name, arg_span) = self.expect_param_ident("port parameter")?;
                    if !matches!(self.peek().kind, TokenKind::Colon) {
                        return Err(Diagnostic::error(
                            "E_PARSE_MISSING_TYPE",
                            format!(
                                "expected `: Type` after port parameter `{}` in port `{}` (use `arg: Type`)",
                                arg_name, name
                            ),
                            self.peek().span.clone(),
                        ));
                    }
                    self.advance();
                    let (ty, ty_span) = self.parse_type_expr()?;
                    params.push(PortParam {
                        name: arg_name,
                        ty,
                        span: arg_span.merge(&ty_span),
                    });
                    if matches!(self.peek().kind, TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
            }
            let mut end = self.expect(TokenKind::RParen, "`)`")?.span;
            let mut return_type = None;
            if matches!(self.peek().kind, TokenKind::Arrow) {
                self.advance();
                let (ret, ret_span) = self.parse_type_expr()?;
                return_type = Some(ret);
                end = ret_span;
            }
            ports.push(PortDecl {
                name,
                params,
                return_type,
                span: start.merge(&end),
            });
            if matches!(self.peek().kind, TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        Ok(ports)
    }

    fn parse_index_decl(&mut self) -> Result<IndexDecl, Diagnostic> {
        let start = self.expect(TokenKind::LBracket, "`[`")?.span;
        let (idx_name, idx_span) = self.expect_ident("index identifier")?;
        let ty = if matches!(self.peek().kind, TokenKind::Colon) {
            self.advance();
            let (t, _) = self.parse_type_expr()?;
            Some(t)
        } else {
            None
        };
        let end = self.expect(TokenKind::RBracket, "`]`")?.span;
        Ok(IndexDecl {
            name: idx_name,
            ty,
            span: start.merge(&idx_span).merge(&end),
        })
    }

    fn parse_state_list(&mut self) -> Result<Vec<StateDecl>, Diagnostic> {
        self.expect(TokenKind::State, "`state`")?;
        let mut states = Vec::new();
        loop {
            let (name, start) = self.expect_ident("state variable name")?;
            let index = if matches!(self.peek().kind, TokenKind::LBracket) {
                Some(self.parse_index_decl()?)
            } else {
                None
            };
            if !matches!(self.peek().kind, TokenKind::Colon) {
                return Err(Diagnostic::error(
                    "E_PARSE_MISSING_TYPE",
                    format!(
                        "expected `: Type` after state variable `{}` (all state declarations must be explicitly typed)",
                        name
                    ),
                    self.peek().span.clone(),
                ));
            }
            self.advance();
            let (ty, ty_span) = self.parse_type_expr()?;
            states.push(StateDecl {
                name,
                index,
                ty,
                span: start.merge(&ty_span),
            });
            if matches!(self.peek().kind, TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        Ok(states)
    }

    fn parse_secret_list(&mut self) -> Result<Vec<SecretDecl>, Diagnostic> {
        self.expect(TokenKind::Secret, "`secret`")?;
        let mut secrets = Vec::new();
        loop {
            let (name, start) = self.expect_ident("secret variable name")?;
            if !matches!(self.peek().kind, TokenKind::LBracket) {
                return Err(Diagnostic::error(
                    "E_PARSE_SECRET_INDEX",
                    format!(
                        "secret `{}` must be principal-indexed: use `secret {}[id: IdType]: Type` or `secret {}[id]: Type`",
                        name, name, name
                    ),
                    self.peek().span.clone(),
                ));
            }
            let index = self.parse_index_decl()?;
            if !matches!(self.peek().kind, TokenKind::Colon) {
                return Err(Diagnostic::error(
                    "E_PARSE_MISSING_TYPE",
                    format!(
                        "expected `: Type` after secret variable `{}[...]` (all secret declarations must be explicitly typed)",
                        name
                    ),
                    self.peek().span.clone(),
                ));
            }
            self.advance();
            let (ty, ty_span) = self.parse_type_expr()?;
            secrets.push(SecretDecl {
                name,
                index,
                ty,
                span: start.merge(&ty_span),
            });
            if matches!(self.peek().kind, TokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        Ok(secrets)
    }

    fn parse_assume(&mut self) -> Result<AssumeDecl, Diagnostic> {
        let start_tok = self.expect(TokenKind::Assume, "`assume`")?;
        let expr_start = self.peek().byte_start;
        let expr = self.parse_expr()?;
        let last_tok = &self.tokens[self.pos.saturating_sub(1)];
        let raw_text = self.src[expr_start..last_tok.byte_end].trim().to_string();
        Ok(AssumeDecl {
            expr,
            raw_text,
            span: start_tok.span.merge(&last_tok.span),
        })
    }

    fn parse_guarantee(&mut self) -> Result<GuaranteeDecl, Diagnostic> {
        let start_tok = self.expect(TokenKind::Guarantee, "`guarantee`")?;
        self.expect(TokenKind::Always, "`always`")?;
        let body_start = self.peek().byte_start;

        let kind = if matches!(self.peek().kind, TokenKind::Noninterference) {
            self.advance();
            self.expect(TokenKind::LParen, "`(`")?;
            let secret = self.parse_expr()?;
            self.expect(TokenKind::Comma, "`,`")?;
            let view = self.parse_expr()?;
            self.expect(TokenKind::RParen, "`)`")?;
            GuaranteeKind::Noninterference { secret, view }
        } else {
            let expr = self.parse_expr()?;
            GuaranteeKind::Always(expr)
        };

        let last_tok = &self.tokens[self.pos.saturating_sub(1)];
        let raw_text = self.src[body_start..last_tok.byte_end].trim().to_string();
        Ok(GuaranteeDecl {
            kind,
            raw_text,
            span: start_tok.span.merge(&last_tok.span),
        })
    }

    fn parse_objective(&mut self) -> Result<ObjectiveDecl, Diagnostic> {
        let start_tok = self.expect(TokenKind::Objective, "`objective`")?;
        let dir = match self.peek().kind {
            TokenKind::Minimize => {
                self.advance();
                ObjectiveDir::Minimize
            }
            TokenKind::Maximize => {
                self.advance();
                ObjectiveDir::Maximize
            }
            _ => {
                return Err(Diagnostic::error(
                    "E_PARSE_OBJECTIVE_DIR",
                    "expected `minimize` or `maximize` after `objective`",
                    self.peek().span.clone(),
                ));
            }
        };
        let metric_start = self.peek().byte_start;
        let metric = self.parse_metric_expr()?;
        let last_tok = &self.tokens[self.pos.saturating_sub(1)];
        let raw_text = self.src[metric_start..last_tok.byte_end].trim().to_string();
        Ok(ObjectiveDecl {
            dir,
            metric,
            raw_text,
            span: start_tok.span.merge(&last_tok.span),
        })
    }

    fn parse_metric_expr(&mut self) -> Result<MetricExpr, Diagnostic> {
        if matches!(self.peek().kind, TokenKind::LParen) {
            self.advance();
            let first = self.parse_metric_sum()?;
            if matches!(self.peek().kind, TokenKind::Comma) {
                let mut items = vec![first];
                while matches!(self.peek().kind, TokenKind::Comma) {
                    self.advance();
                    if matches!(self.peek().kind, TokenKind::RParen) {
                        break;
                    }
                    items.push(self.parse_metric_sum()?);
                }
                self.expect(TokenKind::RParen, "`)`")?;
                return Ok(MetricExpr::Tuple(items));
            }
            self.expect(TokenKind::RParen, "`)`")?;
            if matches!(self.peek().kind, TokenKind::Plus) {
                let mut terms = match first {
                    MetricExpr::WeightedSum(t) => t,
                    other => vec![(1.0, other)],
                };
                while matches!(self.peek().kind, TokenKind::Plus) {
                    self.advance();
                    terms.push(self.parse_weighted_metric_term()?);
                }
                return Ok(MetricExpr::WeightedSum(terms));
            }
            return Ok(first);
        }
        self.parse_metric_sum()
    }

    fn parse_metric_sum(&mut self) -> Result<MetricExpr, Diagnostic> {
        let first = self.parse_weighted_metric_term()?;
        if !matches!(self.peek().kind, TokenKind::Plus) {
            if (first.0 - 1.0).abs() < 1e-12 {
                return Ok(first.1);
            } else {
                return Ok(MetricExpr::WeightedSum(vec![first]));
            }
        }
        let mut terms = vec![first];
        while matches!(self.peek().kind, TokenKind::Plus) {
            self.advance();
            terms.push(self.parse_weighted_metric_term()?);
        }
        Ok(MetricExpr::WeightedSum(terms))
    }

    fn parse_weighted_metric_term(&mut self) -> Result<(f64, MetricExpr), Diagnostic> {
        let weight = if let TokenKind::Number(n, _) = self.peek().kind {
            if n <= 0.0 {
                return Err(Diagnostic::error(
                    "E_PARSE_WEIGHT",
                    format!("objective weight must be positive (> 0), got {}", n),
                    self.peek().span.clone(),
                ));
            }
            self.advance();
            self.expect(TokenKind::Star, "`*` after objective weight")?;
            n
        } else {
            1.0
        };
        let (name, _) = self.expect_ident("metric name")?;
        let mut args = Vec::new();
        if matches!(self.peek().kind, TokenKind::LParen) {
            self.advance();
            if !matches!(self.peek().kind, TokenKind::RParen) {
                loop {
                    args.push(self.parse_expr()?);
                    if matches!(self.peek().kind, TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
            }
            self.expect(TokenKind::RParen, "`)`")?;
        }
        Ok((weight, MetricExpr::Symbol { name, args }))
    }

    // ---- Expressions ----

    fn parse_expr(&mut self) -> Result<Expr, Diagnostic> {
        self.parse_iff()
    }

    fn parse_iff(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_implies()?;
        while matches!(self.peek().kind, TokenKind::Iff) {
            self.advance();
            let rhs = self.parse_implies()?;
            lhs = Expr::Binary {
                op: BinOp::Iff,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_implies(&mut self) -> Result<Expr, Diagnostic> {
        let lhs = self.parse_or()?;
        if matches!(self.peek().kind, TokenKind::FatArrow) {
            self.advance();
            let rhs = self.parse_implies()?;
            Ok(Expr::Binary {
                op: BinOp::Implies,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            })
        } else {
            Ok(lhs)
        }
    }

    fn parse_or(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_and()?;
        while matches!(self.peek().kind, TokenKind::Or) {
            self.advance();
            let rhs = self.parse_and()?;
            lhs = Expr::Binary {
                op: BinOp::Or,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_not()?;
        while matches!(self.peek().kind, TokenKind::And) {
            self.advance();
            let rhs = self.parse_not()?;
            lhs = Expr::Binary {
                op: BinOp::And,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_not(&mut self) -> Result<Expr, Diagnostic> {
        match &self.peek().kind {
            TokenKind::Not | TokenKind::Bang => {
                self.advance();
                let inner = self.parse_not()?;
                Ok(Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(inner),
                })
            }
            TokenKind::Eventually(bound_opt) => {
                let mut bound = bound_opt.clone();
                self.advance();
                if bound.is_none()
                    && matches!(self.peek().kind, TokenKind::LParen)
                    && matches!(
                        self.peek_at(1).kind,
                        TokenKind::Ident(_) | TokenKind::Number(_, _)
                    )
                    && matches!(self.peek_at(2).kind, TokenKind::RParen)
                {
                    let after_rparen = &self.peek_at(3).kind;
                    let starts_expr = matches!(
                        after_rparen,
                        TokenKind::Ident(_)
                            | TokenKind::LParen
                            | TokenKind::Bang
                            | TokenKind::Not
                            | TokenKind::Forall
                            | TokenKind::Exists
                            | TokenKind::True
                            | TokenKind::False
                    );
                    if starts_expr {
                        self.advance(); // (
                        let btok = self.advance();
                        bound = Some(self.src[btok.byte_start..btok.byte_end].to_string());
                        self.advance(); // )
                    }
                }
                let inner = self.parse_not()?;
                Ok(Expr::Eventually {
                    bound,
                    expr: Box::new(inner),
                })
            }
            _ => self.parse_comparison(),
        }
    }

    fn parse_comparison(&mut self) -> Result<Expr, Diagnostic> {
        let lhs = self.parse_add()?;
        let op = match self.peek().kind {
            TokenKind::Eq | TokenKind::EqEq => Some(BinOp::Eq),
            TokenKind::BangEq => Some(BinOp::Ne),
            TokenKind::Lt => Some(BinOp::Lt),
            TokenKind::Le => Some(BinOp::Le),
            TokenKind::Gt => Some(BinOp::Gt),
            TokenKind::Ge => Some(BinOp::Ge),
            TokenKind::In => Some(BinOp::In),
            TokenKind::NotIn => Some(BinOp::NotIn),
            _ => None,
        };
        if let Some(op) = op {
            self.advance();
            let rhs = self.parse_add()?;
            Ok(Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            })
        } else {
            Ok(lhs)
        }
    }

    fn parse_add(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Plus => BinOp::Add,
                TokenKind::Minus => BinOp::Sub,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_mul()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Star => BinOp::Mul,
                TokenKind::Slash => BinOp::Div,
                _ => break,
            };
            self.advance();
            let rhs = self.parse_unary()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, Diagnostic> {
        if matches!(self.peek().kind, TokenKind::Minus) {
            self.advance();
            let inner = self.parse_unary()?;
            Ok(Expr::Unary {
                op: UnaryOp::Neg,
                expr: Box::new(inner),
            })
        } else {
            self.parse_postfix()
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, Diagnostic> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek().kind {
                TokenKind::LBracket => {
                    self.advance();
                    let idx = self.parse_expr()?;
                    self.expect(TokenKind::RBracket, "`]`")?;
                    expr = Expr::Index {
                        base: Box::new(expr),
                        index: Box::new(idx),
                    };
                }
                TokenKind::Dot => {
                    self.advance();
                    let (field, _) = self.expect_ident("field name after `.`")?;
                    expr = Expr::Field {
                        base: Box::new(expr),
                        field,
                    };
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, Diagnostic> {
        match self.peek().kind.clone() {
            TokenKind::Forall | TokenKind::Exists => {
                let kind = if matches!(self.peek().kind, TokenKind::Forall) {
                    QuantKind::Forall
                } else {
                    QuantKind::Exists
                };
                self.advance();
                let mut vars = Vec::new();
                loop {
                    let (v, _) = self.expect_ident("quantified variable")?;
                    vars.push(v);
                    if matches!(self.peek().kind, TokenKind::Comma) {
                        self.advance();
                    } else {
                        break;
                    }
                }
                let domain = if matches!(self.peek().kind, TokenKind::In) {
                    self.advance();
                    Some(Box::new(self.parse_postfix()?))
                } else {
                    None
                };
                self.expect(TokenKind::Colon, "`:` in quantifier")?;
                let body = self.parse_expr()?;
                Ok(Expr::Quantifier {
                    kind,
                    vars,
                    domain,
                    body: Box::new(body),
                })
            }
            TokenKind::Ident(name) => {
                self.advance();
                if matches!(self.peek().kind, TokenKind::LParen) {
                    self.advance();
                    let mut args = Vec::new();
                    if !matches!(self.peek().kind, TokenKind::RParen) {
                        loop {
                            args.push(self.parse_expr()?);
                            if matches!(self.peek().kind, TokenKind::Comma) {
                                self.advance();
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect(TokenKind::RParen, "`)`")?;
                    Ok(Expr::Call { name, args })
                } else {
                    Ok(Expr::Ident(name))
                }
            }
            TokenKind::Number(n, raw) => {
                self.advance();
                Ok(Expr::Number(n, raw))
            }
            TokenKind::Str(s) => {
                self.advance();
                Ok(Expr::Str(s))
            }
            TokenKind::True => {
                self.advance();
                Ok(Expr::Bool(true))
            }
            TokenKind::False => {
                self.advance();
                Ok(Expr::Bool(false))
            }
            TokenKind::LParen => {
                self.advance();
                let inner = self.parse_expr()?;
                self.expect(TokenKind::RParen, "`)`")?;
                Ok(inner)
            }
            TokenKind::Pipe => {
                self.advance();
                let inner = self.parse_add()?;
                self.expect(TokenKind::Pipe, "closing `|` for absolute value")?;
                Ok(Expr::Abs(Box::new(inner)))
            }
            other => Err(Diagnostic::error(
                "E_PARSE_EXPR",
                format!("unexpected token `{:?}` in expression", other),
                self.peek().span.clone(),
            )),
        }
    }
}
