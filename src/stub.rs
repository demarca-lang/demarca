// Copyright (c) 2026 King Abdullah University of Science and Technology (KAUST)
// SPDX-License-Identifier: Apache-2.0

use crate::ast::{PrimitiveType, TypeExpr, VariantDecl};
use crate::compose::FlattenedBoundary;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StubLang {
    Rust,
    Go,
    Python,
}

impl StubLang {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "rust" | "rs" => Some(StubLang::Rust),
            "go" | "golang" => Some(StubLang::Go),
            "python" | "py" => Some(StubLang::Python),
            _ => None,
        }
    }
}

pub fn emit_stub(flat: &FlattenedBoundary, lang: StubLang) -> String {
    let reg = TypeRegistry::collect(flat);
    match lang {
        StubLang::Rust => emit_rust_stub(flat, &reg),
        StubLang::Go => emit_go_stub(flat, &reg),
        StubLang::Python => emit_python_stub(flat, &reg),
    }
}

/// Collects all opaque domain types, custom generics, and sum types across ports & public state
/// (intentionally excluding `secret` variables so confidential types/names do not leak).
struct TypeRegistry {
    named_types: BTreeSet<String>,
    /// Custom non-builtin generic name -> arity
    custom_generics: BTreeMap<String, usize>,
    /// Canonical sum signature -> (AssignedTypeName, Vec<VariantDecl>, contains_float)
    sum_types: BTreeMap<String, (String, Vec<VariantDecl>, bool)>,
    uses_result: bool,
    uses_option: bool,
    uses_set: bool,
    uses_map: bool,
}

impl TypeRegistry {
    fn collect(flat: &FlattenedBoundary) -> Self {
        let mut reg = Self {
            named_types: BTreeSet::new(),
            custom_generics: BTreeMap::new(),
            sum_types: BTreeMap::new(),
            uses_result: false,
            uses_option: false,
            uses_set: false,
            uses_map: false,
        };
        for p in &flat.ports {
            for pp in &p.params {
                let hint = format!("{}{}Arg", to_pascal_case(&p.name), to_pascal_case(&pp.name));
                reg.visit(&pp.ty, &hint);
            }
            if let Some(rt) = &p.return_type {
                let hint = format!("{}Result", to_pascal_case(&p.name));
                reg.visit(rt, &hint);
            }
        }
        for s in &flat.states {
            if let Some(idx) = &s.index {
                let hint = format!("{}Index", to_pascal_case(&s.name));
                reg.visit(&idx.ty, &hint);
            }
            let hint = format!("{}State", to_pascal_case(&s.name));
            reg.visit(&s.ty, &hint);
        }
        reg
    }

    fn visit(&mut self, ty: &TypeExpr, sum_hint: &str) {
        match ty {
            TypeExpr::Primitive { .. } => {}
            TypeExpr::Named { name } => {
                self.named_types.insert(to_pascal_case(name));
            }
            TypeExpr::Generic { name, args } => {
                match name.as_str() {
                    "List" => {}
                    "Set" => self.uses_set = true,
                    "Map" => self.uses_map = true,
                    "Option" => self.uses_option = true,
                    "Result" => self.uses_result = true,
                    other => {
                        self.custom_generics
                            .entry(to_pascal_case(other))
                            .or_insert(args.len());
                    }
                }
                for (i, a) in args.iter().enumerate() {
                    self.visit(a, &format!("{}Item{}", sum_hint, i + 1));
                }
            }
            TypeExpr::Sum { variants } => {
                let key = ty.canonical();
                if !self.sum_types.contains_key(&key) {
                    let mut assigned = sum_hint.to_string();
                    let mut suffix = 2usize;
                    while self.sum_types.values().any(|(n, _, _)| n == &assigned)
                        || self.named_types.contains(&assigned)
                    {
                        assigned = format!("{}{}", sum_hint, suffix);
                        suffix += 1;
                    }
                    self.sum_types
                        .insert(key, (assigned, variants.clone(), ty.contains_float()));
                }
                for v in variants {
                    for (i, p) in v.payload.iter().enumerate() {
                        self.visit(
                            p,
                            &format!("{}{}Field{}", sum_hint, to_pascal_case(&v.name), i + 1),
                        );
                    }
                }
            }
        }
    }

    fn sum_name(&self, ty: &TypeExpr) -> String {
        self.sum_types
            .get(&ty.canonical())
            .map(|(n, _, _)| n.clone())
            .unwrap_or_else(|| "SumValue".to_string())
    }
}

fn to_snake_case(s: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                let prev = chars[i - 1];
                let next_lower = chars.get(i + 1).is_some_and(|n| n.is_ascii_lowercase());
                if prev.is_ascii_lowercase()
                    || prev.is_ascii_digit()
                    || (prev.is_ascii_uppercase() && next_lower)
                {
                    out.push('_');
                }
            }
            out.push(c.to_ascii_lowercase());
        } else if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "op".to_string()
    } else {
        out
    }
}

fn to_pascal_case(s: &str) -> String {
    let mut out = String::new();
    let mut cap_next = true;
    for c in s.chars() {
        if c == '_' || c == '-' {
            cap_next = true;
        } else if cap_next {
            out.push(c.to_ascii_uppercase());
            cap_next = false;
        } else {
            out.push(c);
        }
    }
    if out.is_empty() {
        "Op".to_string()
    } else {
        out
    }
}

fn sanitize_rust_ident(raw: &str) -> String {
    let s = to_snake_case(raw);
    const KEYWORDS: &[&str] = &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
        "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
        "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait",
        "true", "type", "unsafe", "use", "where", "while", "abstract", "become", "box", "do",
        "final", "macro", "override", "priv", "try", "typeof", "unsized", "virtual", "yield",
    ];
    if KEYWORDS.contains(&s.as_str()) {
        format!("{}_arg", s)
    } else {
        s
    }
}

fn sanitize_go_ident(raw: &str) -> String {
    let mut s: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        s = "arg".to_string();
    }
    const KEYWORDS: &[&str] = &[
        "break",
        "case",
        "chan",
        "const",
        "continue",
        "default",
        "defer",
        "else",
        "fallthrough",
        "for",
        "func",
        "go",
        "goto",
        "if",
        "import",
        "interface",
        "map",
        "package",
        "range",
        "return",
        "select",
        "struct",
        "switch",
        "type",
        "var",
    ];
    if KEYWORDS.contains(&s.as_str()) {
        format!("{}_arg", s)
    } else {
        s
    }
}

fn sanitize_py_ident(raw: &str) -> String {
    let s = to_snake_case(raw);
    const KEYWORDS: &[&str] = &[
        "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class",
        "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global",
        "if", "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return",
        "try", "while", "with", "yield",
    ];
    if KEYWORDS.contains(&s.as_str()) {
        format!("{}_", s)
    } else {
        s
    }
}

// ---------------------------------------------------------------------------
// Rust stub emitter
// ---------------------------------------------------------------------------

fn rust_type(ty: &TypeExpr, reg: &TypeRegistry) -> String {
    match ty {
        TypeExpr::Primitive { name } => match name {
            PrimitiveType::Bool => "bool".to_string(),
            PrimitiveType::Int => "i64".to_string(),
            PrimitiveType::Float => "f64".to_string(),
            PrimitiveType::String => "String".to_string(),
            PrimitiveType::Bytes => "Vec<u8>".to_string(),
            PrimitiveType::Unit => "()".to_string(),
        },
        TypeExpr::Named { name } => to_pascal_case(name),
        TypeExpr::Generic { name, args } => match name.as_str() {
            "List" if args.len() == 1 => format!("Vec<{}>", rust_type(&args[0], reg)),
            "Set" if args.len() == 1 => {
                format!("std::collections::BTreeSet<{}>", rust_type(&args[0], reg))
            }
            "Map" if args.len() == 2 => format!(
                "std::collections::BTreeMap<{}, {}>",
                rust_type(&args[0], reg),
                rust_type(&args[1], reg)
            ),
            "Option" if args.len() == 1 => format!("Option<{}>", rust_type(&args[0], reg)),
            "Result" if args.len() == 2 => format!(
                "Result<{}, {}>",
                rust_type(&args[0], reg),
                rust_type(&args[1], reg)
            ),
            other => {
                let rendered: Vec<String> = args.iter().map(|a| rust_type(a, reg)).collect();
                format!("{}<{}>", to_pascal_case(other), rendered.join(", "))
            }
        },
        TypeExpr::Sum { .. } => reg.sum_name(ty),
    }
}

fn emit_rust_stub(flat: &FlattenedBoundary, reg: &TypeRegistry) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "//! Auto-generated locked exterior interface stub for boundary `{}`.\n",
        flat.name
    ));
    out.push_str("//! Generated by `demarca emit-stub --lang rust`. DO NOT EDIT.\n");
    if !flat.secrets.is_empty() {
        let secs: Vec<&str> = flat.secrets.iter().map(|s| s.name.as_str()).collect();
        out.push_str(&format!(
            "//! Declared secrets (intentionally omitted from exterior trait): {}\n",
            secs.join(", ")
        ));
    }
    out.push_str("\n#![allow(dead_code, non_camel_case_types, unused_variables)]\n\n");

    // Opaque domain types (Ord + Hash so they work directly in BTreeMap/BTreeSet)
    for name in &reg.named_types {
        out.push_str("#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]\n");
        out.push_str(&format!("pub struct {}(pub String);\n\n", name));
    }

    // Custom generic wrappers if any non-builtin generic appears
    for (name, arity) in &reg.custom_generics {
        let tparams: Vec<String> = (0..*arity).map(|i| format!("T{}", i + 1)).collect();
        let tup = if tparams.len() == 1 {
            tparams[0].clone()
        } else {
            format!("({})", tparams.join(", "))
        };
        out.push_str("#[derive(Debug, Clone, PartialEq)]\n");
        out.push_str(&format!(
            "pub struct {}<{}>(pub std::marker::PhantomData<{}>);\n\n",
            name,
            tparams.join(", "),
            tup
        ));
    }

    // Sum / variant types as real Rust enums
    for (enum_name, variants, has_float) in reg.sum_types.values() {
        if *has_float {
            out.push_str("#[derive(Debug, Clone, PartialEq)]\n");
        } else {
            out.push_str("#[derive(Debug, Clone, PartialEq, Eq)]\n");
        }
        out.push_str(&format!("pub enum {} {{\n", enum_name));
        for v in variants {
            let vname = to_pascal_case(&v.name);
            if v.payload.is_empty() {
                out.push_str(&format!("    {},\n", vname));
            } else {
                let fields: Vec<String> = v.payload.iter().map(|p| rust_type(p, reg)).collect();
                out.push_str(&format!("    {}({}),\n", vname, fields.join(", ")));
            }
        }
        out.push_str("}\n\n");
    }

    let trait_name = format!("{}Exterior", to_pascal_case(&flat.name));
    out.push_str(&format!(
        "/// Locked exterior port & state observation trait for `{}`.\n",
        flat.name
    ));
    out.push_str(&format!("pub trait {} {{\n", trait_name));

    for p in &flat.ports {
        let method = sanitize_rust_ident(&p.name);
        let mut params = vec!["&mut self".to_string()];
        for (idx, pp) in p.params.iter().enumerate() {
            let base = sanitize_rust_ident(&pp.name);
            let pname = if p.params[..idx]
                .iter()
                .any(|prev| sanitize_rust_ident(&prev.name) == base)
            {
                format!("{}_{}", base, idx)
            } else {
                base
            };
            params.push(format!("{}: {}", pname, rust_type(&pp.ty, reg)));
        }
        let ret = match &p.return_type {
            Some(rt) => format!(" -> {}", rust_type(rt, reg)),
            None => String::new(),
        };
        out.push_str(&format!(
            "    /// Port `{}` (from `{}`).\n",
            p.name, p.source_boundary
        ));
        out.push_str(&format!(
            "    fn {}({}){};\n",
            method,
            params.join(", "),
            ret
        ));
    }

    if !flat.states.is_empty() {
        out.push('\n');
        for s in &flat.states {
            let method = format!("observe_{}", sanitize_rust_ident(&s.name));
            let args = match &s.index {
                Some(idx) => format!(
                    "&self, {}: {}",
                    sanitize_rust_ident(&idx.name),
                    rust_type(&idx.ty, reg)
                ),
                None => "&self".to_string(),
            };
            out.push_str(&format!(
                "    /// Boundary-visible state `{}` (from `{}`).\n",
                s.name, s.source_boundary
            ));
            out.push_str(&format!(
                "    fn {}({}) -> {};\n",
                method,
                args,
                rust_type(&s.ty, reg)
            ));
        }
    }

    out.push_str("}\n");
    out
}

// ---------------------------------------------------------------------------
// Go stub emitter
// ---------------------------------------------------------------------------

fn go_type(ty: &TypeExpr, reg: &TypeRegistry) -> String {
    match ty {
        TypeExpr::Primitive { name } => match name {
            PrimitiveType::Bool => "bool".to_string(),
            PrimitiveType::Int => "int64".to_string(),
            PrimitiveType::Float => "float64".to_string(),
            PrimitiveType::String => "string".to_string(),
            PrimitiveType::Bytes => "[]byte".to_string(),
            PrimitiveType::Unit => "struct{}".to_string(),
        },
        TypeExpr::Named { name } => to_pascal_case(name),
        TypeExpr::Generic { name, args } => match name.as_str() {
            "List" if args.len() == 1 => format!("[]{}", go_type(&args[0], reg)),
            "Set" if args.len() == 1 => format!("map[{}]struct{{}}", go_type(&args[0], reg)),
            "Map" if args.len() == 2 => {
                format!("map[{}]{}", go_type(&args[0], reg), go_type(&args[1], reg))
            }
            "Option" if args.len() == 1 => format!("*{}", go_type(&args[0], reg)),
            "Result" if args.len() == 2 => {
                format!(
                    "Result[{}, {}]",
                    go_type(&args[0], reg),
                    go_type(&args[1], reg)
                )
            }
            other => {
                let rendered: Vec<String> = args.iter().map(|a| go_type(a, reg)).collect();
                format!("{}[{}]", to_pascal_case(other), rendered.join(", "))
            }
        },
        TypeExpr::Sum { .. } => reg.sum_name(ty),
    }
}

fn emit_go_stub(flat: &FlattenedBoundary, reg: &TypeRegistry) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "// Auto-generated locked exterior interface stub for boundary `{}`.\n",
        flat.name
    ));
    out.push_str("// Generated by `demarca emit-stub --lang go`. DO NOT EDIT.\n");
    if !flat.secrets.is_empty() {
        let secs: Vec<&str> = flat.secrets.iter().map(|s| s.name.as_str()).collect();
        out.push_str(&format!(
            "// Declared secrets (intentionally omitted from exterior interface): {}\n",
            secs.join(", ")
        ));
    }
    out.push_str("package boundary\n\n");

    // Opaque domain types (comparable string aliases so they work as Go map/set keys)
    for name in &reg.named_types {
        out.push_str(&format!("type {} string\n", name));
    }
    if !reg.named_types.is_empty() {
        out.push('\n');
    }

    // Generic Result[T, E] struct when Result<T, E> is used
    if reg.uses_result {
        out.push_str("type Result[T any, E any] struct {\n");
        out.push_str("\tValue T\n\tErr   E\n\tIsOk  bool\n");
        out.push_str("}\n\n");
    }

    // Custom generic structs if any non-builtin generic appears
    for (name, arity) in &reg.custom_generics {
        let tparams: Vec<String> = (0..*arity).map(|i| format!("T{} any", i + 1)).collect();
        out.push_str(&format!(
            "type {}[{}] struct{{}}\n\n",
            name,
            tparams.join(", ")
        ));
    }

    // Sum / variant types as sealed Go interfaces + variant structs
    for (sum_name, variants, _) in reg.sum_types.values() {
        let marker = format!("is{}", sum_name);
        out.push_str(&format!(
            "type {} interface {{\n\t{}()\n}}\n\n",
            sum_name, marker
        ));
        for v in variants {
            let vstruct = format!("{}{}", sum_name, to_pascal_case(&v.name));
            if v.payload.is_empty() {
                out.push_str(&format!("type {} struct{{}}\n", vstruct));
            } else {
                out.push_str(&format!("type {} struct {{\n", vstruct));
                for (i, p) in v.payload.iter().enumerate() {
                    out.push_str(&format!("\tField{} {}\n", i + 1, go_type(p, reg)));
                }
                out.push_str("}\n");
            }
            out.push_str(&format!("func ({}) {}() {{}}\n\n", vstruct, marker));
        }
    }

    let iface_name = format!("{}Exterior", to_pascal_case(&flat.name));
    out.push_str(&format!(
        "// {} defines the locked exterior port & state observation surface for {}.\n",
        iface_name, flat.name
    ));
    out.push_str(&format!("type {} interface {{\n", iface_name));

    for p in &flat.ports {
        let method = to_pascal_case(&p.name);
        let mut params = Vec::new();
        for (idx, pp) in p.params.iter().enumerate() {
            let base = sanitize_go_ident(&pp.name);
            let pname = if p.params[..idx]
                .iter()
                .any(|prev| sanitize_go_ident(&prev.name) == base)
            {
                format!("{}_{}", base, idx)
            } else {
                base
            };
            params.push(format!("{} {}", pname, go_type(&pp.ty, reg)));
        }
        let ret = match &p.return_type {
            Some(rt) => format!(" {}", go_type(rt, reg)),
            None => String::new(),
        };
        out.push_str(&format!(
            "\t// Port {} (from {})\n",
            p.name, p.source_boundary
        ));
        out.push_str(&format!("\t{}({}){}\n", method, params.join(", "), ret));
    }

    for s in &flat.states {
        let method = format!("Observe{}", to_pascal_case(&s.name));
        let args = match &s.index {
            Some(idx) => format!("{} {}", sanitize_go_ident(&idx.name), go_type(&idx.ty, reg)),
            None => String::new(),
        };
        out.push_str(&format!(
            "\t// Boundary-visible state {} (from {})\n",
            s.name, s.source_boundary
        ));
        out.push_str(&format!("\t{}({}) {}\n", method, args, go_type(&s.ty, reg)));
    }

    out.push_str("}\n");
    out
}

// ---------------------------------------------------------------------------
// Python stub emitter
// ---------------------------------------------------------------------------

fn py_type(ty: &TypeExpr, reg: &TypeRegistry) -> String {
    match ty {
        TypeExpr::Primitive { name } => match name {
            PrimitiveType::Bool => "bool".to_string(),
            PrimitiveType::Int => "int".to_string(),
            PrimitiveType::Float => "float".to_string(),
            PrimitiveType::String => "str".to_string(),
            PrimitiveType::Bytes => "bytes".to_string(),
            PrimitiveType::Unit => "None".to_string(),
        },
        TypeExpr::Named { name } => to_pascal_case(name),
        TypeExpr::Generic { name, args } => match name.as_str() {
            "List" if args.len() == 1 => format!("list[{}]", py_type(&args[0], reg)),
            "Set" if args.len() == 1 => format!("set[{}]", py_type(&args[0], reg)),
            "Map" if args.len() == 2 => {
                format!(
                    "dict[{}, {}]",
                    py_type(&args[0], reg),
                    py_type(&args[1], reg)
                )
            }
            "Option" if args.len() == 1 => format!("Optional[{}]", py_type(&args[0], reg)),
            "Result" if args.len() == 2 => {
                format!(
                    "Union[{}, {}]",
                    py_type(&args[0], reg),
                    py_type(&args[1], reg)
                )
            }
            other => {
                let rendered: Vec<String> = args.iter().map(|a| py_type(a, reg)).collect();
                format!("{}[{}]", to_pascal_case(other), rendered.join(", "))
            }
        },
        TypeExpr::Sum { .. } => reg.sum_name(ty),
    }
}

fn emit_python_stub(flat: &FlattenedBoundary, reg: &TypeRegistry) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "\"\"\"Auto-generated locked exterior Protocol stub for boundary `{}`.\n\n",
        flat.name
    ));
    out.push_str("Generated by `demarca emit-stub --lang python`. DO NOT EDIT.\n\"\"\"\n\n");
    out.push_str("from __future__ import annotations\n\n");

    if !reg.sum_types.is_empty() {
        out.push_str("from dataclasses import dataclass\n");
    }
    let mut typing_imports: BTreeSet<&str> = BTreeSet::from(["Protocol", "runtime_checkable"]);
    if !reg.named_types.is_empty() {
        typing_imports.insert("NewType");
    }
    if reg.uses_option {
        typing_imports.insert("Optional");
    }
    if reg.uses_result || !reg.sum_types.is_empty() {
        typing_imports.insert("Union");
    }
    if !reg.custom_generics.is_empty() {
        typing_imports.insert("Generic");
        typing_imports.insert("TypeVar");
    }
    let imp_list: Vec<&str> = typing_imports.into_iter().collect();
    out.push_str(&format!("from typing import {}\n\n", imp_list.join(", ")));

    // Opaque domain types
    for name in &reg.named_types {
        out.push_str(&format!("{} = NewType(\"{}\", str)\n", name, name));
    }
    if !reg.named_types.is_empty() {
        out.push('\n');
    }

    // Custom generics
    for (name, arity) in &reg.custom_generics {
        let tvars: Vec<String> = (0..*arity)
            .map(|i| format!("_{}_T{}", name, i + 1))
            .collect();
        for tv in &tvars {
            out.push_str(&format!("{} = TypeVar(\"{}\")\n", tv, tv));
        }
        out.push_str(&format!(
            "class {}(Generic[{}]):\n    pass\n\n",
            name,
            tvars.join(", ")
        ));
    }

    // Sum / variant types as frozen dataclasses + Union alias
    for (sum_name, variants, _) in reg.sum_types.values() {
        let mut variant_cls_names = Vec::new();
        for v in variants {
            let vcls = format!("{}_{}", sum_name, to_pascal_case(&v.name));
            variant_cls_names.push(vcls.clone());
            out.push_str("@dataclass(frozen=True)\n");
            out.push_str(&format!("class {}:\n", vcls));
            if v.payload.is_empty() {
                out.push_str("    pass\n\n");
            } else {
                for (i, p) in v.payload.iter().enumerate() {
                    out.push_str(&format!("    field_{}: {}\n", i + 1, py_type(p, reg)));
                }
                out.push('\n');
            }
        }
        out.push_str(&format!(
            "{} = Union[{}]\n\n",
            sum_name,
            variant_cls_names.join(", ")
        ));
    }

    let cls_name = format!("{}Exterior", to_pascal_case(&flat.name));
    out.push_str("@runtime_checkable\n");
    out.push_str(&format!("class {}(Protocol):\n", cls_name));
    out.push_str(&format!(
        "    \"\"\"Locked exterior port & state observation surface for `{}`.\"\"\"\n\n",
        flat.name
    ));

    if flat.ports.is_empty() && flat.states.is_empty() {
        out.push_str("    ...\n");
        return out;
    }

    for p in &flat.ports {
        let method = sanitize_py_ident(&p.name);
        let mut params = vec!["self".to_string()];
        for (idx, pp) in p.params.iter().enumerate() {
            let base = sanitize_py_ident(&pp.name);
            let pname = if p.params[..idx]
                .iter()
                .any(|prev| sanitize_py_ident(&prev.name) == base)
            {
                format!("{}_{}", base, idx)
            } else {
                base
            };
            params.push(format!("{}: {}", pname, py_type(&pp.ty, reg)));
        }
        let ret = match &p.return_type {
            Some(rt) => py_type(rt, reg),
            None => "None".to_string(),
        };
        out.push_str(&format!(
            "    def {}({}) -> {}:\n",
            method,
            params.join(", "),
            ret
        ));
        out.push_str(&format!(
            "        \"\"\"Port `{}` (from `{}`).\"\"\"\n",
            p.name, p.source_boundary
        ));
        out.push_str("        ...\n\n");
    }

    for s in &flat.states {
        let method = format!("observe_{}", sanitize_py_ident(&s.name));
        let args = match &s.index {
            Some(idx) => format!(
                "self, {}: {}",
                sanitize_py_ident(&idx.name),
                py_type(&idx.ty, reg)
            ),
            None => "self".to_string(),
        };
        out.push_str(&format!(
            "    def {}({}) -> {}:\n",
            method,
            args,
            py_type(&s.ty, reg)
        ));
        out.push_str(&format!(
            "        \"\"\"Boundary-visible state `{}` (from `{}`).\"\"\"\n",
            s.name, s.source_boundary
        ));
        out.push_str("        ...\n\n");
    }

    out
}
