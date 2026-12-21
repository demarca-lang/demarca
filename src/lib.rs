// Copyright (c) 2026 King Abdullah University of Science and Technology (KAUST)
// SPDX-License-Identifier: Apache-2.0

pub mod ast;
pub mod compose;
pub mod grounding;
pub mod ir;
pub mod lexer;
pub mod parser;
pub mod solver;
pub mod span;
pub mod stub;

use compose::{check_and_flatten, load_boundary_universe, FlattenedBoundary};
use grounding::LoadedGrounding;
use ir::{build_compiled_ir, CompiledBoundaryIR};
use span::Diagnostic;
use std::path::{Path, PathBuf};
use stub::{emit_stub, StubLang};

pub struct CompileOptions {
    pub entry_file: PathBuf,
    pub include_dirs: Vec<PathBuf>,
    pub grounding_file: Option<PathBuf>,
    pub target: Option<String>,
}

pub fn check_file(
    opts: &CompileOptions,
) -> Result<(FlattenedBoundary, Option<LoadedGrounding>), Vec<Diagnostic>> {
    let (universe, default_target) =
        load_boundary_universe(&opts.entry_file, &opts.include_dirs).map_err(|d| vec![d])?;
    let grounding = match &opts.grounding_file {
        Some(p) => Some(LoadedGrounding::from_path(p).map_err(|d| vec![d])?),
        None => None,
    };
    let target_name = opts.target.as_deref().unwrap_or(&default_target);
    let flat = check_and_flatten(&universe, target_name, grounding.as_ref())?;
    Ok((flat, grounding))
}

pub fn compile_file(opts: &CompileOptions) -> Result<CompiledBoundaryIR, Vec<Diagnostic>> {
    let (flat, grounding) = check_file(opts)?;
    Ok(build_compiled_ir(&flat, grounding.as_ref()))
}

pub fn emit_stub_for_file(
    opts: &CompileOptions,
    lang: StubLang,
) -> Result<String, Vec<Diagnostic>> {
    let (flat, _) = check_file(opts)?;
    Ok(emit_stub(&flat, lang))
}

pub fn check_and_compile_str(
    file: &str,
    src: &str,
    target: Option<&str>,
    grounding: Option<(&str, &str)>,
) -> Result<CompiledBoundaryIR, Vec<Diagnostic>> {
    let loaded_g = match grounding {
        Some((gpath, gsrc)) => Some(LoadedGrounding::from_str(gpath, gsrc).map_err(|d| vec![d])?),
        None => None,
    };
    let flat = compose::check_and_flatten_from_str(file, src, target, loaded_g.as_ref())?;
    Ok(build_compiled_ir(&flat, loaded_g.as_ref()))
}

pub fn emit_stub_from_str(
    file: &str,
    src: &str,
    target: Option<&str>,
    lang: StubLang,
) -> Result<String, Vec<Diagnostic>> {
    let flat = compose::check_and_flatten_from_str(file, src, target, None)?;
    Ok(emit_stub(&flat, lang))
}

pub fn write_text_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory `{}`: {}", parent.display(), e))?;
        }
    }
    std::fs::write(path, content)
        .map_err(|e| format!("failed to write `{}`: {}", path.display(), e))
}
