<p align="center">
  <img src="assets/banner.svg" alt="demarca — Exterior Boundary Specification Compiler & Static Contract Checker" width="100%"/>
</p>

<p align="center">
  <a href="https://github.com/demarca-lang/demarca/actions/workflows/ci.yml">
    <img src="https://github.com/demarca-lang/demarca/actions/workflows/ci.yml/badge.svg" alt="CI"/>
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License: Apache-2.0"/>
  </a>
</p>

Compiler, static contract checker, and typed exterior interface stub generator for the **exterior boundary specification language** introduced in *"Abstraction Is Dead. Long Live Abstraction."*

---

## Why a Boundary Compiler?

Traditional compilers lower a specification or source program *downward* into an internal implementation. `demarca` intentionally does **not** compile a boundary contract $B$ into an interior $I$—disposable interiors are synthesized separately by coding agents or engineers and may be rewritten freely behind the exterior surface.

Instead, `demarca` compiles an exterior boundary contract $B$ (`.dmc`) together with its executable grounding manifest $\mathcal{G}$ (`grounding.toml`) into the **trusted outer perimeter**:

```text
  contract.dmc  (+ composed *.dmc)     grounding.toml (G)
                 \                        /
                  v                      v
            +----------------------------------+
            |             demarca              |
            |  1. Strict Typed Parser          |
            |  2. Transitive/Indexed Flattener |
            |  3. Type & Confidentiality Check |
            |  4. DPLL(T) + Interval Solver    |
            |  5. Grounding Completeness Check |
            +----------------------------------+
                /             |               \
               v              v                v
   compiled_boundary.json   Sealed Prompt   Locked Exterior Stub
   (Phase-1 oracle plan,    (canonical B    (Rust trait / Go iface
    file:line attribution,   + SHA-256)      / Python Protocol;
    Phase-2 comparator)                      secrets omitted)
```

Failing closed at compile time prevents wasted synthesis budgets on cyclic compositions, port/state type clashes, confidentiality leaks (`secret` vs. public `state`), ungrounded symbols, vacuous assumptions, contradictory guarantees, or ambiguous objectives.

---

## Quickstart Walkthrough

Consider a 15-line typed key-value cache contract (`cache.dmc`):

```text
boundary KeyValueCache[n: Node] {
  port Get(n: Node, key: String) -> Ok(Bytes) | NotFound,
       Put(n: Node, key: String, val: Bytes, ttl_ms: Option<Int>) -> Stored(Int) | Conflict
  state entries[n]: Map<String, Bytes>
  secret auth_token[n]: Bytes

  assume bounded_ram(n) and max_keys >= 1
  guarantee always linearizable(Get, Put, entries)
  guarantee always (req_received(n) => eventually_T req_replied(n))
  guarantee always noninterference(auth_token[n], view(Get))

  objective minimize (p99_latency_ms + 0.01 * peak_ram_kb)
}
```

Pair it with a grounding manifest (`grounding.toml`):

```toml
[meta]
experiment = "kv-cache"
boundary = "KeyValueCache"

[suites.bench]
oracle = "harness.eval:run_cache_suite"

[assumes.bounded_ram]
description = "Container memory cap enforced by harness"
suite = "bench"

[assumes.max_keys]
description = "Positive key capacity bound"
suite = "bench"

[guarantees.linearizable]
description = "History linearizability checker over Get/Put traces"
suite = "bench"
check = "linearizability"

[guarantees.req_received]
description = "Client request arrival event"
suite = "bench"
check = "liveness"

[guarantees.req_replied]
description = "Bounded-time response event"
suite = "bench"
check = "liveness"

[guarantees.noninterference]
description = "2-trace confidentiality check on auth_token vs Get responses"
suite = "bench"
check = "noninterference"

[objectives.p99_latency_ms]
description = "Measured p99 request latency in milliseconds"
suite = "bench"
metric = "p99_latency_ms"

[objectives.peak_ram_kb]
description = "Peak resident set size in KiB"
suite = "bench"
metric = "peak_ram_kb"
```

Run all three compiler commands:

```bash
# 1. Static type, composition, grounding, and DPLL(T) consistency check
demarca check cache.dmc --grounding grounding.toml

# 2. Emit SHA-256-sealed JSON IR for a two-phase synthesis harness
demarca compile cache.dmc --grounding grounding.toml -o compiled_boundary.json

# 3. Emit a compiling locked exterior interface stub (Rust, Go, or Python)
demarca emit-stub cache.dmc --lang rust   -o cache_exterior.rs
demarca emit-stub cache.dmc --lang go     -o cache_exterior.go
demarca emit-stub cache.dmc --lang python -o cache_exterior.py
```

---

## Installation

Requires Rust 1.75+ (edition 2021). Pure Rust with zero C or external SMT solver dependencies (`serde`, `serde_json`, `toml`, `sha2`).

```bash
git clone https://github.com/demarca-lang/demarca.git
cd demarca
cargo install --path .
demarca --help
```

---

## CLI Reference

| Subcommand | Invocation | Output |
|---|---|---|
| `check` | `demarca check <contract.dmc> [-I <dir>]... [--grounding <grounding.toml>] [--target <Name>]` | Exit `0` + summary on success; exit non-zero + `file:line:col` diagnostics on error. |
| `compile` | `demarca compile <contract.dmc> [-I <dir>]... --grounding <grounding.toml> [--target <Name>] -o <out.json>` | Writes schema `2.0` `compiled_boundary.json` (or prints to stdout if `-o` omitted). |
| `emit-stub` | `demarca emit-stub <contract.dmc> [-I <dir>]... [--target <Name>] --lang <rust\|go\|python> -o <out_file>` | Emits a compiling, strictly typed exterior `trait` / `interface` / `Protocol` (omitting `secret`s). |

---

## Documentation

- [**Language & Type System Reference (`docs/language.md`)**](docs/language.md) — Complete formal EBNF grammar, strict mandatory typing rules, built-in/generic/sum/domain types, target-language stub mapping table, `compose` & indexed `compose` semantics, and canonical formatting.
- [**Static Checks & DPLL(T) Solver (`docs/checks-and-solver.md`)**](docs/checks-and-solver.md) — Full `E_*` diagnostic reference with minimal failing examples, how the pure-Rust DPLL(T) + interval/ordering solver and deletion-based MUS work, and static rejection vs. Phase-1 semantic unrealizability.
- [**Grounding Manifest & Compiled IR (`docs/grounding-and-ir.md`)**](docs/grounding-and-ir.md) — Complete `grounding.toml` schema, `compiled_boundary.json` IR specification, and how a two-phase synthesis harness consumes the compiled artifacts.

---

## Project Layout

- `src/span.rs` — Source spans (`file:line:col`) and structured diagnostics
- `src/lexer.rs` — Span-preserving tokenizer
- `src/ast.rs` — Strictly typed boundary AST (`TypeExpr`, expressions, metrics) and canonical printer
- `src/parser.rs` — Recursive-descent parser enforcing canonical `name: Type` syntax
- `src/grounding.rs` — TOML grounding loader and SHA-256 digester
- `src/solver.rs` — Pure-Rust DPLL(T) + interval/equality/ordering solver & MUS extractor
- `src/compose.rs` — Transitive/indexed `compose` flattener, full type checker, and conflict detector
- `src/ir.rs` — Canonical contract renderer, SHA-256 sealer, and JSON IR emitter
- `src/stub.rs` — Typed Rust, Go, and Python exterior interface stub emitters
- `src/main.rs` — `demarca` CLI entrypoint
- `tests/compiler_tests.rs` — Positive grammar/composition/stub-compilation tests and negative tests for every diagnostic class

---

## Testing & CI

GitHub Actions ([.github/workflows/ci.yml](.github/workflows/ci.yml)) runs formatting, Clippy (`-D warnings`), tests (including live `rustc`, `go vet`/`go build`, and `py_compile` verification of emitted exterior stubs), and release builds on both `ubuntu-latest` and `macos-latest`:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

---

## Copyright & License

Copyright (c) 2026 King Abdullah University of Science and Technology (KAUST).

Licensed under the Apache License, Version 2.0 (the "License"); you may not use this software except in compliance with the License. See [LICENSE](LICENSE) and [NOTICE](NOTICE) for details.
