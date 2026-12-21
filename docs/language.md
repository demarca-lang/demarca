# Boundary Language & Type System Reference (`demarca` v0.2)

This document specifies the formal surface grammar, strict mandatory type system, composition semantics, and canonical representation implemented by `demarca`.

---

## 1. Formal Grammar (EBNF)

```ebnf
Program       ::= BoundaryDecl+

BoundaryDecl  ::= "boundary" Ident ("[" ParamList? "]")? "{" Item* "}"
ParamList     ::= ParamDecl ("," ParamDecl)* ","?
ParamDecl     ::= Ident ":" TypeExpr

Item          ::= ComposeDecl
                | PortList
                | StateList
                | SecretList
                | AssumeDecl
                | GuaranteeDecl
                | ObjectiveDecl

ComposeDecl   ::= "compose" Ident ("[" ExprList? "]")? ("for" Ident "in" Ident)?

PortList      ::= "port" PortDecl ("," PortDecl)*
PortDecl      ::= Ident "(" PortParamList? ")" ("->" TypeExpr)?
PortParamList ::= PortParam ("," PortParam)*
PortParam     ::= ParamIdent ":" TypeExpr

StateList     ::= "state" StateDecl ("," StateDecl)*
StateDecl     ::= Ident IndexDecl? ":" TypeExpr

SecretList    ::= "secret" SecretDecl ("," SecretDecl)*
SecretDecl    ::= Ident IndexDecl ":" TypeExpr
IndexDecl     ::= "[" Ident (":" TypeExpr)? "]"

AssumeDecl    ::= "assume" Expr

GuaranteeDecl ::= "guarantee" "always" "noninterference" "(" Expr "," Expr ")"
                | "guarantee" "always" Expr

ObjectiveDecl ::= "objective" ("minimize" | "maximize") MetricExpr
MetricExpr    ::= "(" MetricSum ("," MetricSum)+ ","? ")"      (* lexicographic tuple *)
                | "(" MetricSum ")" ("+" WeightedTerm)*        (* grouped weighted sum *)
                | MetricSum
MetricSum     ::= WeightedTerm ("+" WeightedTerm)*
WeightedTerm  ::= (PosNumber "*")? Ident ("(" ExprList? ")")?

TypeExpr      ::= TypeAtom ("|" VariantDecl)*
TypeAtom      ::= "()"                                         (* shorthand for Unit *)
                | PrimitiveType
                | Ident "(" TypeList? ")"                      (* payload variant *)
                | Ident "<" TypeList ">"                       (* generic type *)
                | Ident                                        (* opaque domain type *)
VariantDecl   ::= Ident ("(" TypeList? ")")?
PrimitiveType ::= "Bool" | "Int" | "Float" | "String" | "Bytes" | "Unit"
```

### Expression Precedence (lowest to highest)

| Level | Operators | Associativity | Notes |
|---|---|---|---|
| 1 | `<=>` | Left | Logical biconditional |
| 2 | `=>` | Right | Logical implication |
| 3 | `or` | Left | Disjunction |
| 4 | `and` | Left | Conjunction |
| 5 | `not`, `!`, `eventually_<T>`, `eventually(T)` | Prefix | Negation and bounded temporal eventualities |
| 6 | `=`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `in`, `not_in` | Non-assoc | Comparisons (`=` normalizes to `==`) |
| 7 | `+`, `-` | Left | Addition, subtraction |
| 8 | `*`, `/` | Left | Multiplication, division |
| 9 | `-` | Prefix | Numeric negation |
| 10 | `f(...)`, `a[i]`, `a.b` | Left | Call, index, field projection |
| 11 | `Ident`, `Number`, `String`, `true`, `false`, `(e)`, `\|e\|`, `forall ...: e`, `exists ...: e` | Primary | Atoms, absolute value, quantifiers |

Comments use `// line comment` and `/* block comment */`.

---

## 2. Strict Mandatory Type System

As of `v0.2`, every exterior declaration must carry an explicit canonical type annotation:

1. **Boundary parameters:** Always `name: Type` (e.g., `boundary RateLimiter[c: Client, r: Resource]`). Untyped parameters (`[K, V]`) and type-first syntax (`[Client c]`) are rejected at parse time (`E_PARSE_MISSING_TYPE`).
2. **Ports:** Every port parameter must be typed (`arg: Type`). Synchronous query/RPC ports specify `-> RetType`; asynchronous fire-and-forget ports omit `-> RetType`. Contextual declaration keywords (e.g., `port`, `state`) are permitted as formal parameter names inside `port (...)`.
3. **State variables:** Always typed as `state name: Type` or indexed `state name[idx: IdxType]: Type`. When `idx` matches an in-scope typed boundary parameter (e.g., `c: Client`), `state quota[c]: Int` is accepted and its index type is resolved to `Client`; referencing an untyped out-of-scope index name is rejected (`E_UNDECLARED_INDEX_TYPE`).
4. **Secrets:** Always principal-indexed and explicitly typed: `secret token[c: Client]: Bytes` (or `secret token[c]: Bytes` when `c` is an in-scope typed boundary parameter). Unindexed secrets are rejected (`E_PARSE_SECRET_INDEX`).

### Type Kinds

- **Primitives:** `Bool`, `Int`, `Float`, `String`, `Bytes`, `Unit`
- **Built-in Generics:** `List<T>`, `Set<T>`, `Map<K, V>`, `Option<T>`, `Result<T, E>` (arbitrary user-defined generics `Name<T1, ...>` are also supported)
- **Sum / Variant Types:** `Variant1(T1, ...) | Variant2 | ...` (e.g., `Ok(Bytes) | NotFound` or `Allowed(Int) | Throttled`)
- **Named Opaque Domain Types:** Any other capitalized identifier (e.g., `Client`, `Packet`, `FsTree`). Opaque types enforce exterior type identity across composed boundaries without leaking internal representation.

### Target-Language Stub Type Mapping (`emit-stub`)

`demarca emit-stub --lang <rust|go|python>` maps every `TypeExpr` to compiling native types and intentionally omits `secret` declarations from the exterior observation interface:

| Boundary `TypeExpr` | Rust (`--lang rust`) | Go (`--lang go`) | Python (`--lang python`) |
|---|---|---|---|
| `Bool` | `bool` | `bool` | `bool` |
| `Int` | `i64` | `int64` | `int` |
| `Float` | `f64` | `float64` | `float` |
| `String` | `String` | `string` | `str` |
| `Bytes` | `Vec<u8>` | `[]byte` | `bytes` |
| `Unit` | `()` | `struct{}` | `None` |
| `List<T>` | `Vec<T>` | `[]T` | `list[T]` |
| `Set<T>` | `std::collections::BTreeSet<T>` | `map[T]struct{}` | `set[T]` |
| `Map<K, V>` | `std::collections::BTreeMap<K, V>` | `map[K]V` | `dict[K, V]` |
| `Option<T>` | `Option<T>` | `*T` | `Optional[T]` |
| `Result<T, E>` | `Result<T, E>` | `Result[T, E]` struct | `Union[T, E]` |
| `V1(T) \| V2` | `pub enum Name { V1(T), V2 }` | Sealed `interface` + variant structs | `@dataclass(frozen=True)` + `Union` |
| Opaque `DomainTy` | `pub struct DomainTy(pub String);` | `type DomainTy string` | `DomainTy = NewType("DomainTy", str)` |

---

## 3. Composition Semantics (`compose`)

A boundary may import one or more sub-boundaries from the same `.dmc` file, sibling `.dmc` files in the same directory, or `-I <dir>` include paths:

```text
boundary TokenBucket[c: Client] {
  port Allow(c: Client, cost: Int) -> Allowed(Int) | Throttled
  state tokens[c]: Int
  assume burst_cap >= 1
  guarantee always (tokens[c] >= 0)
  objective minimize check_latency_us
}

boundary MultiTenantLimiter[t: Tenant, c: Client] {
  compose TokenBucket[c] for t in ActiveTenants
  port SetQuota(t: Tenant, rate: Int) -> Bool
  state quota[t]: Int
  guarantee always (fair_isolation(t))
  objective minimize (check_latency_us, state_bytes)
}
```

Flattening rules:
- **Ports, state, secrets:** Set union by name. Identical declarations deduplicate; any arity, return-presence, indexing, value-type, or confidentiality (`secret` vs. `state`) discrepancy is rejected at compile time.
- **Compose arguments:** When `compose Target[e1, ...]` supplies arguments, their count must match `Target`'s boundary parameter count (`E_COMPOSE_ARITY`).
- **Indexed `compose Target[...] for id in Set`:** If `grounding.toml` binds `[sets] Set = ["a", "b"]`, `demarca` expands `Target` once per element (substituting `id` in assumptions and guarantees and tagging each clause's `instance` as `Target[id=a]`, `Target[id=b]`). Otherwise it records the symbolic indexed composition.
- **Assumptions & Guarantees:** Strictly conjoined across all composed boundaries; no guarantee is ever silently dropped or weakened.
- **Objectives:** If the enclosing boundary declares an `objective`, it explicitly overrides inherited sub-boundary objectives (recorded in `overridden_objectives`) while keeping all hard guarantees conjoined. If the enclosing boundary omits `objective` and two sub-boundaries declare different objectives, compilation fails (`E_AMBIGUOUS_OBJECTIVE`).

---

## 4. Temporal & Confidentiality Clauses

- **Safety:** `guarantee always phi` asserts `phi` at every observable boundary step.
- **Bounded Liveness:** `guarantee always (phi1 => eventually_T phi2)` (or `eventually(T) phi2`) asserts that whenever `phi1` holds, `phi2` holds within wall-clock bound `T`. Mixed clauses like `guarantee always (safety_ok and (req => eventually_T resp))` automatically split top-level `and` conjuncts so safety conjuncts remain subject to static contradiction checking.
- **Noninterference (2-trace hyperproperty):** `guarantee always noninterference(sec[p], view(obs))` requires that `sec` is a declared `secret` variable and `obs` references a declared `port`, `state`, or boundary parameter.

---

## 5. Canonical Formatting & Sealing

`demarca compile` emits a deterministic `canonical_contract` string (normalized types, sorted port/state/secret tables, explicit parenthesization) and hashes it with SHA-256 (`canonical_sha256`). Harnesses embed this canonical block and digest directly into agent prompts to guarantee zero prompt-vs-verifier drift.
