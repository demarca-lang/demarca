// Copyright (c) 2026 King Abdullah University of Science and Technology (KAUST)
// SPDX-License-Identifier: Apache-2.0

use demarca::stub::StubLang;
use demarca::{check_file, compile_file, emit_stub_for_file, write_text_file, CompileOptions};
use std::path::PathBuf;
use std::process::ExitCode;

fn usage() -> &'static str {
    "Usage:
  demarca check <contract.dmc> [-I <dir>] [--grounding <grounding.toml>] [--target <BoundaryName>]
  demarca compile <contract.dmc> [-I <dir>] --grounding <grounding.toml> [--target <BoundaryName>] -o <compiled_boundary.json>
  demarca emit-stub <contract.dmc> [-I <dir>] [--target <BoundaryName>] --lang <rust|go|python> -o <output_file>"
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        println!("{}", usage());
        return ExitCode::SUCCESS;
    }

    let subcmd = args[0].as_str();
    let mut entry_file: Option<PathBuf> = None;
    let mut include_dirs: Vec<PathBuf> = Vec::new();
    let mut grounding_file: Option<PathBuf> = None;
    let mut target: Option<String> = None;
    let mut output_file: Option<PathBuf> = None;
    let mut lang_str: Option<String> = None;

    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "-I" | "--include" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: missing directory after `-I`");
                    return ExitCode::from(2);
                }
                include_dirs.push(PathBuf::from(&args[i]));
            }
            "--grounding" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: missing path after `--grounding`");
                    return ExitCode::from(2);
                }
                grounding_file = Some(PathBuf::from(&args[i]));
            }
            "--target" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: missing name after `--target`");
                    return ExitCode::from(2);
                }
                target = Some(args[i].clone());
            }
            "-o" | "--output" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: missing path after `-o`");
                    return ExitCode::from(2);
                }
                output_file = Some(PathBuf::from(&args[i]));
            }
            "--lang" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("error: missing language after `--lang`");
                    return ExitCode::from(2);
                }
                lang_str = Some(args[i].clone());
            }
            flag if flag.starts_with('-') => {
                eprintln!("error: unknown option `{}`\n{}", flag, usage());
                return ExitCode::from(2);
            }
            positional => {
                if entry_file.is_none() {
                    entry_file = Some(PathBuf::from(positional));
                } else {
                    eprintln!(
                        "error: unexpected positional argument `{}`\n{}",
                        positional,
                        usage()
                    );
                    return ExitCode::from(2);
                }
            }
        }
        i += 1;
    }

    let Some(entry_file) = entry_file else {
        eprintln!("error: missing <contract.dmc>\n{}", usage());
        return ExitCode::from(2);
    };

    let opts = CompileOptions {
        entry_file,
        include_dirs,
        grounding_file,
        target,
    };

    match subcmd {
        "check" => match check_file(&opts) {
            Ok((flat, _)) => {
                println!(
                    "OK: boundary `{}` ({} ports, {} states, {} secrets, {} assumes, {} guarantees{})",
                    flat.name,
                    flat.ports.len(),
                    flat.states.len(),
                    flat.secrets.len(),
                    flat.assumes.len(),
                    flat.guarantees.len(),
                    if flat.objective.is_some() { ", 1 objective" } else { "" }
                );
                ExitCode::SUCCESS
            }
            Err(diags) => {
                for d in diags {
                    eprintln!("{}", d);
                }
                ExitCode::FAILURE
            }
        },
        "compile" => {
            if opts.grounding_file.is_none() {
                eprintln!(
                    "error: `compile` requires `--grounding <grounding.toml>`\n{}",
                    usage()
                );
                return ExitCode::from(2);
            }
            match compile_file(&opts) {
                Ok(ir) => {
                    let json = match serde_json::to_string_pretty(&ir) {
                        Ok(s) => format!("{}\n", s),
                        Err(e) => {
                            eprintln!("error: failed to serialize IR: {}", e);
                            return ExitCode::FAILURE;
                        }
                    };
                    if let Some(out) = output_file {
                        if let Err(e) = write_text_file(&out, &json) {
                            eprintln!("error: {}", e);
                            return ExitCode::FAILURE;
                        }
                        println!(
                            "Compiled `{}` -> {} (sha256: {})",
                            ir.boundary.name,
                            out.display(),
                            ir.canonical_sha256
                        );
                    } else {
                        print!("{}", json);
                    }
                    ExitCode::SUCCESS
                }
                Err(diags) => {
                    for d in diags {
                        eprintln!("{}", d);
                    }
                    ExitCode::FAILURE
                }
            }
        }
        "emit-stub" => {
            let Some(ls) = lang_str else {
                eprintln!(
                    "error: `emit-stub` requires `--lang <rust|go|python>`\n{}",
                    usage()
                );
                return ExitCode::from(2);
            };
            let Some(lang) = StubLang::parse(&ls) else {
                eprintln!(
                    "error: unsupported language `{}` (expected rust, go, or python)",
                    ls
                );
                return ExitCode::from(2);
            };
            match emit_stub_for_file(&opts, lang) {
                Ok(code) => {
                    if let Some(out) = output_file {
                        if let Err(e) = write_text_file(&out, &code) {
                            eprintln!("error: {}", e);
                            return ExitCode::FAILURE;
                        }
                        println!("Emitted {} stub -> {}", ls, out.display());
                    } else {
                        print!("{}", code);
                    }
                    ExitCode::SUCCESS
                }
                Err(diags) => {
                    for d in diags {
                        eprintln!("{}", d);
                    }
                    ExitCode::FAILURE
                }
            }
        }
        other => {
            eprintln!("error: unknown subcommand `{}`\n{}", other, usage());
            ExitCode::from(2)
        }
    }
}
