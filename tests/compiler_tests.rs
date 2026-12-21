// Copyright (c) 2026 King Abdullah University of Science and Technology (KAUST)
// SPDX-License-Identifier: Apache-2.0

use demarca::compose::check_and_flatten_from_str;
use demarca::ir::ObjectiveKind;
use demarca::stub::StubLang;
use demarca::{check_and_compile_str, emit_stub_from_str};
use std::process::Command;

// ---------------------------------------------------------------------------
// Positive tests: strict typed grammar, compose, indexed compose, IR, stubs
// ---------------------------------------------------------------------------

#[test]
fn positive_full_typed_bnf_features() {
    let src = r#"
// Line comment
/* Block comment
   spanning multiple lines */
boundary MoEMegakernel[b: Batch, l: Int] {
  port Run(b: Batch, tokens: List<Int>, weights: Bytes) -> List<Float>
  port Reset(b: Batch)
  state active_weights: Bytes, cache_line[l]: Int
  secret model_key[b]: Bytes
  assume tensor_core_align and batch_size >= 1 and batch_size <= 64
  guarantee always (|Run(b, tokens, weights) - Ref(tokens, weights)| <= eps)
  guarantee always (latency(Run) <= 50 and not overflow_detected)
  guarantee always (req_received(b) => eventually_T req_completed(b))
  guarantee always (req_received(b) => eventually(T2) ack_sent(b))
  guarantee always noninterference(model_key[b], view(Run))
  objective minimize (latency(Run) + 2.5 * memory_bytes)
}
"#;
    let grounding = r#"
[meta]
experiment = "moe"

[assumes.tensor_core_align]
description = "Tensor core alignment"

[assumes.batch_size]
description = "Batch size"

[guarantees.Ref]
description = "Reference FP32 logits"

[guarantees.latency]
description = "Kernel latency bound"

[guarantees.overflow_detected]
description = "Numerical overflow check"

[guarantees.req_received]
description = "Request arrival"

[guarantees.req_completed]
description = "Request completion"

[guarantees.ack_sent]
description = "Ack emitted"

[guarantees.noninterference]
description = "Secret model key noninterference"

[objectives.latency]
description = "Kernel latency metric"

[objectives.memory_bytes]
description = "Peak scratchpad memory"
"#;
    let ir = check_and_compile_str("moe.dmc", src, None, Some(("grounding.toml", grounding)))
        .expect("valid full typed BNF contract should compile");

    assert_eq!(ir.schema_version, "2.0");
    assert_eq!(ir.boundary.name, "MoEMegakernel");
    assert_eq!(ir.boundary.params.len(), 2);
    assert_eq!(ir.boundary.params[0].type_canonical, "Batch");
    assert_eq!(ir.boundary.params[1].type_canonical, "Int");
    assert_eq!(ir.ports.len(), 2);
    let run_port = ir.ports.iter().find(|p| p.name == "Run").expect("Run port");
    assert_eq!(run_port.params.len(), 3);
    assert_eq!(run_port.params[1].type_canonical, "List<Int>");
    assert_eq!(
        run_port.return_type_canonical.as_deref(),
        Some("List<Float>")
    );
    assert_eq!(ir.state.len(), 2);
    assert_eq!(ir.secrets.len(), 1);
    assert_eq!(ir.assumes.len(), 1);
    assert_eq!(ir.guarantees.len(), 5);
    assert_eq!(ir.canonical_sha256.len(), 64);

    let obj = ir.objective.expect("objective present");
    assert_eq!(obj.kind, ObjectiveKind::WeightedSum);
    assert_eq!(obj.terms.len(), 2);
    assert!((obj.terms[0].weight - 1.0).abs() < 1e-9);
    assert!((obj.terms[1].weight - 2.5).abs() < 1e-9);
}

#[test]
fn positive_compose_flattening_and_objective_override() {
    let src = r#"
boundary SubA[n: Node] {
  port Send(n: Node, pkt: Packet)
  state queue[n]: List<Packet>
  assume bounded_queue(n)
  guarantee always (no_drop(n))
  objective minimize latency_ms
}

boundary SubB[n: Node] {
  port Recv(n: Node) -> Option<Packet>
  state stats[n]: Map<String, Int>
  assume reliable_clock(n)
  guarantee always (ordered_delivery(n))
  objective maximize throughput_ops
}

boundary Enclosing[n: Node] {
  compose SubA[n]
  compose SubB[n]
  port Flush(n: Node) -> Bool
  guarantee always (end_to_end_ok(n))
  objective minimize (latency_ms, mem_bytes)
}
"#;
    let flat = check_and_flatten_from_str("comp.dmc", src, Some("Enclosing"), None)
        .expect("enclosing objective should override sub-boundary objectives");
    assert_eq!(flat.ports.len(), 3);
    assert_eq!(flat.states.len(), 2);
    assert_eq!(flat.assumes.len(), 2);
    assert_eq!(flat.guarantees.len(), 3);
    let obj = flat.objective.expect("composite objective present");
    assert_eq!(obj.source_boundary, "Enclosing");
    assert_eq!(obj.overridden_objectives.len(), 2);
}

#[test]
fn positive_indexed_compose_expansion_with_grounding_sets() {
    let src = r#"
boundary Domain[dom: DomainId] {
  port Send(dom: DomainId, pkt: Packet)
  state live[dom]: Bool
  assume bounded_mem(dom)
  guarantee always (loop_free(dom))
}

boundary Fleet[dom: DomainId] {
  compose Domain[dom] for dom in CapableDomains
  port EdgeRelay(dom: DomainId, frame: Bytes) -> List<Action>
  guarantee always (edge_ok(dom))
}
"#;
    let grounding = r#"
[sets]
CapableDomains = ["as1", "as3"]

[assumes.bounded_mem]
description = "Bounded memory"

[guarantees.loop_free]
description = "Loop freedom"

[guarantees.edge_ok]
description = "Edge relay ok"
"#;
    let ir = check_and_compile_str("fleet.dmc", src, Some("Fleet"), Some(("g.toml", grounding)))
        .expect("indexed compose should expand cleanly");

    assert_eq!(ir.compose_lineage.len(), 1);
    assert_eq!(
        ir.compose_lineage[0].expanded_elements.as_deref(),
        Some(&["as1".to_string(), "as3".to_string()][..])
    );
    assert_eq!(ir.guarantees.len(), 3);
    assert_eq!(
        ir.guarantees[0].instance.as_deref(),
        Some("Domain[dom=as1]")
    );
    assert_eq!(
        ir.guarantees[1].instance.as_deref(),
        Some("Domain[dom=as3]")
    );
    assert!(ir.guarantees[0].canonical_text.contains("as1"));
    assert!(ir.guarantees[1].canonical_text.contains("as3"));
}

#[test]
fn positive_sum_types_generics_and_native_stub_compilation() {
    let src = r#"
boundary TypedCache[n: Node] {
  port Get(n: Node, key: String) -> Ok(Bytes) | NotFound
  port Put(n: Node, key: String, val: Bytes, ttl_ms: Option<Int>) -> Stored(Int) | Conflict
  port BatchKeys(n: Node) -> Set<String>
  port Commit(n: Node) -> Result<Unit, StoreError>
  port Notify(n: Node, ref: String)
  state entries[n]: Map<String, Bytes>, hit_rate: Float
  secret auth_token[n]: Bytes
  assume net_ok
  guarantee always (linearizable)
}
"#;
    let rs = emit_stub_from_str("cache.dmc", src, None, StubLang::Rust).unwrap();
    assert!(rs.contains("pub struct Node(pub String);"));
    assert!(rs.contains("pub enum GetResult {"));
    assert!(rs.contains("Ok(Vec<u8>),"));
    assert!(rs.contains("NotFound,"));
    assert!(rs.contains("pub enum PutResult {"));
    assert!(rs.contains("fn batch_keys(&mut self, n: Node) -> std::collections::BTreeSet<String>;"));
    assert!(rs.contains("fn commit(&mut self, n: Node) -> Result<(), StoreError>;"));
    assert!(rs.contains("fn notify(&mut self, n: Node, ref_arg: String);"));
    assert!(rs.contains(
        "fn observe_entries(&self, n: Node) -> std::collections::BTreeMap<String, Vec<u8>>;"
    ));
    assert!(!rs.contains("observe_auth_token"));

    let go = emit_stub_from_str("cache.dmc", src, None, StubLang::Go).unwrap();
    assert!(go.contains("type Node string"));
    assert!(go.contains("type GetResult interface"));
    assert!(go.contains("type GetResultOk struct"));
    assert!(go.contains("type GetResultNotFound struct{}"));
    assert!(go.contains("type Result[T any, E any] struct"));
    assert!(go.contains("BatchKeys(n Node) map[string]struct{}"));
    assert!(go.contains("ObserveEntries(n Node) map[string][]byte"));
    assert!(!go.contains("ObserveAuthToken"));

    let py = emit_stub_from_str("cache.dmc", src, None, StubLang::Python).unwrap();
    assert!(py.contains("Node = NewType(\"Node\", str)"));
    assert!(py.contains("class GetResult_Ok:"));
    assert!(py.contains("GetResult = Union[GetResult_Ok, GetResult_NotFound]"));
    assert!(py.contains("def batch_keys(self, n: Node) -> set[str]:"));
    assert!(py.contains("def observe_entries(self, n: Node) -> dict[str, bytes]:"));
    assert!(!py.contains("observe_auth_token"));

    // Verify all 3 emitted stubs actually compile with rustc, go build/vet, and py_compile!
    let tmp = std::env::temp_dir().join(format!("demarca_stub_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // 1. Rust stub via rustc
    let rs_path = tmp.join("cache_stub.rs");
    let rlib_path = tmp.join("libcache_stub.rlib");
    std::fs::write(&rs_path, &rs).unwrap();
    let rustc_out = Command::new("rustc")
        .args([
            "--crate-type",
            "lib",
            rs_path.to_str().unwrap(),
            "-o",
            rlib_path.to_str().unwrap(),
        ])
        .output()
        .expect("rustc must be available");
    assert!(
        rustc_out.status.success(),
        "rustc failed on emitted Rust stub:\n{}",
        String::from_utf8_lossy(&rustc_out.stderr)
    );

    // 2. Go stub via go vet & go build
    let go_dir = tmp.join("gostub");
    std::fs::create_dir_all(&go_dir).unwrap();
    std::fs::write(go_dir.join("go.mod"), "module stubcheck\n\ngo 1.21\n").unwrap();
    std::fs::write(go_dir.join("cache_stub.go"), &go).unwrap();
    let go_vet = Command::new("go")
        .args(["vet", "./..."])
        .current_dir(&go_dir)
        .output()
        .expect("go must be available");
    assert!(
        go_vet.status.success(),
        "go vet failed on emitted Go stub:\n{}",
        String::from_utf8_lossy(&go_vet.stderr)
    );
    let go_bld = Command::new("go")
        .args(["build", "./..."])
        .current_dir(&go_dir)
        .output()
        .expect("go must be available");
    assert!(
        go_bld.status.success(),
        "go build failed on emitted Go stub:\n{}",
        String::from_utf8_lossy(&go_bld.stderr)
    );

    // 3. Python stub via py_compile
    let py_path = tmp.join("cache_stub.py");
    std::fs::write(&py_path, &py).unwrap();
    let py_out = Command::new("python3")
        .args(["-m", "py_compile", py_path.to_str().unwrap()])
        .output()
        .expect("python3 must be available");
    assert!(
        py_out.status.success(),
        "py_compile failed on emitted Python stub:\n{}",
        String::from_utf8_lossy(&py_out.stderr)
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// Negative tests: strict mandatory types + ALL Appendix A.3 conflict classes
// ---------------------------------------------------------------------------

#[test]
fn negative_strict_typing_rejects_untyped_declarations() {
    // Untyped boundary param [K, V]
    let e1 =
        check_and_flatten_from_str("u1.dmc", "boundary A[K, V] { port P(x: Int) }", None, None)
            .expect_err("untyped boundary params must be rejected");
    assert!(
        e1.iter().any(|d| d.code == "E_PARSE_MISSING_TYPE"),
        "got: {:?}",
        e1
    );

    // Old type-first boundary param [Thread t]
    let e2 = check_and_flatten_from_str(
        "u2.dmc",
        "boundary A[Thread t] { port P(t: Thread) }",
        None,
        None,
    )
    .expect_err("type-first boundary params must be rejected");
    assert!(
        e2.iter().any(|d| d.code == "E_PARSE_MISSING_TYPE"),
        "got: {:?}",
        e2
    );

    // Untyped port parameter
    let e3 = check_and_flatten_from_str(
        "u3.dmc",
        "boundary A[n: Node] { port P(n, x: Int) }",
        None,
        None,
    )
    .expect_err("untyped port param must be rejected");
    assert!(
        e3.iter().any(|d| d.code == "E_PARSE_MISSING_TYPE"),
        "got: {:?}",
        e3
    );

    // Untyped state
    let e4 =
        check_and_flatten_from_str("u4.dmc", "boundary A[n: Node] { state count }", None, None)
            .expect_err("untyped state must be rejected");
    assert!(
        e4.iter().any(|d| d.code == "E_PARSE_MISSING_TYPE"),
        "got: {:?}",
        e4
    );

    // Untyped index variable not in boundary params
    let e5 = check_and_flatten_from_str(
        "u5.dmc",
        "boundary A[n: Node] { state table[unknown_idx]: Int }",
        None,
        None,
    )
    .expect_err("undeclared index type must be rejected");
    assert!(
        e5.iter().any(|d| d.code == "E_UNDECLARED_INDEX_TYPE"),
        "got: {:?}",
        e5
    );
}

#[test]
fn negative_compose_arity_mismatch() {
    let src = r#"
boundary Sub[a: Node, b: Link] {
  port Ping(a: Node)
}
boundary Outer[a: Node] {
  compose Sub[a]
  guarantee always (ok)
}
"#;
    let errs = check_and_flatten_from_str("comp_arity.dmc", src, Some("Outer"), None)
        .expect_err("compose argument count mismatch must be rejected");
    assert!(
        errs.iter().any(|e| e.code == "E_COMPOSE_ARITY"),
        "got: {:?}",
        errs
    );
}

#[test]
fn negative_1_port_signature_arity_and_type_mismatches() {
    // Arity clash
    let src_arity = r#"
boundary A {
  port Send(s: Switch, d: Dest) -> Bool
  guarantee always (p_a)
}
boundary B {
  compose A
  port Send(s: Switch, d: Dest, pkt: Packet) -> Bool
  guarantee always (p_b)
}
"#;
    let errs = check_and_flatten_from_str("port_clash.dmc", src_arity, Some("B"), None)
        .expect_err("port arity mismatch must be rejected");
    assert!(
        errs.iter().any(|e| e.code == "E_PORT_CLASH"),
        "got: {:?}",
        errs
    );

    // Return presence clash
    let src_ret_pres = r#"
boundary A {
  port Ping(x: Int)
  guarantee always (p_a)
}
boundary B {
  compose A
  port Ping(x: Int) -> Bool
  guarantee always (p_b)
}
"#;
    let errs_rp = check_and_flatten_from_str("port_rp.dmc", src_ret_pres, Some("B"), None)
        .expect_err("port return presence mismatch must be rejected");
    assert!(
        errs_rp.iter().any(|e| e.code == "E_PORT_CLASH"),
        "got: {:?}",
        errs_rp
    );

    // Same name & arity, different parameter type -> E_PORT_TYPE_CLASH
    let src_arg_ty = r#"
boundary A {
  port Send(s: Switch, payload: Bytes) -> Bool
  guarantee always (p_a)
}
boundary B {
  compose A
  port Send(s: Switch, payload: String) -> Bool
  guarantee always (p_b)
}
"#;
    let errs_at = check_and_flatten_from_str("port_arg_ty.dmc", src_arg_ty, Some("B"), None)
        .expect_err("port parameter type mismatch must be rejected");
    assert!(
        errs_at.iter().any(|e| e.code == "E_PORT_TYPE_CLASH"),
        "got: {:?}",
        errs_at
    );

    // Same name & arity, different return type -> E_PORT_TYPE_CLASH
    let src_ret_ty = r#"
boundary A {
  port Lookup(key: String) -> Ok(Bytes) | NotFound
  guarantee always (p_a)
}
boundary B {
  compose A
  port Lookup(key: String) -> Ok(String) | NotFound
  guarantee always (p_b)
}
"#;
    let errs_rt = check_and_flatten_from_str("port_ret_ty.dmc", src_ret_ty, Some("B"), None)
        .expect_err("port return type mismatch must be rejected");
    assert!(
        errs_rt.iter().any(|e| e.code == "E_PORT_TYPE_CLASH"),
        "got: {:?}",
        errs_rt
    );
}

#[test]
fn negative_1c_state_and_secret_type_clashes() {
    let src_state = r#"
boundary A {
  state counter: Int
}
boundary B {
  compose A
  state counter: Float
}
"#;
    let errs = check_and_flatten_from_str("state_ty.dmc", src_state, Some("B"), None)
        .expect_err("state type mismatch must be rejected");
    assert!(
        errs.iter().any(|e| e.code == "E_STATE_TYPE_CLASH"),
        "got: {:?}",
        errs
    );

    let src_secret = r#"
boundary A[dom: Domain] {
  secret key[dom]: Bytes
}
boundary B[dom: Domain] {
  compose A[dom]
  secret key[dom]: String
}
"#;
    let errs_sec = check_and_flatten_from_str("sec_ty.dmc", src_secret, Some("B"), None)
        .expect_err("secret type mismatch must be rejected");
    assert!(
        errs_sec.iter().any(|e| e.code == "E_SECRET_TYPE_CLASH"),
        "got: {:?}",
        errs_sec
    );
}

#[test]
fn negative_2_secret_vs_public_state_clash() {
    let src = r#"
boundary PrivateDomain[dom: Domain] {
  port Send(dom: Domain, pkt: Packet)
  secret routing_policy[dom]: Bytes
  guarantee always noninterference(routing_policy[dom], view(Send))
}
boundary LeakyComposite[dom: Domain] {
  compose PrivateDomain[dom]
  state routing_policy[dom]: Bytes
  guarantee always (policy_valid)
}
"#;
    let errs = check_and_flatten_from_str("secret_clash.dmc", src, Some("LeakyComposite"), None)
        .expect_err("secret vs public state clash must be rejected");
    assert!(
        errs.iter().any(|e| e.code == "E_SECRET_STATE_CLASH"),
        "got: {:?}",
        errs
    );
}

#[test]
fn negative_3_cyclic_compose() {
    let src = r#"
boundary Alpha {
  compose Beta
  port P1(x: Int)
}
boundary Beta {
  compose Alpha
  port P2(x: Int)
}
"#;
    let errs = check_and_flatten_from_str("cycle.dmc", src, Some("Alpha"), None)
        .expect_err("cyclic compose must be rejected");
    assert!(
        errs.iter().any(|e| e.code == "E_CYCLIC_COMPOSE"),
        "got: {:?}",
        errs
    );
}

#[test]
fn negative_4_missing_grounding_and_wrong_kind() {
    let src = r#"
boundary GroundTest {
  port Op(x: Int) -> Int
  assume env_ok
  guarantee always (safety_ok and latency_ms <= 10)
  objective minimize safety_ok
}
"#;
    let grounding = r#"
[assumes.env_ok]
description = "env ok"

[guarantees.safety_ok]
description = "safety predicate (NOT an objective metric!)"

[objectives.latency_ms]
description = "metric bound only as objective, not guarantee"
"#;
    let errs = check_and_compile_str(
        "ground.dmc",
        src,
        None,
        Some(("bad_grounding.toml", grounding)),
    )
    .expect_err("grounding kind mismatch must be rejected");
    assert!(
        errs.iter().any(|e| e.code == "E_GROUNDING_KIND_MISMATCH"),
        "got: {:?}",
        errs
    );

    let missing_grounding = r#"
[assumes.env_ok]
description = "env ok"
"#;
    let errs2 = check_and_compile_str(
        "ground.dmc",
        src,
        None,
        Some(("missing.toml", missing_grounding)),
    )
    .expect_err("missing grounding binding must be rejected");
    assert!(
        errs2.iter().any(|e| e.code == "E_UNGROUNDED_SYMBOL"),
        "got: {:?}",
        errs2
    );
}

#[test]
fn negative_4b_undeclared_noninterference_references() {
    let src = r#"
boundary BadNI[x: Principal] {
  port Emit(x: Principal)
  secret tok[x]: Bytes
  guarantee always noninterference(tok[x], view(undeclared_port))
}
"#;
    let errs = check_and_flatten_from_str("bad_ni.dmc", src, None, None)
        .expect_err("undeclared view in noninterference must be rejected");
    assert!(
        errs.iter().any(|e| e.code == "E_NONINTERFERENCE_VIEW"),
        "got: {:?}",
        errs
    );
}

#[test]
fn negative_5_unsatisfiable_combined_assumes_boolean_and_numeric() {
    let src_bool = r#"
boundary A {
  assume synchronous_links
  guarantee always (ok_a)
}
boundary B {
  compose A
  assume !synchronous_links
  guarantee always (ok_b)
}
"#;
    let errs_bool = check_and_flatten_from_str("unsat_assume_bool.dmc", src_bool, Some("B"), None)
        .expect_err("boolean unsatisfiable assumes must be rejected");
    assert!(
        errs_bool.iter().any(|e| e.code == "E_UNSAT_ASSUMES"),
        "got: {:?}",
        errs_bool
    );

    let src_num = r#"
boundary A {
  state replicas: Int
  assume replicas >= 5
  guarantee always (ok_a)
}
boundary B {
  compose A
  assume replicas <= 2
  guarantee always (ok_b)
}
"#;
    let errs_num = check_and_flatten_from_str("unsat_assume_num.dmc", src_num, Some("B"), None)
        .expect_err("numeric unsatisfiable assumes must be rejected");
    assert!(
        errs_num.iter().any(|e| e.code == "E_UNSAT_ASSUMES"),
        "got: {:?}",
        errs_num
    );
}

#[test]
fn negative_6_contradictory_composed_guarantees_boolean_and_numeric() {
    let src_bool = r#"
boundary SafeBox {
  guarantee always (host_unchanged)
}
boundary ConflictingBox {
  compose SafeBox
  guarantee always (!host_unchanged)
}
"#;
    let errs_bool =
        check_and_flatten_from_str("contra_bool.dmc", src_bool, Some("ConflictingBox"), None)
            .expect_err("boolean contradictory guarantees must be rejected");
    assert!(
        errs_bool
            .iter()
            .any(|e| e.code == "E_CONTRADICTORY_GUARANTEES"),
        "got: {:?}",
        errs_bool
    );

    let src_num = r#"
boundary FastBox {
  state latency: Float
  guarantee always (latency <= 1)
}
boundary SlowBox {
  compose FastBox
  guarantee always (latency >= 5)
}
"#;
    let errs_num = check_and_flatten_from_str("contra_num.dmc", src_num, Some("SlowBox"), None)
        .expect_err("numeric contradictory guarantees must be rejected");
    assert!(
        errs_num
            .iter()
            .any(|e| e.code == "E_CONTRADICTORY_GUARANTEES"),
        "got: {:?}",
        errs_num
    );

    let src_impl = r#"
boundary ImplA {
  assume fault_occurs
  guarantee always (fault_occurs => recover_ok)
}
boundary ImplB {
  compose ImplA
  guarantee always (fault_occurs => not recover_ok)
}
"#;
    let errs_impl = check_and_flatten_from_str("contra_impl.dmc", src_impl, Some("ImplB"), None)
        .expect_err("conflicting implications under shared assumption must be rejected");
    assert!(
        errs_impl
            .iter()
            .any(|e| e.code == "E_CONTRADICTORY_GUARANTEES"),
        "got: {:?}",
        errs_impl
    );
}

#[test]
fn negative_6b_strict_bound_and_transitive_var_contradictions() {
    let src_strict = r#"
boundary Strict {
  state x: Int
  guarantee always (x < 5)
  guarantee always (x >= 5)
}
"#;
    let errs = check_and_flatten_from_str("strict.dmc", src_strict, None, None)
        .expect_err("x < 5 and x >= 5 must be rejected");
    assert!(errs.iter().any(|e| e.code == "E_CONTRADICTORY_GUARANTEES"));

    let src_trans = r#"
boundary Trans {
  state x: Int, y: Int
  guarantee always (x == y)
  guarantee always (x <= 1)
  guarantee always (y >= 5)
}
"#;
    let errs2 = check_and_flatten_from_str("trans.dmc", src_trans, None, None)
        .expect_err("x == y with x <= 1 and y >= 5 must be rejected");
    assert!(errs2.iter().any(|e| e.code == "E_CONTRADICTORY_GUARANTEES"));

    let src_abs = r#"
boundary NegAbs {
  state a: Float, b: Float
  guarantee always (|a - b| <= -0.5)
}
"#;
    let errs3 = check_and_flatten_from_str("abs.dmc", src_abs, None, None)
        .expect_err("|a - b| <= -0.5 must be rejected");
    assert!(errs3.iter().any(|e| e.code == "E_CONTRADICTORY_GUARANTEES"));

    let src_live = r#"
boundary LiveContra {
  assume req_arrived
  guarantee always (!req_served)
  guarantee always (req_arrived => eventually_T req_served)
}
"#;
    let errs4 = check_and_flatten_from_str("live.dmc", src_live, None, None)
        .expect_err("liveness target contradicted by safety must be rejected");
    assert!(errs4.iter().any(|e| e.code == "E_CONTRADICTORY_GUARANTEES"));
}

#[test]
fn negative_7_ambiguous_inherited_objective_without_override() {
    let src = r#"
boundary FastPlane {
  port Forward(pkt: Packet)
  guarantee always (delivered)
  objective minimize latency_ms
}
boundary SmallPlane {
  port Control(msg: Bytes)
  guarantee always (converged)
  objective minimize state_bytes
}
boundary AmbiguousComposite {
  compose FastPlane
  compose SmallPlane
  guarantee always (joint_ok)
}
"#;
    let errs = check_and_flatten_from_str("ambig_obj.dmc", src, Some("AmbiguousComposite"), None)
        .expect_err("ambiguous inherited objective without enclosing override must be rejected");
    assert!(
        errs.iter().any(|e| e.code == "E_AMBIGUOUS_OBJECTIVE"),
        "got: {:?}",
        errs
    );
}
