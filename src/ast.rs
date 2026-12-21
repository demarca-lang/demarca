// Copyright (c) 2026 King Abdullah University of Science and Technology (KAUST)
// SPDX-License-Identifier: Apache-2.0

use crate::span::Span;
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PrimitiveType {
    Bool,
    Int,
    Float,
    String,
    Bytes,
    Unit,
}

impl PrimitiveType {
    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "Bool" => Some(PrimitiveType::Bool),
            "Int" => Some(PrimitiveType::Int),
            "Float" => Some(PrimitiveType::Float),
            "String" => Some(PrimitiveType::String),
            "Bytes" => Some(PrimitiveType::Bytes),
            "Unit" => Some(PrimitiveType::Unit),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            PrimitiveType::Bool => "Bool",
            PrimitiveType::Int => "Int",
            PrimitiveType::Float => "Float",
            PrimitiveType::String => "String",
            PrimitiveType::Bytes => "Bytes",
            PrimitiveType::Unit => "Unit",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VariantDecl {
    pub name: String,
    pub payload: Vec<TypeExpr>,
}

impl VariantDecl {
    pub fn canonical(&self) -> String {
        if self.payload.is_empty() {
            self.name.clone()
        } else {
            let ps: Vec<String> = self.payload.iter().map(|t| t.canonical()).collect();
            format!("{}({})", self.name, ps.join(", "))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TypeExpr {
    Primitive { name: PrimitiveType },
    Named { name: String },
    Generic { name: String, args: Vec<TypeExpr> },
    Sum { variants: Vec<VariantDecl> },
}

impl TypeExpr {
    pub fn canonical(&self) -> String {
        match self {
            TypeExpr::Primitive { name } => name.as_str().to_string(),
            TypeExpr::Named { name } => name.clone(),
            TypeExpr::Generic { name, args } => {
                let rendered: Vec<String> = args.iter().map(|a| a.canonical()).collect();
                format!("{}<{}>", name, rendered.join(", "))
            }
            TypeExpr::Sum { variants } => {
                let rendered: Vec<String> = variants.iter().map(|v| v.canonical()).collect();
                rendered.join(" | ")
            }
        }
    }

    pub fn contains_float(&self) -> bool {
        match self {
            TypeExpr::Primitive {
                name: PrimitiveType::Float,
            } => true,
            TypeExpr::Primitive { .. } | TypeExpr::Named { .. } => false,
            TypeExpr::Generic { args, .. } => args.iter().any(|a| a.contains_float()),
            TypeExpr::Sum { variants } => variants
                .iter()
                .any(|v| v.payload.iter().any(|p| p.contains_float())),
        }
    }
}

impl fmt::Display for TypeExpr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.canonical())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Program {
    pub boundaries: Vec<BoundaryDecl>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParamDecl {
    pub name: String,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoundaryDecl {
    pub name: String,
    pub params: Vec<ParamDecl>,
    pub items: Vec<BoundaryItem>,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BoundaryItem {
    Compose(ComposeDecl),
    Port(PortDecl),
    State(StateDecl),
    Secret(SecretDecl),
    Assume(AssumeDecl),
    Guarantee(GuaranteeDecl),
    Objective(ObjectiveDecl),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComposeDecl {
    pub target: String,
    pub args: Vec<Expr>,
    pub for_var: Option<String>,
    pub for_set: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortParam {
    pub name: String,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortDecl {
    pub name: String,
    pub params: Vec<PortParam>,
    pub return_type: Option<TypeExpr>,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexDecl {
    pub name: String,
    pub ty: Option<TypeExpr>,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateDecl {
    pub name: String,
    pub index: Option<IndexDecl>,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretDecl {
    pub name: String,
    pub index: IndexDecl,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssumeDecl {
    pub expr: Expr,
    pub raw_text: String,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum GuaranteeKind {
    Always(Expr),
    Noninterference { secret: Expr, view: Expr },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuaranteeDecl {
    pub kind: GuaranteeKind,
    pub raw_text: String,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ObjectiveDir {
    Minimize,
    Maximize,
}

impl fmt::Display for ObjectiveDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ObjectiveDir::Minimize => write!(f, "minimize"),
            ObjectiveDir::Maximize => write!(f, "maximize"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectiveDecl {
    pub dir: ObjectiveDir,
    pub metric: MetricExpr,
    pub raw_text: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MetricExpr {
    Symbol { name: String, args: Vec<Expr> },
    WeightedSum(Vec<(f64, MetricExpr)>),
    Tuple(Vec<MetricExpr>),
}

impl MetricExpr {
    pub fn canonical(&self) -> String {
        match self {
            MetricExpr::Symbol { name, args } => {
                if args.is_empty() {
                    name.clone()
                } else {
                    let rendered: Vec<String> = args.iter().map(|a| a.canonical()).collect();
                    format!("{}({})", name, rendered.join(", "))
                }
            }
            MetricExpr::WeightedSum(terms) => {
                let parts: Vec<String> = terms
                    .iter()
                    .map(|(w, m)| {
                        if (*w - 1.0).abs() < 1e-12 {
                            m.canonical()
                        } else {
                            format!("{} * {}", format_weight(*w), m.canonical())
                        }
                    })
                    .collect();
                parts.join(" + ")
            }
            MetricExpr::Tuple(items) => {
                let parts: Vec<String> = items.iter().map(|m| m.canonical()).collect();
                format!("({})", parts.join(", "))
            }
        }
    }

    pub fn collect_metric_symbols(&self, out: &mut Vec<String>) {
        match self {
            MetricExpr::Symbol { name, .. } => {
                if !out.contains(name) {
                    out.push(name.clone());
                }
            }
            MetricExpr::WeightedSum(terms) => {
                for (_, m) in terms {
                    m.collect_metric_symbols(out);
                }
            }
            MetricExpr::Tuple(items) => {
                for m in items {
                    m.collect_metric_symbols(out);
                }
            }
        }
    }
}

fn format_weight(w: f64) -> String {
    if (w - w.round()).abs() < 1e-12 {
        format!("{}", w.round() as i64)
    } else {
        format!("{}", w)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BinOp {
    // Logical
    Iff,
    Implies,
    Or,
    And,
    // Comparison
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    In,
    NotIn,
    // Arithmetic
    Add,
    Sub,
    Mul,
    Div,
}

impl BinOp {
    pub fn as_str(&self) -> &'static str {
        match self {
            BinOp::Iff => "<=>",
            BinOp::Implies => "=>",
            BinOp::Or => "or",
            BinOp::And => "and",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::In => "in",
            BinOp::NotIn => "not_in",
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
        }
    }

    pub fn is_comparison(&self) -> bool {
        matches!(
            self,
            BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge
                | BinOp::In
                | BinOp::NotIn
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnaryOp {
    Not,
    Neg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QuantKind {
    Forall,
    Exists,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Expr {
    Ident(String),
    Number(f64, String),
    Str(String),
    Bool(bool),
    Call {
        name: String,
        args: Vec<Expr>,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    Field {
        base: Box<Expr>,
        field: String,
    },
    Abs(Box<Expr>),
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Eventually {
        bound: Option<String>,
        expr: Box<Expr>,
    },
    Quantifier {
        kind: QuantKind,
        vars: Vec<String>,
        domain: Option<Box<Expr>>,
        body: Box<Expr>,
    },
}

impl Expr {
    pub fn canonical(&self) -> String {
        match self {
            Expr::Ident(s) => s.clone(),
            Expr::Number(_, raw) => raw.clone(),
            Expr::Str(s) => format!("{:?}", s),
            Expr::Bool(b) => if *b { "true" } else { "false" }.to_string(),
            Expr::Call { name, args } => {
                let rendered: Vec<String> = args.iter().map(|a| a.canonical()).collect();
                format!("{}({})", name, rendered.join(", "))
            }
            Expr::Index { base, index } => format!("{}[{}]", base.canonical(), index.canonical()),
            Expr::Field { base, field } => format!("{}.{}", base.canonical(), field),
            Expr::Abs(inner) => format!("|{}|", inner.canonical()),
            Expr::Unary { op, expr } => match op {
                UnaryOp::Not => match expr.as_ref() {
                    Expr::Binary { .. } | Expr::Quantifier { .. } => {
                        format!("!({})", expr.canonical())
                    }
                    _ => format!("!{}", expr.canonical()),
                },
                UnaryOp::Neg => format!("-{}", expr.canonical()),
            },
            Expr::Binary { op, lhs, rhs } => {
                format!("({} {} {})", lhs.canonical(), op.as_str(), rhs.canonical())
            }
            Expr::Eventually { bound, expr } => match bound {
                Some(b) => format!("eventually_{} ({})", b, expr.canonical()),
                None => format!("eventually ({})", expr.canonical()),
            },
            Expr::Quantifier {
                kind,
                vars,
                domain,
                body,
            } => {
                let kw = match kind {
                    QuantKind::Forall => "forall",
                    QuantKind::Exists => "exists",
                };
                match domain {
                    Some(dom) => format!(
                        "({} {} in {}: {})",
                        kw,
                        vars.join(", "),
                        dom.canonical(),
                        body.canonical()
                    ),
                    None => format!("({} {}: {})", kw, vars.join(", "), body.canonical()),
                }
            }
        }
    }

    pub fn substitute_ident(&self, from: &str, to: &str) -> Expr {
        match self {
            Expr::Ident(s) if s == from => Expr::Ident(to.to_string()),
            Expr::Ident(_) | Expr::Number(_, _) | Expr::Str(_) | Expr::Bool(_) => self.clone(),
            Expr::Call { name, args } => Expr::Call {
                name: name.clone(),
                args: args.iter().map(|a| a.substitute_ident(from, to)).collect(),
            },
            Expr::Index { base, index } => Expr::Index {
                base: Box::new(base.substitute_ident(from, to)),
                index: Box::new(index.substitute_ident(from, to)),
            },
            Expr::Field { base, field } => Expr::Field {
                base: Box::new(base.substitute_ident(from, to)),
                field: field.clone(),
            },
            Expr::Abs(inner) => Expr::Abs(Box::new(inner.substitute_ident(from, to))),
            Expr::Unary { op, expr } => Expr::Unary {
                op: *op,
                expr: Box::new(expr.substitute_ident(from, to)),
            },
            Expr::Binary { op, lhs, rhs } => Expr::Binary {
                op: *op,
                lhs: Box::new(lhs.substitute_ident(from, to)),
                rhs: Box::new(rhs.substitute_ident(from, to)),
            },
            Expr::Eventually { bound, expr } => Expr::Eventually {
                bound: bound.clone(),
                expr: Box::new(expr.substitute_ident(from, to)),
            },
            Expr::Quantifier {
                kind,
                vars,
                domain,
                body,
            } => {
                let shadowed = vars.iter().any(|v| v == from);
                Expr::Quantifier {
                    kind: *kind,
                    vars: vars.clone(),
                    domain: domain
                        .as_ref()
                        .map(|d| Box::new(d.substitute_ident(from, to))),
                    body: if shadowed {
                        body.clone()
                    } else {
                        Box::new(body.substitute_ident(from, to))
                    },
                }
            }
        }
    }

    pub fn contains_eventually(&self) -> Option<String> {
        match self {
            Expr::Eventually { bound, .. } => {
                Some(bound.clone().unwrap_or_else(|| "T".to_string()))
            }
            Expr::Unary { expr, .. } | Expr::Abs(expr) => expr.contains_eventually(),
            Expr::Binary { lhs, rhs, .. } => lhs
                .contains_eventually()
                .or_else(|| rhs.contains_eventually()),
            Expr::Quantifier { body, .. } => body.contains_eventually(),
            _ => None,
        }
    }

    /// Root identifier of an indexed/field/call expression, e.g. `secret[dom]` -> Some("secret").
    pub fn root_ident(&self) -> Option<&str> {
        match self {
            Expr::Ident(s) => Some(s.as_str()),
            Expr::Index { base, .. } | Expr::Field { base, .. } => base.root_ident(),
            Expr::Call { name, .. } => Some(name.as_str()),
            _ => None,
        }
    }
}
