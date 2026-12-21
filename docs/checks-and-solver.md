# Static Checks, Error Codes & Pure-Rust DPLL(T) Solver

`demarca` fails closed before any synthesis iteration runs. Every diagnostic includes exact `file:line:col` spans and secondary notes pointing to conflicting declarations across composed `.dmc` files.

---

## 1. Static Rejection vs. Phase-1 Semantic Unrealizability

Boundary composition separates conflicts into two layers:

1. **Compile-time static rejection (decidable, enforced by `demarca`):**
   - Syntax, lexing, and mandatory type annotation errors
   - Structural composition clashes (cycles, compose arity, port/state/secret type clashes, `secret` vs. public `state`, undeclared `noninterference` targets)
   - Grounding completeness & kind mismatches against `grounding.toml`
   - Propositional & numeric interval/equality/ordering contradictions in combined `assume` ($\Phi_E$) or `guarantee` ($\Psi_B$) clauses
   - Ambiguous inherited `objective` clauses without an enclosing composite override
2. **Phase-1 semantic unrealizability (undecidable in general, enforced by the verifier harness):**
   - Domain predicates $P(\vec{e})$ are grounded via $\mathcal{G}$ to arbitrary physical simulators, hardware profilers, or trace checkers. Two syntactically consistent guarantees can still have no physically realizable joint interior under $E$. Such conflicts fail closed as empty admissibility (Phase-1 infeasibility) rather than relaxing any composed clause.

---

## 2. Diagnostic Reference (`E_*`)

### Lexing & Parsing

| Code | Trigger | Example offending snippet |
|---|---|---|
| `E_LEX_CHAR` / `E_LEX_NUMBER` / `E_LEX_UNTERMINATED_STRING` / `E_LEX_UNTERMINATED_COMMENT` | Invalid token or unterminated literal/comment | `assume "unclosed` |
| `E_PARSE_MISSING_TYPE` | Missing `: Type` on boundary param, port param, state, or secret (also rejects legacy `[Thread t]`) | `boundary A[Thread t] { ... }` or `state count` |
| `E_PARSE_SECRET_INDEX` | Unindexed `secret` declaration | `secret key: Bytes` (use `secret key[p: Principal]: Bytes`) |
| `E_PARSE_SUM_TYPE` / `E_PARSE_TYPE_ARGS` | Malformed sum type alternative or empty generic `List<>` | `port P(x: List<>)` |
| `E_PARSE_OBJECTIVE_DIR` / `E_PARSE_WEIGHT` | Missing `minimize`/`maximize` or non-positive weight `<= 0` | `objective minimize 0 * latency_ms` |
| `E_PARSE_UNEXPECTED` / `E_PARSE_IDENT` / `E_PARSE_ITEM` / `E_PARSE_EXPR` / `E_PARSE_EMPTY` | Structural grammar violation | `boundary A { foo bar }` |

### Composition, Typing & Confidentiality

| Code | Trigger | Example offending snippet |
|---|---|---|
| `E_CYCLIC_COMPOSE` | Cycle in `compose` graph (`A -> B -> A`) | `boundary A { compose B } boundary B { compose A }` |
| `E_UNKNOWN_COMPOSE` / `E_UNKNOWN_TARGET` / `E_DUPLICATE_BOUNDARY` | Missing composed boundary, missing `--target`, or duplicate name | `compose NonExistent` |
| `E_COMPOSE_ARITY` | Argument count in `compose Target[...]` disagrees with `Target`'s boundary parameter count | `boundary Sub[a: Int, b: Int] {}` composed via `compose Sub[x]` |
| `E_UNDECLARED_INDEX_TYPE` | Indexed `state s[k]: T` or `secret s[k]: T` uses untyped `k` not in boundary params | `boundary A[n: Node] { state tab[k]: Int }` |
| `E_PORT_CLASH` | Same port name across composed boundaries with different arity or return presence | `port Ping(x: Int)` vs. `port Ping(x: Int) -> Bool` |
| `E_PORT_TYPE_CLASH` | Same port name and arity, but differing parameter type or return type | `port Send(p: Bytes) -> Bool` vs. `port Send(p: String) -> Bool` |
| `E_STATE_CLASH` / `E_STATE_TYPE_CLASH` | Same state name with scalar vs. indexed clash, or differing value/index type | `state count: Int` vs. `state count: Float` |
| `E_SECRET_TYPE_CLASH` | Same secret name with differing value or index type | `secret k[p: Node]: Bytes` vs. `secret k[p: Node]: String` |
| `E_SECRET_STATE_CLASH` | Confidentiality clash: variable declared `secret` in one boundary and public `state` in another | `secret token[n]: Bytes` composed with `state token[n]: Bytes` |
| `E_NONINTERFERENCE_SECRET` | First arg of `noninterference(s, view(v))` is not a declared `secret` | `guarantee always noninterference(public_state, view(Get))` |
| `E_NONINTERFERENCE_VIEW` | Second arg of `noninterference(s, view(v))` does not reference a declared `port`, `state`, or param | `guarantee always noninterference(tok[n], view(ghost_port))` |
| `E_MULTIPLE_OBJECTIVES` | Single boundary declares more than one `objective` clause | Two `objective` lines in one `boundary` block |
| `E_AMBIGUOUS_OBJECTIVE` | Composed sub-boundaries declare distinct objectives and enclosing boundary has no explicit override | `compose Fast` (`minimize lat`) + `compose Small` (`minimize mem`) with no outer `objective` |

### Grounding Completeness & Kind Checking

| Code | Trigger | Example |
|---|---|---|
| `E_GROUNDING_IO` / `E_GROUNDING_PARSE` | Unreadable or invalid TOML in `--grounding` | Syntax error in `grounding.toml` |
| `E_UNGROUNDED_SYMBOL` | Named domain predicate/assumption/metric symbol missing from its required `[assumes]` / `[guarantees]` / `[objectives]` table | `guarantee always unknown_pred` |
| `E_GROUNDING_KIND_MISMATCH` | Symbol exists in `grounding.toml` under a different kind (e.g., boolean guarantee symbol used as real-valued `objective` metric) | `objective minimize safety_ok` when `safety_ok` is only under `[guarantees]` |

### Logical & Arithmetic Contradictions

| Code | Trigger | Example |
|---|---|---|
| `E_UNSAT_ASSUMES` | Combined `assume` clauses ($\Phi_E$) are unsatisfiable (vacuous refinement) | `assume replicas >= 5` composed with `assume replicas <= 2`, or `assume sync` + `assume !sync` |
| `E_CONTRADICTORY_GUARANTEES` | Combined `assume` + safety `guarantee` clauses are unsatisfiable, or a liveness target `eventually_T phi2` with forced antecedent contradicts safety invariants | `guarantee always (latency <= 1)` + `guarantee always (latency >= 5)`, or `guarantee always (ok)` + `guarantee always (!ok)` |

---

## 3. Inside the Pure-Rust DPLL(T) + Interval Solver (`src/solver.rs`)

`demarca` ships a self-contained pure-Rust SMT-style decision procedure with zero native C/Z3 dependencies:

1. **Normalization & Atom Extraction:**
   - Constant arithmetic subexpressions are folded (`1 < 0` $\mapsto$ `Const(false)`).
   - Numeric comparisons normalize into `NumCmp(var, op, f64)` (flipping `5 <= x` to `x >= 5`), variable-to-variable comparisons into `VarCmp(lhs, op, rhs)`, absolute-error bounds `|e1 - e2| <= c` into `AbsLeConst` (immediately `false` when `c < 0`), and `not_in` into negated `in`.
2. **Tseitin CNF Encoding:**
   - Boolean connectives (`and`, `or`, `not`, `=>`, `<=>`) are encoded into equisatisfiable clauses in linear time.
3. **DPLL(T) Search:**
   - Unit propagation alternates with theory consistency checks (`theory_consistent`) over all currently assigned comparison atoms (respecting negated comparisons: `!(x <= 5)` becomes `x > 5`).
   - **Equivalence classes (Union-Find):** `x == y` merges numeric intervals; `x != y` in the same class triggers immediate conflict.
   - **Interval arithmetic:** Tracks `(lo, inclusive)`, `(hi, inclusive)`, and point disequalities `!= v` per equivalence class, catching both overlapping bounds (`x <= 1` vs. `x >= 5`) and boundary-tightness conflicts (`x < 5` vs. `x >= 5`, `x == 3` vs. `x != 3`).
   - **Order propagation & cycle detection:** Fixed-point interval propagation across `u <= v` / `u < v` edges plus reachability detection for strict cycles (`x < y`, `y <= x`) and implied equality checks (`x <= y`, `y <= x`, `x != y`).
4. **Safety/Liveness Splitting:**
   - Top-level `and` conjuncts of `guarantee always (...)` are split so safety conjuncts inside mixed safety+liveness clauses are checked alongside all other safety invariants.
   - For liveness clauses `phi1 => eventually_T phi2`, if $\Phi_E \models \phi_1$ (checked via UNSAT of $\Phi_E \wedge \neg \phi_1$) and $\Phi_E \wedge \Psi_{\text{safety}} \wedge \phi_2$ is UNSAT, `E_CONTRADICTORY_GUARANTEES` is reported.
5. **Minimal Unsatisfiable Subset (MUS) Attribution:**
   - Whenever a set of clauses is UNSAT, a deletion-based MUS loop isolates the minimal conflicting subset (typically 1–3 clauses) and attaches every offending clause's exact `file:line:col` span and source boundary name as diagnostic notes.
