# Grounding Manifest (`grounding.toml`) & Compiled IR (`compiled_boundary.json`)

This document describes the executable grounding manifest format consumed by `demarca compile` and the JSON IR emitted for downstream synthesis/verification harnesses.

---

## 1. Grounding Manifest Schema (`grounding.toml`)

A grounding manifest supplies the operational map $\mathcal{G}$ binding named domain symbols in `.dmc` files to concrete simulator configurations, boolean trace oracles, and real-valued objective metrics.

```toml
[meta]
experiment = "rate-limiter"
boundary = "MultiTenantLimiter"
description = "Executable grounding for multi-tenant token-bucket limiter"

# Concrete domain elements for indexed `compose Target[...] for id in Set`
[sets]
ActiveTenants = ["tenant_a", "tenant_b"]

# Optional shared evaluation suites (run once per candidate, cached across clauses)
[suites.sim_loop]
oracle = "limiter_harness.eval:run_sim"       # Python `module:func` or `path/to/file.py:func`
# command = ["{python}", "eval.py", "--ws", "{workspace}", "--tier", "{tier}"]
tier = "loop"
params = { duration_ms = 5000 }

# ---- Environment / fault assumptions (Phi_E) ----
[assumes.burst_cap]
description = "Per-client burst capacity >= 1 enforced by workload generator"
suite = "sim_loop"
config = { max_burst = 64 }

# ---- Boolean guarantee predicates (Psi_B) ----
[guarantees.fair_isolation]
description = "Per-tenant traffic spikes never starve sibling tenants"
suite = "sim_loop"
check = "tenant_fairness"
# Alternatively, bind a dedicated per-symbol callable or shell command:
# oracle = "limiter_harness.checks:check_fairness"
# command = ["./check_fairness", "{workspace}"]

# ---- Real-valued objective metrics (m) ----
[objectives.check_latency_us]
description = "p99 Allow() decision latency in microseconds"
suite = "sim_loop"
metric = "p99_allow_us"
weight = 1.0          # Optional scalarization weight for tuple objectives

[objectives.state_bytes]
description = "Per-tenant serialized state footprint in bytes"
suite = "sim_loop"
metric = "state_bytes"
weight = 0.001
```

### Grounding Rules Checked by `demarca`

- Every domain symbol in an `assume` clause must appear under `[assumes.<sym>]`.
- Every domain symbol in a `guarantee` clause (and `"noninterference"` if `noninterference(...)` is used) must appear under `[guarantees.<sym>]`.
- Every metric name in an `objective` clause must appear under `[objectives.<sym>]`.
- Declared `port`, `state`, `secret`, boundary parameter, and quantifier-bound identifiers do **not** need grounding entries.
- If a symbol is used in one section (e.g., `objective`) but only defined under another (e.g., `[guarantees]`), `demarca` rejects it with `E_GROUNDING_KIND_MISMATCH`.

---

## 2. Compiled Boundary JSON IR (`compiled_boundary.json`, Schema `2.0`)

`demarca compile` emits a self-contained, deterministically ordered JSON document:

```json
{
  "schema_version": "2.0",
  "boundary": {
    "name": "MultiTenantLimiter",
    "params": [
      { "name": "t", "type": { "kind": "named", "name": "Tenant" }, "type_canonical": "Tenant" },
      { "name": "c", "type": { "kind": "named", "name": "Client" }, "type_canonical": "Client" }
    ],
    "source_file": "limiter.dmc",
    "span": { "file": "limiter.dmc", "line": 10, "col": 1, "end_line": 17, "end_col": 2 }
  },
  "canonical_contract": "boundary MultiTenantLimiter[t: Tenant, c: Client] {\n  ...\n}\n",
  "canonical_sha256": "<64-char lowercase hex SHA-256 of canonical_contract>",
  "compose_lineage": [
    {
      "boundary": "TokenBucket",
      "args": ["c"],
      "source_file": "token_bucket.dmc",
      "span": { "...": "..." },
      "indexed_var": "t",
      "indexed_set": "ActiveTenants",
      "expanded_elements": ["tenant_a", "tenant_b"]
    }
  ],
  "ports": [
    {
      "name": "Allow",
      "params": [
        { "name": "c", "type": { "kind": "named", "name": "Client" }, "type_canonical": "Client" },
        { "name": "cost", "type": { "kind": "primitive", "name": "Int" }, "type_canonical": "Int" }
      ],
      "return_type": {
        "kind": "sum",
        "variants": [
          { "name": "Allowed", "payload": [{ "kind": "primitive", "name": "Int" }] },
          { "name": "Throttled", "payload": [] }
        ]
      },
      "return_type_canonical": "Allowed(Int) | Throttled",
      "source_boundary": "TokenBucket",
      "span": { "...": "..." }
    }
  ],
  "state": [
    {
      "name": "tokens",
      "index": { "name": "c", "type": { "kind": "named", "name": "Client" }, "type_canonical": "Client" },
      "type": { "kind": "primitive", "name": "Int" },
      "type_canonical": "Int",
      "source_boundary": "TokenBucket",
      "span": { "...": "..." }
    }
  ],
  "secrets": [],
  "assumes": [
    {
      "id": "A1",
      "source_boundary": "TokenBucket",
      "instance": "TokenBucket[t=tenant_a]",
      "file": "token_bucket.dmc",
      "line": 4,
      "col": 3,
      "raw_text": "burst_cap >= 1",
      "canonical_text": "(burst_cap >= 1)",
      "symbols": ["burst_cap"],
      "bindings": { "burst_cap": { "description": "...", "config": { "max_burst": 64 }, "suite": "sim_loop" } }
    }
  ],
  "guarantees": [
    {
      "id": "G1",
      "source_boundary": "TokenBucket",
      "instance": "TokenBucket[t=tenant_a]",
      "file": "token_bucket.dmc",
      "line": 5,
      "col": 3,
      "kind": "safety",
      "time_bound": null,
      "raw_text": "(tokens[c] >= 0)",
      "canonical_text": "always (tokens[c] >= 0)",
      "symbols": [],
      "bindings": {}
    }
  ],
  "objective": {
    "direction": "minimize",
    "kind": "lexicographic",
    "source_boundary": "MultiTenantLimiter",
    "file": "limiter.dmc",
    "line": 16,
    "col": 3,
    "raw_text": "(check_latency_us, state_bytes)",
    "canonical_text": "minimize (check_latency_us, state_bytes)",
    "terms": [
      { "symbol": "check_latency_us", "weight": 1.0, "args": [], "binding": { "...": "..." } },
      { "symbol": "state_bytes", "weight": 1.0, "args": [], "binding": { "...": "..." } }
    ],
    "overridden_objectives": [
      { "source_boundary": "TokenBucket", "canonical_text": "minimize check_latency_us", "span": { "...": "..." } }
    ]
  },
  "grounding": {
    "file": "grounding.toml",
    "sha256": "<64-char hex>",
    "experiment": "rate-limiter",
    "sets": { "ActiveTenants": ["tenant_a", "tenant_b"] },
    "suites": { "sim_loop": { "oracle": "limiter_harness.eval:run_sim", "command": [], "tier": "loop", "params": { "duration_ms": 5000 } } }
  }
}
```

---

## 3. Consuming the IR in a Two-Phase Synthesis Harness

A synthesis harness consuming `compiled_boundary.json` enforces four invariants:

1. **Zero prompt-vs-verifier drift:** Prompts render `canonical_contract`, `canonical_sha256`, and the grounded symbol descriptions directly from `compiled_boundary.json`, while the `.dmc`, `grounding.toml`, and `compiled_boundary.json` files are SHA-256 guarded outside the agent's writable workspace.
2. **Phase 1 (Feasibility — strict conjunction + clause attribution):** The verifier iterates over every entry in `guarantees`, executes its bound `suite` / `oracle` / `command` (caching shared suites per evaluation), requires **all** guarantees to pass, and reports every failure with exact `file:line`, `source_boundary`, `instance`, `raw_text`, and `oracle_output` both in agent feedback and in the structured constraint ledger.
3. **Phase 2 (Optimization — feasibility-first comparator):** Only admissible candidates (`passed == true`) are scored via `objective` (`scalar`, `weighted_sum`, or `lexicographic` tuple over `terms`). Any inadmissible candidate is unconditionally rejected regardless of metric score.
4. **Locked exterior surface:** The emitted stub from `demarca emit-stub` is placed read-only in the workspace so the interior implementation must type-check against the exact flattened `port` and `state` interface without access to `secret` declarations.
