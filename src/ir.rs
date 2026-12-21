// Copyright (c) 2026 King Abdullah University of Science and Technology (KAUST)
// SPDX-License-Identifier: Apache-2.0

use crate::ast::{MetricExpr, ObjectiveDir, TypeExpr};
use crate::compose::{
    FlatGuaranteeKind, FlatPort, FlatVar, FlattenedBoundary, LineageEntry, OverriddenObjective,
};
use crate::grounding::{
    AssumeBinding, GuaranteeBinding, LoadedGrounding, ObjectiveBinding, SuiteConfig,
};
use crate::span::Span;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledParam {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: TypeExpr,
    pub type_canonical: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledBoundaryMeta {
    pub name: String,
    pub params: Vec<CompiledParam>,
    pub source_file: String,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledAssume {
    pub id: String,
    pub source_boundary: String,
    pub instance: Option<String>,
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub raw_text: String,
    pub canonical_text: String,
    pub symbols: Vec<String>,
    pub bindings: BTreeMap<String, AssumeBinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledGuarantee {
    pub id: String,
    pub source_boundary: String,
    pub instance: Option<String>,
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub kind: FlatGuaranteeKind,
    pub time_bound: Option<String>,
    pub raw_text: String,
    pub canonical_text: String,
    pub symbols: Vec<String>,
    pub bindings: BTreeMap<String, GuaranteeBinding>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectiveKind {
    Scalar,
    WeightedSum,
    Lexicographic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledObjectiveTerm {
    pub symbol: String,
    pub weight: f64,
    pub args: Vec<String>,
    pub binding: Option<ObjectiveBinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledObjective {
    pub direction: ObjectiveDir,
    pub kind: ObjectiveKind,
    pub source_boundary: String,
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub raw_text: String,
    pub canonical_text: String,
    pub terms: Vec<CompiledObjectiveTerm>,
    pub overridden_objectives: Vec<OverriddenObjective>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledGroundingMeta {
    pub file: String,
    pub sha256: String,
    pub experiment: Option<String>,
    pub sets: BTreeMap<String, Vec<String>>,
    pub suites: BTreeMap<String, SuiteConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledBoundaryIR {
    pub schema_version: String,
    pub boundary: CompiledBoundaryMeta,
    pub canonical_contract: String,
    pub canonical_sha256: String,
    pub compose_lineage: Vec<LineageEntry>,
    pub ports: Vec<FlatPort>,
    pub state: Vec<FlatVar>,
    pub secrets: Vec<FlatVar>,
    pub assumes: Vec<CompiledAssume>,
    pub guarantees: Vec<CompiledGuarantee>,
    pub objective: Option<CompiledObjective>,
    pub grounding: Option<CompiledGroundingMeta>,
}

pub fn render_canonical_contract(flat: &FlattenedBoundary) -> String {
    let mut out = String::new();
    let params_str = if flat.params.is_empty() {
        String::new()
    } else {
        let ps: Vec<String> = flat
            .params
            .iter()
            .map(|p| format!("{}: {}", p.name, p.ty.canonical()))
            .collect();
        format!("[{}]", ps.join(", "))
    };
    out.push_str(&format!("boundary {}{} {{\n", flat.name, params_str));

    for l in &flat.lineage {
        let args = if l.args.is_empty() {
            String::new()
        } else {
            format!("[{}]", l.args.join(", "))
        };
        let suffix = match (&l.indexed_var, &l.indexed_set) {
            (Some(v), Some(s)) => format!(" for {} in {}", v, s),
            _ => String::new(),
        };
        out.push_str(&format!("  // compose {}{}{}\n", l.boundary, args, suffix));
    }

    for p in &flat.ports {
        let params: Vec<String> = p
            .params
            .iter()
            .map(|pp| format!("{}: {}", pp.name, pp.type_canonical))
            .collect();
        let ret = match &p.return_type_canonical {
            Some(r) => format!(" -> {}", r),
            None => String::new(),
        };
        out.push_str(&format!(
            "  port {}({}){}\n",
            p.name,
            params.join(", "),
            ret
        ));
    }
    for s in &flat.states {
        let idx = match &s.index {
            Some(i) => format!("[{}: {}]", i.name, i.type_canonical),
            None => String::new(),
        };
        out.push_str(&format!(
            "  state {}{}: {}\n",
            s.name, idx, s.type_canonical
        ));
    }
    for s in &flat.secrets {
        let idx = match &s.index {
            Some(i) => format!("[{}: {}]", i.name, i.type_canonical),
            None => String::new(),
        };
        out.push_str(&format!(
            "  secret {}{}: {}\n",
            s.name, idx, s.type_canonical
        ));
    }
    for a in &flat.assumes {
        out.push_str(&format!("  assume {}\n", a.canonical_text));
    }
    for g in &flat.guarantees {
        out.push_str(&format!("  guarantee {}\n", g.canonical_text));
    }
    if let Some(obj) = &flat.objective {
        out.push_str(&format!("  objective {}\n", obj.canonical_text));
    }
    out.push_str("}\n");
    out
}

pub fn build_compiled_ir(
    flat: &FlattenedBoundary,
    grounding: Option<&LoadedGrounding>,
) -> CompiledBoundaryIR {
    let canonical_contract = render_canonical_contract(flat);
    let mut hasher = Sha256::new();
    hasher.update(canonical_contract.as_bytes());
    let canonical_sha256 = format!("{:x}", hasher.finalize());

    let assumes = flat
        .assumes
        .iter()
        .map(|a| {
            let mut bindings = BTreeMap::new();
            if let Some(g) = grounding {
                for sym in &a.symbols {
                    if let Some(b) = g.data.assumes.get(sym) {
                        bindings.insert(sym.clone(), b.clone());
                    }
                }
            }
            CompiledAssume {
                id: a.id.clone(),
                source_boundary: a.source_boundary.clone(),
                instance: a.instance.clone(),
                file: a.span.file.clone(),
                line: a.span.line,
                col: a.span.col,
                raw_text: a.raw_text.clone(),
                canonical_text: a.canonical_text.clone(),
                symbols: a.symbols.clone(),
                bindings,
            }
        })
        .collect();

    let guarantees = flat
        .guarantees
        .iter()
        .map(|g| {
            let mut bindings = BTreeMap::new();
            if let Some(gf) = grounding {
                for sym in &g.symbols {
                    if let Some(b) = gf.data.guarantees.get(sym) {
                        bindings.insert(sym.clone(), b.clone());
                    }
                }
            }
            CompiledGuarantee {
                id: g.id.clone(),
                source_boundary: g.source_boundary.clone(),
                instance: g.instance.clone(),
                file: g.span.file.clone(),
                line: g.span.line,
                col: g.span.col,
                kind: g.kind,
                time_bound: g.time_bound.clone(),
                raw_text: g.raw_text.clone(),
                canonical_text: g.canonical_text.clone(),
                symbols: g.symbols.clone(),
                bindings,
            }
        })
        .collect();

    let objective = flat.objective.as_ref().map(|obj| {
        let (kind, terms) = flatten_metric_terms(&obj.metric, grounding);
        CompiledObjective {
            direction: obj.dir,
            kind,
            source_boundary: obj.source_boundary.clone(),
            file: obj.span.file.clone(),
            line: obj.span.line,
            col: obj.span.col,
            raw_text: obj.raw_text.clone(),
            canonical_text: obj.canonical_text.clone(),
            terms,
            overridden_objectives: obj.overridden_objectives.clone(),
        }
    });

    let grounding_meta = grounding.map(|g| CompiledGroundingMeta {
        file: g.path.clone(),
        sha256: g.sha256.clone(),
        experiment: g.data.meta.experiment.clone(),
        sets: g.data.sets.clone(),
        suites: g.data.suites.clone(),
    });

    CompiledBoundaryIR {
        schema_version: "2.0".to_string(),
        boundary: CompiledBoundaryMeta {
            name: flat.name.clone(),
            params: flat
                .params
                .iter()
                .map(|p| CompiledParam {
                    name: p.name.clone(),
                    ty: p.ty.clone(),
                    type_canonical: p.ty.canonical(),
                })
                .collect(),
            source_file: flat.source_file.clone(),
            span: flat.span.clone(),
        },
        canonical_contract,
        canonical_sha256,
        compose_lineage: flat.lineage.clone(),
        ports: flat.ports.clone(),
        state: flat.states.clone(),
        secrets: flat.secrets.clone(),
        assumes,
        guarantees,
        objective,
        grounding: grounding_meta,
    }
}

fn flatten_metric_terms(
    metric: &MetricExpr,
    grounding: Option<&LoadedGrounding>,
) -> (ObjectiveKind, Vec<CompiledObjectiveTerm>) {
    match metric {
        MetricExpr::Symbol { name, args } => {
            let binding = grounding.and_then(|g| g.data.objectives.get(name).cloned());
            (
                ObjectiveKind::Scalar,
                vec![CompiledObjectiveTerm {
                    symbol: name.clone(),
                    weight: 1.0,
                    args: args.iter().map(|a| a.canonical()).collect(),
                    binding,
                }],
            )
        }
        MetricExpr::WeightedSum(items) => {
            let mut terms = Vec::new();
            for (w, m) in items {
                match m {
                    MetricExpr::Symbol { name, args } => {
                        let binding = grounding.and_then(|g| g.data.objectives.get(name).cloned());
                        terms.push(CompiledObjectiveTerm {
                            symbol: name.clone(),
                            weight: *w,
                            args: args.iter().map(|a| a.canonical()).collect(),
                            binding,
                        });
                    }
                    other => {
                        let (_, sub_terms) = flatten_metric_terms(other, grounding);
                        for mut st in sub_terms {
                            st.weight *= *w;
                            terms.push(st);
                        }
                    }
                }
            }
            (ObjectiveKind::WeightedSum, terms)
        }
        MetricExpr::Tuple(items) => {
            let mut terms = Vec::new();
            for item in items {
                let (_, sub_terms) = flatten_metric_terms(item, grounding);
                terms.extend(sub_terms);
            }
            (ObjectiveKind::Lexicographic, terms)
        }
    }
}
