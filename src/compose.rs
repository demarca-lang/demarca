// Copyright (c) 2026 King Abdullah University of Science and Technology (KAUST)
// SPDX-License-Identifier: Apache-2.0

use crate::ast::*;
use crate::grounding::LoadedGrounding;
use crate::parser::parse_str;
use crate::solver::{find_mus, is_satisfiable};
use crate::span::{Diagnostic, Span};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LineageEntry {
    pub boundary: String,
    pub args: Vec<String>,
    pub source_file: String,
    pub span: Span,
    pub indexed_var: Option<String>,
    pub indexed_set: Option<String>,
    pub expanded_elements: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlatPortParam {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: TypeExpr,
    pub type_canonical: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlatPort {
    pub name: String,
    pub params: Vec<FlatPortParam>,
    pub return_type: Option<TypeExpr>,
    pub return_type_canonical: Option<String>,
    pub source_boundary: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlatIndex {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: TypeExpr,
    pub type_canonical: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlatVar {
    pub name: String,
    pub index: Option<FlatIndex>,
    #[serde(rename = "type")]
    pub ty: TypeExpr,
    pub type_canonical: String,
    pub source_boundary: String,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlatAssume {
    pub id: String,
    pub source_boundary: String,
    pub instance: Option<String>,
    pub expr: Expr,
    pub raw_text: String,
    pub canonical_text: String,
    pub symbols: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlatGuaranteeKind {
    Safety,
    Liveness,
    Noninterference,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlatGuarantee {
    pub id: String,
    pub source_boundary: String,
    pub instance: Option<String>,
    pub kind: FlatGuaranteeKind,
    pub time_bound: Option<String>,
    pub decl_kind: GuaranteeKind,
    pub raw_text: String,
    pub canonical_text: String,
    pub symbols: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlatObjective {
    pub dir: ObjectiveDir,
    pub metric: MetricExpr,
    pub source_boundary: String,
    pub raw_text: String,
    pub canonical_text: String,
    pub symbols: Vec<String>,
    pub span: Span,
    pub overridden_objectives: Vec<OverriddenObjective>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverriddenObjective {
    pub source_boundary: String,
    pub canonical_text: String,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FlattenedBoundary {
    pub name: String,
    pub params: Vec<ParamDecl>,
    pub source_file: String,
    pub span: Span,
    pub lineage: Vec<LineageEntry>,
    pub ports: Vec<FlatPort>,
    pub states: Vec<FlatVar>,
    pub secrets: Vec<FlatVar>,
    pub assumes: Vec<FlatAssume>,
    pub guarantees: Vec<FlatGuarantee>,
    pub objective: Option<FlatObjective>,
}

/// Loads `entry_file` plus all sibling `.dmc` files in `entry_file`'s directory and `include_dirs`.
pub fn load_boundary_universe(
    entry_file: &Path,
    include_dirs: &[PathBuf],
) -> Result<(BTreeMap<String, BoundaryDecl>, String), Diagnostic> {
    let entry_abs = entry_file.to_path_buf();
    let entry_str = entry_abs.display().to_string();
    let entry_src = std::fs::read_to_string(&entry_abs).map_err(|e| {
        Diagnostic::error(
            "E_IO",
            format!("failed to read `{}`: {}", entry_str, e),
            Span::point(&entry_str, 1, 1),
        )
    })?;
    let entry_prog = parse_str(&entry_str, &entry_src)?;
    let default_target = entry_prog
        .boundaries
        .last()
        .map(|b| b.name.clone())
        .unwrap_or_default();

    let mut universe: BTreeMap<String, BoundaryDecl> = BTreeMap::new();
    for b in entry_prog.boundaries {
        if let Some(prev) = universe.get(&b.name) {
            return Err(Diagnostic::error(
                "E_DUPLICATE_BOUNDARY",
                format!("duplicate boundary declaration `{}`", b.name),
                b.span.clone(),
            )
            .with_note(prev.span.clone(), "previous declaration here"));
        }
        universe.insert(b.name.clone(), b);
    }

    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Some(parent) = entry_abs.parent() {
        if !parent.as_os_str().is_empty() {
            search_dirs.push(parent.to_path_buf());
        }
    }
    search_dirs.extend(include_dirs.iter().cloned());

    let entry_canon = std::fs::canonicalize(&entry_abs).unwrap_or(entry_abs);
    let mut visited_files: HashSet<PathBuf> = HashSet::new();
    visited_files.insert(entry_canon);

    for dir in search_dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("dmc"))
            .collect();
        paths.sort();
        for p in paths {
            let canon = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
            if !visited_files.insert(canon) {
                continue;
            }
            let Ok(src) = std::fs::read_to_string(&p) else {
                continue;
            };
            let p_str = p.display().to_string();
            if let Ok(prog) = parse_str(&p_str, &src) {
                for b in prog.boundaries {
                    universe.entry(b.name.clone()).or_insert(b);
                }
            }
        }
    }

    Ok((universe, default_target))
}

pub fn check_and_flatten_from_str(
    file: &str,
    src: &str,
    target: Option<&str>,
    grounding: Option<&LoadedGrounding>,
) -> Result<FlattenedBoundary, Vec<Diagnostic>> {
    let prog = parse_str(file, src).map_err(|d| vec![d])?;
    let default_target = prog.boundaries.last().unwrap().name.clone();
    let mut universe: BTreeMap<String, BoundaryDecl> = BTreeMap::new();
    for b in prog.boundaries {
        if let Some(prev) = universe.get(&b.name) {
            return Err(vec![Diagnostic::error(
                "E_DUPLICATE_BOUNDARY",
                format!("duplicate boundary declaration `{}`", b.name),
                b.span.clone(),
            )
            .with_note(prev.span.clone(), "previous declaration here")]);
        }
        universe.insert(b.name.clone(), b);
    }
    let target_name = target.unwrap_or(&default_target);
    check_and_flatten(&universe, target_name, grounding)
}

pub fn check_and_flatten(
    universe: &BTreeMap<String, BoundaryDecl>,
    target_name: &str,
    grounding: Option<&LoadedGrounding>,
) -> Result<FlattenedBoundary, Vec<Diagnostic>> {
    let Some(root) = universe.get(target_name) else {
        return Err(vec![Diagnostic::error(
            "E_UNKNOWN_TARGET",
            format!("boundary `{}` not found", target_name),
            Span::synthetic(),
        )]);
    };

    let mut diags: Vec<Diagnostic> = Vec::new();

    // 1. Cycle detection over compose graph
    let mut stack: Vec<(String, Span)> = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();
    detect_cycles(target_name, universe, &mut stack, &mut visited, &mut diags);
    if !diags.is_empty() {
        return Err(diags);
    }

    // 2. Recursive flattening with full type-checked port/state/secret/objective resolution
    let mut ports_map: BTreeMap<String, FlatPort> = BTreeMap::new();
    let mut states_map: BTreeMap<String, FlatVar> = BTreeMap::new();
    let mut secrets_map: BTreeMap<String, FlatVar> = BTreeMap::new();
    let mut assumes: Vec<FlatAssume> = Vec::new();
    let mut guarantees: Vec<FlatGuarantee> = Vec::new();
    let mut lineage: Vec<LineageEntry> = Vec::new();

    let objective = flatten_rec(
        root,
        None,
        None,
        universe,
        grounding,
        &mut ports_map,
        &mut states_map,
        &mut secrets_map,
        &mut assumes,
        &mut guarantees,
        &mut lineage,
        &mut diags,
    );

    if !diags.is_empty() {
        return Err(diags);
    }

    // Collect declared identifiers for symbol classification and noninterference checks
    let mut declared_params: BTreeSet<String> = BTreeSet::new();
    for p in &root.params {
        declared_params.insert(p.name.clone());
    }
    for entry in &lineage {
        if let Some(b) = universe.get(&entry.boundary) {
            for p in &b.params {
                declared_params.insert(p.name.clone());
            }
        }
    }
    let declared_ports: BTreeSet<String> = ports_map.keys().cloned().collect();
    let declared_states: BTreeSet<String> = states_map.keys().cloned().collect();
    let declared_secrets: BTreeSet<String> = secrets_map.keys().cloned().collect();

    // 3. Extract referenced symbols & check noninterference declarations
    for a in &mut assumes {
        let mut syms = Vec::new();
        collect_pred_symbols(
            &a.expr,
            &declared_ports,
            &declared_states,
            &declared_secrets,
            &declared_params,
            &BTreeSet::new(),
            &mut syms,
        );
        a.symbols = syms;
    }

    for g in &mut guarantees {
        match &g.decl_kind {
            GuaranteeKind::Always(expr) => {
                let mut syms = Vec::new();
                collect_pred_symbols(
                    expr,
                    &declared_ports,
                    &declared_states,
                    &declared_secrets,
                    &declared_params,
                    &BTreeSet::new(),
                    &mut syms,
                );
                g.symbols = syms;
            }
            GuaranteeKind::Noninterference { secret, view } => {
                match secret.root_ident() {
                    Some(root_name) if declared_secrets.contains(root_name) => {}
                    Some(root_name) if declared_states.contains(root_name) => {
                        diags.push(Diagnostic::error(
                            "E_NONINTERFERENCE_SECRET",
                            format!(
                                "noninterference secret `{}` is declared as public `state`, not `secret`",
                                root_name
                            ),
                            g.span.clone(),
                        ));
                    }
                    other => {
                        diags.push(Diagnostic::error(
                            "E_NONINTERFERENCE_SECRET",
                            format!(
                                "noninterference secret `{}` is not declared as a `secret` variable",
                                other.unwrap_or("<expr>")
                            ),
                            g.span.clone(),
                        ));
                    }
                }
                validate_noninterference_view(
                    view,
                    &declared_ports,
                    &declared_states,
                    &declared_params,
                    &g.span,
                    &mut diags,
                );
                g.symbols = vec!["noninterference".to_string()];
            }
        }
    }

    // 4. Grounding completeness and kind check (when --grounding is provided)
    if let Some(gfile) = grounding {
        check_grounding(&assumes, &guarantees, objective.as_ref(), gfile, &mut diags);
    }

    if !diags.is_empty() {
        return Err(diags);
    }

    // 5. Decidable logical & arithmetic contradiction checks (Appendix A.3)
    check_contradictions(&assumes, &guarantees, &mut diags);

    if !diags.is_empty() {
        return Err(diags);
    }

    Ok(FlattenedBoundary {
        name: root.name.clone(),
        params: root.params.clone(),
        source_file: root.span.file.clone(),
        span: root.span.clone(),
        lineage,
        ports: ports_map.into_values().collect(),
        states: states_map.into_values().collect(),
        secrets: secrets_map.into_values().collect(),
        assumes,
        guarantees,
        objective,
    })
}

fn detect_cycles(
    name: &str,
    universe: &BTreeMap<String, BoundaryDecl>,
    stack: &mut Vec<(String, Span)>,
    visited: &mut HashSet<String>,
    diags: &mut Vec<Diagnostic>,
) {
    if visited.contains(name) {
        return;
    }
    let Some(decl) = universe.get(name) else {
        return;
    };
    stack.push((name.to_string(), decl.span.clone()));

    for item in &decl.items {
        if let BoundaryItem::Compose(c) = item {
            if let Some(pos) = stack.iter().position(|(n, _)| n == &c.target) {
                let mut cycle_names: Vec<&str> =
                    stack[pos..].iter().map(|(n, _)| n.as_str()).collect();
                cycle_names.push(&c.target);
                diags.push(Diagnostic::error(
                    "E_CYCLIC_COMPOSE",
                    format!(
                        "cyclic `compose` dependency detected: {}",
                        cycle_names.join(" -> ")
                    ),
                    c.span.clone(),
                ));
                continue;
            }
            if !universe.contains_key(&c.target) {
                diags.push(Diagnostic::error(
                    "E_UNKNOWN_COMPOSE",
                    format!(
                        "composed boundary `{}` not found in source or include paths",
                        c.target
                    ),
                    c.span.clone(),
                ));
                continue;
            }
            detect_cycles(&c.target, universe, stack, visited, diags);
        }
    }

    stack.pop();
    visited.insert(name.to_string());
}

fn resolve_index_decl(
    idx: &IndexDecl,
    param_types: &BTreeMap<String, TypeExpr>,
    owner_kind: &str,
    owner_name: &str,
    boundary_name: &str,
    diags: &mut Vec<Diagnostic>,
) -> Option<FlatIndex> {
    if let Some(ty) = &idx.ty {
        return Some(FlatIndex {
            name: idx.name.clone(),
            ty: ty.clone(),
            type_canonical: ty.canonical(),
        });
    }
    if let Some(ty) = param_types.get(&idx.name) {
        return Some(FlatIndex {
            name: idx.name.clone(),
            ty: ty.clone(),
            type_canonical: ty.canonical(),
        });
    }
    diags.push(Diagnostic::error(
        "E_UNDECLARED_INDEX_TYPE",
        format!(
            "{} `{}[{}]` in `{}` references untyped index `{}` which is not a typed boundary parameter; write `{}[{}: IdxType]: ...` or declare `{}: IdxType` in `{}`",
            owner_kind, owner_name, idx.name, boundary_name, idx.name, owner_name, idx.name, idx.name, boundary_name
        ),
        idx.span.clone(),
    ));
    None
}

#[allow(clippy::too_many_arguments)]
fn flatten_rec(
    decl: &BoundaryDecl,
    instance_tag: Option<&str>,
    subst: Option<(&str, &str)>,
    universe: &BTreeMap<String, BoundaryDecl>,
    grounding: Option<&LoadedGrounding>,
    ports_map: &mut BTreeMap<String, FlatPort>,
    states_map: &mut BTreeMap<String, FlatVar>,
    secrets_map: &mut BTreeMap<String, FlatVar>,
    assumes: &mut Vec<FlatAssume>,
    guarantees: &mut Vec<FlatGuarantee>,
    lineage: &mut Vec<LineageEntry>,
    diags: &mut Vec<Diagnostic>,
) -> Option<FlatObjective> {
    let mut sub_objectives: Vec<FlatObjective> = Vec::new();
    let param_types: BTreeMap<String, TypeExpr> = decl
        .params
        .iter()
        .map(|p| (p.name.clone(), p.ty.clone()))
        .collect();

    // First process `compose` clauses
    for item in &decl.items {
        if let BoundaryItem::Compose(c) = item {
            let Some(sub) = universe.get(&c.target) else {
                continue;
            };
            // Validate compose argument count when concrete arguments are supplied
            if !c.args.is_empty() && c.args.len() != sub.params.len() {
                diags.push(
                    Diagnostic::error(
                        "E_COMPOSE_ARITY",
                        format!(
                            "`compose {}[...]` passes {} argument(s), but `{}` declares {} boundary parameter(s)",
                            c.target,
                            c.args.len(),
                            sub.name,
                            sub.params.len()
                        ),
                        c.span.clone(),
                    )
                    .with_note(
                        sub.span.clone(),
                        format!("`{}` declared here", sub.name),
                    ),
                );
                continue;
            }

            let expanded_elems = c
                .for_set
                .as_ref()
                .and_then(|set_name| grounding.and_then(|g| g.data.sets.get(set_name).cloned()));
            lineage.push(LineageEntry {
                boundary: c.target.clone(),
                args: c.args.iter().map(|a| a.canonical()).collect(),
                source_file: sub.span.file.clone(),
                span: c.span.clone(),
                indexed_var: c.for_var.clone(),
                indexed_set: c.for_set.clone(),
                expanded_elements: expanded_elems.clone(),
            });

            if let (Some(var), Some(elems)) = (&c.for_var, &expanded_elems) {
                for elem in elems {
                    let tag = format!("{}[{}={}]", c.target, var, elem);
                    if let Some(sub_obj) = flatten_rec(
                        sub,
                        Some(&tag),
                        Some((var.as_str(), elem.as_str())),
                        universe,
                        grounding,
                        ports_map,
                        states_map,
                        secrets_map,
                        assumes,
                        guarantees,
                        lineage,
                        diags,
                    ) {
                        sub_objectives.push(sub_obj);
                    }
                }
            } else {
                let tag = match (&c.for_var, &c.for_set) {
                    (Some(v), Some(s)) => Some(format!("{}[for {} in {}]", c.target, v, s)),
                    _ => instance_tag.map(|s| s.to_string()),
                };
                if let Some(sub_obj) = flatten_rec(
                    sub,
                    tag.as_deref(),
                    subst,
                    universe,
                    grounding,
                    ports_map,
                    states_map,
                    secrets_map,
                    assumes,
                    guarantees,
                    lineage,
                    diags,
                ) {
                    sub_objectives.push(sub_obj);
                }
            }
        }
    }

    let mut local_objective: Option<FlatObjective> = None;

    for item in &decl.items {
        match item {
            BoundaryItem::Compose(_) => {}
            BoundaryItem::Port(p) => {
                let new_params: Vec<FlatPortParam> = p
                    .params
                    .iter()
                    .map(|pp| FlatPortParam {
                        name: pp.name.clone(),
                        ty: pp.ty.clone(),
                        type_canonical: pp.ty.canonical(),
                    })
                    .collect();
                let new_ret_canon = p.return_type.as_ref().map(|t| t.canonical());

                if let Some(existing) = ports_map.get(&p.name) {
                    let arity_clash = existing.params.len() != new_params.len();
                    let ret_presence_clash =
                        existing.return_type.is_some() != p.return_type.is_some();
                    if arity_clash || ret_presence_clash {
                        diags.push(
                            Diagnostic::error(
                                "E_PORT_CLASH",
                                format!(
                                    "port `{}` signature clash between `{}` ({} args, ret={:?}) and `{}` ({} args, ret={:?})",
                                    p.name,
                                    existing.source_boundary,
                                    existing.params.len(),
                                    existing.return_type_canonical,
                                    decl.name,
                                    new_params.len(),
                                    new_ret_canon
                                ),
                                p.span.clone(),
                            )
                            .with_note(
                                existing.span.clone(),
                                format!(
                                    "previous declaration in `{}` here",
                                    existing.source_boundary
                                ),
                            ),
                        );
                    } else {
                        // Same arity and return presence: verify full normalized parameter & return type equality
                        let param_type_mismatch = existing
                            .params
                            .iter()
                            .zip(new_params.iter())
                            .enumerate()
                            .find(|(_, (a, b))| a.ty != b.ty);
                        let ret_type_mismatch = existing.return_type != p.return_type;
                        if let Some((idx, (a, b))) = param_type_mismatch {
                            diags.push(
                                Diagnostic::error(
                                    "E_PORT_TYPE_CLASH",
                                    format!(
                                        "port `{}` parameter #{} type mismatch between `{}` (`{}: {}`) and `{}` (`{}: {}`)",
                                        p.name,
                                        idx + 1,
                                        existing.source_boundary,
                                        a.name,
                                        a.type_canonical,
                                        decl.name,
                                        b.name,
                                        b.type_canonical
                                    ),
                                    p.span.clone(),
                                )
                                .with_note(
                                    existing.span.clone(),
                                    format!(
                                        "previous declaration in `{}` here",
                                        existing.source_boundary
                                    ),
                                ),
                            );
                        } else if ret_type_mismatch {
                            diags.push(
                                Diagnostic::error(
                                    "E_PORT_TYPE_CLASH",
                                    format!(
                                        "port `{}` return type mismatch between `{}` (`{}`) and `{}` (`{}`)",
                                        p.name,
                                        existing.source_boundary,
                                        existing.return_type_canonical.as_deref().unwrap_or("Unit"),
                                        decl.name,
                                        new_ret_canon.as_deref().unwrap_or("Unit")
                                    ),
                                    p.span.clone(),
                                )
                                .with_note(
                                    existing.span.clone(),
                                    format!(
                                        "previous declaration in `{}` here",
                                        existing.source_boundary
                                    ),
                                ),
                            );
                        }
                    }
                } else {
                    ports_map.insert(
                        p.name.clone(),
                        FlatPort {
                            name: p.name.clone(),
                            params: new_params,
                            return_type: p.return_type.clone(),
                            return_type_canonical: new_ret_canon,
                            source_boundary: decl.name.clone(),
                            span: p.span.clone(),
                        },
                    );
                }
            }
            BoundaryItem::State(s) => {
                if let Some(sec) = secrets_map.get(&s.name) {
                    diags.push(
                        Diagnostic::error(
                            "E_SECRET_STATE_CLASH",
                            format!(
                                "confidentiality scope clash: `{}` declared as public `state` in `{}` but `secret` in `{}`",
                                s.name, decl.name, sec.source_boundary
                            ),
                            s.span.clone(),
                        )
                        .with_note(
                            sec.span.clone(),
                            format!(
                                "`secret {}` declared in `{}` here",
                                sec.name, sec.source_boundary
                            ),
                        ),
                    );
                    continue;
                }
                let flat_idx = match &s.index {
                    Some(idx) => {
                        match resolve_index_decl(
                            idx,
                            &param_types,
                            "state",
                            &s.name,
                            &decl.name,
                            diags,
                        ) {
                            Some(fi) => Some(fi),
                            None => continue,
                        }
                    }
                    None => None,
                };
                if let Some(existing) = states_map.get(&s.name) {
                    if existing.index.is_some() != flat_idx.is_some() {
                        diags.push(
                            Diagnostic::error(
                                "E_STATE_CLASH",
                                format!(
                                    "state `{}` indexing clash between `{}` and `{}`",
                                    s.name, existing.source_boundary, decl.name
                                ),
                                s.span.clone(),
                            )
                            .with_note(existing.span.clone(), "previous declaration here"),
                        );
                    } else if existing.ty != s.ty
                        || existing.index.as_ref().map(|i| &i.ty)
                            != flat_idx.as_ref().map(|i| &i.ty)
                    {
                        diags.push(
                            Diagnostic::error(
                                "E_STATE_TYPE_CLASH",
                                format!(
                                    "state `{}` type mismatch between `{}` (`{}`) and `{}` (`{}`)",
                                    s.name,
                                    existing.source_boundary,
                                    format_var_sig(existing.index.as_ref(), &existing.ty),
                                    decl.name,
                                    format_var_sig(flat_idx.as_ref(), &s.ty)
                                ),
                                s.span.clone(),
                            )
                            .with_note(existing.span.clone(), "previous declaration here"),
                        );
                    }
                } else {
                    states_map.insert(
                        s.name.clone(),
                        FlatVar {
                            name: s.name.clone(),
                            index: flat_idx,
                            ty: s.ty.clone(),
                            type_canonical: s.ty.canonical(),
                            source_boundary: decl.name.clone(),
                            span: s.span.clone(),
                        },
                    );
                }
            }
            BoundaryItem::Secret(sec) => {
                if let Some(st) = states_map.get(&sec.name) {
                    diags.push(
                        Diagnostic::error(
                            "E_SECRET_STATE_CLASH",
                            format!(
                                "confidentiality scope clash: `{}` declared as `secret` in `{}` but public `state` in `{}`",
                                sec.name, decl.name, st.source_boundary
                            ),
                            sec.span.clone(),
                        )
                        .with_note(
                            st.span.clone(),
                            format!(
                                "public `state {}` declared in `{}` here",
                                st.name, st.source_boundary
                            ),
                        ),
                    );
                    continue;
                }
                let Some(flat_idx) = resolve_index_decl(
                    &sec.index,
                    &param_types,
                    "secret",
                    &sec.name,
                    &decl.name,
                    diags,
                ) else {
                    continue;
                };
                if let Some(existing) = secrets_map.get(&sec.name) {
                    let idx_ty_clash = existing.index.as_ref().map(|i| &i.ty) != Some(&flat_idx.ty);
                    if existing.ty != sec.ty || idx_ty_clash {
                        diags.push(
                            Diagnostic::error(
                                "E_SECRET_TYPE_CLASH",
                                format!(
                                    "secret `{}` type mismatch between `{}` (`{}`) and `{}` (`{}`)",
                                    sec.name,
                                    existing.source_boundary,
                                    format_var_sig(existing.index.as_ref(), &existing.ty),
                                    decl.name,
                                    format_var_sig(Some(&flat_idx), &sec.ty)
                                ),
                                sec.span.clone(),
                            )
                            .with_note(existing.span.clone(), "previous declaration here"),
                        );
                    }
                } else {
                    secrets_map.insert(
                        sec.name.clone(),
                        FlatVar {
                            name: sec.name.clone(),
                            index: Some(flat_idx),
                            ty: sec.ty.clone(),
                            type_canonical: sec.ty.canonical(),
                            source_boundary: decl.name.clone(),
                            span: sec.span.clone(),
                        },
                    );
                }
            }
            BoundaryItem::Assume(a) => {
                let expr = match subst {
                    Some((from, to)) => a.expr.substitute_ident(from, to),
                    None => a.expr.clone(),
                };
                let canon = expr.canonical();
                let id = format!("A{}", assumes.len() + 1);
                assumes.push(FlatAssume {
                    id,
                    source_boundary: decl.name.clone(),
                    instance: instance_tag.map(|s| s.to_string()),
                    expr,
                    raw_text: a.raw_text.clone(),
                    canonical_text: canon,
                    symbols: Vec::new(),
                    span: a.span.clone(),
                });
            }
            BoundaryItem::Guarantee(g) => {
                let (kind, time_bound, decl_kind, canon) = match &g.kind {
                    GuaranteeKind::Always(expr) => {
                        let e = match subst {
                            Some((from, to)) => expr.substitute_ident(from, to),
                            None => expr.clone(),
                        };
                        let tb = e.contains_eventually();
                        let k = if tb.is_some() {
                            FlatGuaranteeKind::Liveness
                        } else {
                            FlatGuaranteeKind::Safety
                        };
                        let c = format!("always {}", e.canonical());
                        (k, tb, GuaranteeKind::Always(e), c)
                    }
                    GuaranteeKind::Noninterference { secret, view } => {
                        let s = match subst {
                            Some((from, to)) => secret.substitute_ident(from, to),
                            None => secret.clone(),
                        };
                        let v = match subst {
                            Some((from, to)) => view.substitute_ident(from, to),
                            None => view.clone(),
                        };
                        let c = format!(
                            "always noninterference({}, {})",
                            s.canonical(),
                            v.canonical()
                        );
                        (
                            FlatGuaranteeKind::Noninterference,
                            None,
                            GuaranteeKind::Noninterference { secret: s, view: v },
                            c,
                        )
                    }
                };
                let id = format!("G{}", guarantees.len() + 1);
                guarantees.push(FlatGuarantee {
                    id,
                    source_boundary: decl.name.clone(),
                    instance: instance_tag.map(|s| s.to_string()),
                    kind,
                    time_bound,
                    decl_kind,
                    raw_text: g.raw_text.clone(),
                    canonical_text: canon,
                    symbols: Vec::new(),
                    span: g.span.clone(),
                });
            }
            BoundaryItem::Objective(o) => {
                let mut syms = Vec::new();
                o.metric.collect_metric_symbols(&mut syms);
                let canon = format!("{} {}", o.dir, o.metric.canonical());
                if let Some(prev) = &local_objective {
                    diags.push(
                        Diagnostic::error(
                            "E_MULTIPLE_OBJECTIVES",
                            format!(
                                "boundary `{}` declares multiple `objective` clauses; combine into a weighted sum or tuple",
                                decl.name
                            ),
                            o.span.clone(),
                        )
                        .with_note(prev.span.clone(), "previous objective declared here"),
                    );
                } else {
                    local_objective = Some(FlatObjective {
                        dir: o.dir,
                        metric: o.metric.clone(),
                        source_boundary: decl.name.clone(),
                        raw_text: o.raw_text.clone(),
                        canonical_text: canon,
                        symbols: syms,
                        span: o.span.clone(),
                        overridden_objectives: Vec::new(),
                    });
                }
            }
        }
    }

    // Objective resolution (Appendix A.3)
    if let Some(mut loc) = local_objective {
        let mut seen = BTreeSet::new();
        for so in sub_objectives {
            let key = (so.source_boundary.clone(), so.canonical_text.clone());
            if seen.insert(key) {
                loc.overridden_objectives.push(OverriddenObjective {
                    source_boundary: so.source_boundary,
                    canonical_text: so.canonical_text,
                    span: so.span,
                });
            }
        }
        Some(loc)
    } else if sub_objectives.is_empty() {
        None
    } else {
        let first = &sub_objectives[0];
        let mut conflict: Option<&FlatObjective> = None;
        for other in &sub_objectives[1..] {
            if other.canonical_text != first.canonical_text {
                conflict = Some(other);
                break;
            }
        }
        if let Some(other) = conflict {
            diags.push(
                Diagnostic::error(
                    "E_AMBIGUOUS_OBJECTIVE",
                    format!(
                        "ambiguous inherited `objective` in `{}`: `{}` declares `{}` while `{}` declares `{}`; declare an explicit composite `objective` in `{}`",
                        decl.name,
                        first.source_boundary,
                        first.canonical_text,
                        other.source_boundary,
                        other.canonical_text,
                        decl.name
                    ),
                    decl.span.clone(),
                )
                .with_note(
                    first.span.clone(),
                    format!("first objective from `{}`", first.source_boundary),
                )
                .with_note(
                    other.span.clone(),
                    format!("conflicting objective from `{}`", other.source_boundary),
                ),
            );
            None
        } else {
            Some(first.clone())
        }
    }
}

fn format_var_sig(idx: Option<&FlatIndex>, ty: &TypeExpr) -> String {
    match idx {
        Some(i) => format!("[{}: {}]: {}", i.name, i.type_canonical, ty.canonical()),
        None => ty.canonical(),
    }
}

fn validate_noninterference_view(
    view: &Expr,
    ports: &BTreeSet<String>,
    states: &BTreeSet<String>,
    params: &BTreeSet<String>,
    span: &Span,
    diags: &mut Vec<Diagnostic>,
) {
    let target_expr = match view {
        Expr::Call { name, args } if name == "view" && !args.is_empty() => &args[0],
        other => other,
    };
    let root = target_expr.root_ident();
    match root {
        Some(name) if ports.contains(name) || states.contains(name) || params.contains(name) => {}
        other => {
            diags.push(Diagnostic::error(
                "E_NONINTERFERENCE_VIEW",
                format!(
                    "noninterference view target `{}` does not reference a declared `port`, `state`, or boundary parameter",
                    other.unwrap_or("<expr>")
                ),
                span.clone(),
            ));
        }
    }
}

fn push_domain_sym(
    name: &str,
    ports: &BTreeSet<String>,
    states: &BTreeSet<String>,
    secrets: &BTreeSet<String>,
    params: &BTreeSet<String>,
    bound_vars: &BTreeSet<String>,
    out: &mut Vec<String>,
) {
    if !ports.contains(name)
        && !states.contains(name)
        && !secrets.contains(name)
        && !params.contains(name)
        && !bound_vars.contains(name)
        && !out.iter().any(|s| s == name)
    {
        out.push(name.to_string());
    }
}

fn collect_pred_symbols(
    expr: &Expr,
    ports: &BTreeSet<String>,
    states: &BTreeSet<String>,
    secrets: &BTreeSet<String>,
    params: &BTreeSet<String>,
    bound_vars: &BTreeSet<String>,
    out: &mut Vec<String>,
) {
    match expr {
        Expr::Ident(name) => push_domain_sym(name, ports, states, secrets, params, bound_vars, out),
        Expr::Call { name, .. } => {
            push_domain_sym(name, ports, states, secrets, params, bound_vars, out);
        }
        Expr::Unary {
            op: UnaryOp::Not,
            expr,
        } => collect_pred_symbols(expr, ports, states, secrets, params, bound_vars, out),
        Expr::Eventually { expr, .. } => {
            collect_pred_symbols(expr, ports, states, secrets, params, bound_vars, out)
        }
        Expr::Binary { op, lhs, rhs } => {
            if matches!(op, BinOp::And | BinOp::Or | BinOp::Implies | BinOp::Iff) {
                collect_pred_symbols(lhs, ports, states, secrets, params, bound_vars, out);
                collect_pred_symbols(rhs, ports, states, secrets, params, bound_vars, out);
            } else if op.is_comparison() {
                collect_term_func_symbols(lhs, ports, states, secrets, params, bound_vars, out);
                collect_term_func_symbols(rhs, ports, states, secrets, params, bound_vars, out);
                if let (Expr::Ident(name), Expr::Number(_, _)) = (lhs.as_ref(), rhs.as_ref()) {
                    push_domain_sym(name, ports, states, secrets, params, bound_vars, out);
                }
            }
        }
        Expr::Quantifier {
            vars, domain, body, ..
        } => {
            if let Some(dom) = domain {
                collect_term_func_symbols(dom, ports, states, secrets, params, bound_vars, out);
            }
            let mut inner_bound = bound_vars.clone();
            for v in vars {
                inner_bound.insert(v.clone());
            }
            collect_pred_symbols(body, ports, states, secrets, params, &inner_bound, out);
        }
        _ => {}
    }
}

fn collect_term_func_symbols(
    expr: &Expr,
    ports: &BTreeSet<String>,
    states: &BTreeSet<String>,
    secrets: &BTreeSet<String>,
    params: &BTreeSet<String>,
    bound_vars: &BTreeSet<String>,
    out: &mut Vec<String>,
) {
    match expr {
        Expr::Call { name, args } => {
            if !ports.contains(name)
                && !states.contains(name)
                && !secrets.contains(name)
                && !params.contains(name)
                && !bound_vars.contains(name)
                && !out.iter().any(|s| s == name)
            {
                out.push(name.clone());
            }
            for a in args {
                collect_term_func_symbols(a, ports, states, secrets, params, bound_vars, out);
            }
        }
        Expr::Index { base, index } => {
            collect_term_func_symbols(base, ports, states, secrets, params, bound_vars, out);
            collect_term_func_symbols(index, ports, states, secrets, params, bound_vars, out);
        }
        Expr::Field { base, .. } | Expr::Abs(base) | Expr::Unary { expr: base, .. } => {
            collect_term_func_symbols(base, ports, states, secrets, params, bound_vars, out);
        }
        Expr::Binary { lhs, rhs, .. } => {
            collect_term_func_symbols(lhs, ports, states, secrets, params, bound_vars, out);
            collect_term_func_symbols(rhs, ports, states, secrets, params, bound_vars, out);
        }
        _ => {}
    }
}

fn check_grounding(
    assumes: &[FlatAssume],
    guarantees: &[FlatGuarantee],
    objective: Option<&FlatObjective>,
    grounding: &LoadedGrounding,
    diags: &mut Vec<Diagnostic>,
) {
    for a in assumes {
        for sym in &a.symbols {
            if !grounding.has_assume(sym) {
                let others = grounding.other_kinds(sym, "assume");
                if !others.is_empty() {
                    diags.push(Diagnostic::error(
                        "E_GROUNDING_KIND_MISMATCH",
                        format!(
                            "symbol `{}` used in `assume` is bound as {:?} in `{}`, expected `assume`",
                            sym, others, grounding.path
                        ),
                        a.span.clone(),
                    ));
                } else {
                    diags.push(Diagnostic::error(
                        "E_UNGROUNDED_SYMBOL",
                        format!(
                            "assumption symbol `{}` is not bound under `[assumes]` in `{}`",
                            sym, grounding.path
                        ),
                        a.span.clone(),
                    ));
                }
            }
        }
    }

    for g in guarantees {
        for sym in &g.symbols {
            if !grounding.has_guarantee(sym) {
                let others = grounding.other_kinds(sym, "guarantee");
                if !others.is_empty() {
                    diags.push(Diagnostic::error(
                        "E_GROUNDING_KIND_MISMATCH",
                        format!(
                            "symbol `{}` used in `guarantee` is bound as {:?} in `{}`, expected `guarantee`",
                            sym, others, grounding.path
                        ),
                        g.span.clone(),
                    ));
                } else {
                    diags.push(Diagnostic::error(
                        "E_UNGROUNDED_SYMBOL",
                        format!(
                            "guarantee symbol `{}` is not bound under `[guarantees]` in `{}`",
                            sym, grounding.path
                        ),
                        g.span.clone(),
                    ));
                }
            }
        }
    }

    if let Some(obj) = objective {
        for sym in &obj.symbols {
            if !grounding.has_objective(sym) {
                let others = grounding.other_kinds(sym, "objective");
                if !others.is_empty() {
                    diags.push(Diagnostic::error(
                        "E_GROUNDING_KIND_MISMATCH",
                        format!(
                            "metric symbol `{}` used in `objective` is bound as {:?} in `{}`, expected `objective`",
                            sym, others, grounding.path
                        ),
                        obj.span.clone(),
                    ));
                } else {
                    diags.push(Diagnostic::error(
                        "E_UNGROUNDED_SYMBOL",
                        format!(
                            "objective metric `{}` is not bound under `[objectives]` in `{}`",
                            sym, grounding.path
                        ),
                        obj.span.clone(),
                    ));
                }
            }
        }
    }
}

fn check_contradictions(
    assumes: &[FlatAssume],
    guarantees: &[FlatGuarantee],
    diags: &mut Vec<Diagnostic>,
) {
    let assume_exprs: Vec<&Expr> = assumes.iter().map(|a| &a.expr).collect();
    if !assume_exprs.is_empty() && !is_satisfiable(&assume_exprs) {
        let mus = find_mus(&assume_exprs);
        let primary_idx = mus.first().copied().unwrap_or(0);
        let mut diag = Diagnostic::error(
            "E_UNSAT_ASSUMES",
            "combined `assume` clauses are unsatisfiable (vacuous refinement)",
            assumes[primary_idx].span.clone(),
        );
        for &idx in &mus {
            diag = diag.with_note(
                assumes[idx].span.clone(),
                format!(
                    "conflicting assumption `{}` from `{}`",
                    assumes[idx].canonical_text, assumes[idx].source_boundary
                ),
            );
        }
        diags.push(diag);
        return;
    }

    let mut combined: Vec<&Expr> = Vec::new();
    let mut labels: Vec<(Span, String)> = Vec::new();
    for a in assumes {
        combined.push(&a.expr);
        labels.push((
            a.span.clone(),
            format!("assume `{}` ({})", a.canonical_text, a.source_boundary),
        ));
    }

    let mut liveness_clauses: Vec<(&FlatGuarantee, &Expr)> = Vec::new();
    let mut safety_count = 0usize;
    for g in guarantees {
        match &g.decl_kind {
            GuaranteeKind::Always(expr) => {
                let mut conjuncts: Vec<&Expr> = Vec::new();
                split_top_level_and(expr, &mut conjuncts);
                for conj in conjuncts {
                    if conj.contains_eventually().is_none() {
                        combined.push(conj);
                        labels.push((
                            g.span.clone(),
                            format!("guarantee `{}` ({})", g.canonical_text, g.source_boundary),
                        ));
                        safety_count += 1;
                    } else {
                        liveness_clauses.push((g, conj));
                    }
                }
            }
            GuaranteeKind::Noninterference { .. } => {}
        }
    }

    if safety_count > 0 && !is_satisfiable(&combined) {
        let mus = find_mus(&combined);
        let primary_idx = mus
            .iter()
            .rev()
            .copied()
            .next()
            .unwrap_or(combined.len() - 1);
        let mut diag = Diagnostic::error(
            "E_CONTRADICTORY_GUARANTEES",
            "composed `guarantee` clauses are logically or arithmetically contradictory",
            labels[primary_idx].0.clone(),
        );
        for &idx in &mus {
            diag = diag.with_note(labels[idx].0.clone(), labels[idx].1.clone());
        }
        diags.push(diag);
        return;
    }

    for (lg, lexpr) in liveness_clauses {
        if let Some((antecedent, consequent)) = extract_liveness_pair(lexpr) {
            let antecedent_forced = match antecedent {
                None => true,
                Some(ant) => {
                    let neg_ant = Expr::Unary {
                        op: UnaryOp::Not,
                        expr: Box::new(ant.clone()),
                    };
                    let mut check_vec = assume_exprs.clone();
                    check_vec.push(&neg_ant);
                    !is_satisfiable(&check_vec)
                }
            };
            if antecedent_forced {
                let mut check_vec = combined.clone();
                check_vec.push(consequent);
                if !is_satisfiable(&check_vec) {
                    diags.push(Diagnostic::error(
                        "E_CONTRADICTORY_GUARANTEES",
                        format!(
                            "liveness guarantee `{}` target is contradicted by composed safety invariants",
                            lg.canonical_text
                        ),
                        lg.span.clone(),
                    ));
                }
            }
        }
    }
}

fn split_top_level_and<'a>(expr: &'a Expr, out: &mut Vec<&'a Expr>) {
    if let Expr::Binary {
        op: BinOp::And,
        lhs,
        rhs,
    } = expr
    {
        split_top_level_and(lhs, out);
        split_top_level_and(rhs, out);
    } else {
        out.push(expr);
    }
}

fn extract_liveness_pair(expr: &Expr) -> Option<(Option<&Expr>, &Expr)> {
    match expr {
        Expr::Eventually { expr: inner, .. } => Some((None, inner.as_ref())),
        Expr::Binary {
            op: BinOp::Implies,
            lhs,
            rhs,
        } => {
            if let Expr::Eventually { expr: inner, .. } = rhs.as_ref() {
                Some((Some(lhs.as_ref()), inner.as_ref()))
            } else {
                None
            }
        }
        _ => None,
    }
}
