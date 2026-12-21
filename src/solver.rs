// Copyright (c) 2026 King Abdullah University of Science and Technology (KAUST)
// SPDX-License-Identifier: Apache-2.0

use crate::ast::{BinOp, Expr, UnaryOp};
use std::collections::{BTreeMap, HashMap};

const EPS: f64 = 1e-12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpOp {
    fn negate(self) -> Self {
        match self {
            CmpOp::Eq => CmpOp::Ne,
            CmpOp::Ne => CmpOp::Eq,
            CmpOp::Lt => CmpOp::Ge,
            CmpOp::Le => CmpOp::Gt,
            CmpOp::Gt => CmpOp::Le,
            CmpOp::Ge => CmpOp::Lt,
        }
    }

    fn flip(self) -> Self {
        match self {
            CmpOp::Eq => CmpOp::Eq,
            CmpOp::Ne => CmpOp::Ne,
            CmpOp::Lt => CmpOp::Gt,
            CmpOp::Le => CmpOp::Ge,
            CmpOp::Gt => CmpOp::Lt,
            CmpOp::Ge => CmpOp::Le,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Atom {
    Bool(String),
    /// `var <op> value` (value quantized to bits via ordered representation)
    NumCmp {
        var: String,
        op: CmpOp,
        val_bits: u64,
    },
    /// `lhs <op> rhs`
    VarCmp {
        lhs: String,
        op: CmpOp,
        rhs: String,
    },
    /// `|inner| <= bound`
    AbsLeConst {
        inner: String,
        bound_bits: u64,
    },
    /// Constant comparison evaluated immediately (e.g. `1 < 0`)
    Const(bool),
}

fn canon_f64_bits(v: f64) -> u64 {
    if v == 0.0 {
        0.0f64.to_bits()
    } else {
        v.to_bits()
    }
}

fn eval_const_num(expr: &Expr) -> Option<f64> {
    match expr {
        Expr::Number(n, _) => Some(*n),
        Expr::Unary {
            op: UnaryOp::Neg,
            expr,
        } => eval_const_num(expr).map(|v| -v),
        Expr::Abs(inner) => eval_const_num(inner).map(|v| v.abs()),
        Expr::Binary { op, lhs, rhs } => {
            let l = eval_const_num(lhs)?;
            let r = eval_const_num(rhs)?;
            match op {
                BinOp::Add => Some(l + r),
                BinOp::Sub => Some(l - r),
                BinOp::Mul => Some(l * r),
                BinOp::Div if r.abs() > EPS => Some(l / r),
                _ => None,
            }
        }
        _ => None,
    }
}

fn binop_to_cmp(op: BinOp) -> Option<CmpOp> {
    match op {
        BinOp::Eq => Some(CmpOp::Eq),
        BinOp::Ne => Some(CmpOp::Ne),
        BinOp::Lt => Some(CmpOp::Lt),
        BinOp::Le => Some(CmpOp::Le),
        BinOp::Gt => Some(CmpOp::Gt),
        BinOp::Ge => Some(CmpOp::Ge),
        _ => None,
    }
}

fn eval_cmp(l: f64, op: CmpOp, r: f64) -> bool {
    match op {
        CmpOp::Eq => (l - r).abs() <= EPS,
        CmpOp::Ne => (l - r).abs() > EPS,
        CmpOp::Lt => l < r - EPS,
        CmpOp::Le => l <= r + EPS,
        CmpOp::Gt => l > r + EPS,
        CmpOp::Ge => l >= r - EPS,
    }
}

struct CnfBuilder {
    atoms: Vec<Atom>,
    atom_map: HashMap<Atom, i32>,
    next_var: i32,
    clauses: Vec<Vec<i32>>,
}

impl CnfBuilder {
    fn new() -> Self {
        Self {
            atoms: Vec::new(),
            atom_map: HashMap::new(),
            next_var: 1,
            clauses: Vec::new(),
        }
    }

    fn intern_atom(&mut self, atom: Atom) -> i32 {
        if let Some(&v) = self.atom_map.get(&atom) {
            return v;
        }
        let v = self.next_var;
        self.next_var += 1;
        self.atoms.push(atom.clone());
        self.atom_map.insert(atom, v);
        v
    }

    fn fresh_var(&mut self) -> i32 {
        let v = self.next_var;
        self.next_var += 1;
        v
    }

    fn assert_expr(&mut self, expr: &Expr) {
        let lit = self.encode(expr);
        self.clauses.push(vec![lit]);
    }

    fn encode(&mut self, expr: &Expr) -> i32 {
        match expr {
            Expr::Bool(b) => self.intern_atom(Atom::Const(*b)),
            Expr::Unary {
                op: UnaryOp::Not,
                expr,
            } => -self.encode(expr),
            Expr::Binary {
                op: BinOp::And,
                lhs,
                rhs,
            } => {
                let a = self.encode(lhs);
                let b = self.encode(rhs);
                let z = self.fresh_var();
                // z <=> (a & b)
                self.clauses.push(vec![-z, a]);
                self.clauses.push(vec![-z, b]);
                self.clauses.push(vec![z, -a, -b]);
                z
            }
            Expr::Binary {
                op: BinOp::Or,
                lhs,
                rhs,
            } => {
                let a = self.encode(lhs);
                let b = self.encode(rhs);
                let z = self.fresh_var();
                // z <=> (a | b)
                self.clauses.push(vec![-z, a, b]);
                self.clauses.push(vec![z, -a]);
                self.clauses.push(vec![z, -b]);
                z
            }
            Expr::Binary {
                op: BinOp::Implies,
                lhs,
                rhs,
            } => {
                let a = self.encode(lhs);
                let b = self.encode(rhs);
                let z = self.fresh_var();
                // z <=> (!a | b)
                self.clauses.push(vec![-z, -a, b]);
                self.clauses.push(vec![z, a]);
                self.clauses.push(vec![z, -b]);
                z
            }
            Expr::Binary {
                op: BinOp::Iff,
                lhs,
                rhs,
            } => {
                let a = self.encode(lhs);
                let b = self.encode(rhs);
                let z = self.fresh_var();
                // z <=> (a <=> b)
                self.clauses.push(vec![-z, -a, b]);
                self.clauses.push(vec![-z, a, -b]);
                self.clauses.push(vec![z, a, b]);
                self.clauses.push(vec![z, -a, -b]);
                z
            }
            Expr::Binary { op, lhs, rhs } if binop_to_cmp(*op).is_some() => {
                let cop = binop_to_cmp(*op).unwrap();
                // Check |inner| <= c or |inner| < c
                if let Expr::Abs(inner) = lhs.as_ref() {
                    if matches!(cop, CmpOp::Le | CmpOp::Lt) {
                        if let Some(c) = eval_const_num(rhs) {
                            if (cop == CmpOp::Le && c < -EPS) || (cop == CmpOp::Lt && c <= EPS) {
                                return self.intern_atom(Atom::Const(false));
                            }
                            return self.intern_atom(Atom::AbsLeConst {
                                inner: inner.canonical(),
                                bound_bits: canon_f64_bits(c),
                            });
                        }
                    }
                }
                match (eval_const_num(lhs), eval_const_num(rhs)) {
                    (Some(l), Some(r)) => self.intern_atom(Atom::Const(eval_cmp(l, cop, r))),
                    (None, Some(r)) => self.intern_atom(Atom::NumCmp {
                        var: lhs.canonical(),
                        op: cop,
                        val_bits: canon_f64_bits(r),
                    }),
                    (Some(l), None) => self.intern_atom(Atom::NumCmp {
                        var: rhs.canonical(),
                        op: cop.flip(),
                        val_bits: canon_f64_bits(l),
                    }),
                    (None, None) => {
                        let lc = lhs.canonical();
                        let rc = rhs.canonical();
                        if lc == rc {
                            let val = matches!(cop, CmpOp::Eq | CmpOp::Le | CmpOp::Ge);
                            self.intern_atom(Atom::Const(val))
                        } else {
                            self.intern_atom(Atom::VarCmp {
                                lhs: lc,
                                op: cop,
                                rhs: rc,
                            })
                        }
                    }
                }
            }
            Expr::Binary {
                op: BinOp::In,
                lhs,
                rhs,
            } => self.intern_atom(Atom::Bool(format!(
                "in({},{})",
                lhs.canonical(),
                rhs.canonical()
            ))),
            Expr::Binary {
                op: BinOp::NotIn,
                lhs,
                rhs,
            } => {
                let v = self.intern_atom(Atom::Bool(format!(
                    "in({},{})",
                    lhs.canonical(),
                    rhs.canonical()
                )));
                -v
            }
            other => self.intern_atom(Atom::Bool(other.canonical())),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct Interval {
    lo: Option<(f64, bool)>, // (val, inclusive)
    hi: Option<(f64, bool)>, // (val, inclusive)
    neqs: Vec<f64>,
}

impl Interval {
    fn tighten_lo(&mut self, val: f64, inc: bool) {
        match self.lo {
            None => self.lo = Some((val, inc)),
            Some((cur, cur_inc)) => {
                if val > cur + EPS {
                    self.lo = Some((val, inc));
                } else if (val - cur).abs() <= EPS {
                    self.lo = Some((cur, cur_inc && inc));
                }
            }
        }
    }

    fn tighten_hi(&mut self, val: f64, inc: bool) {
        match self.hi {
            None => self.hi = Some((val, inc)),
            Some((cur, cur_inc)) => {
                if val < cur - EPS {
                    self.hi = Some((val, inc));
                } else if (val - cur).abs() <= EPS {
                    self.hi = Some((cur, cur_inc && inc));
                }
            }
        }
    }

    fn apply_cmp(&mut self, op: CmpOp, val: f64) {
        match op {
            CmpOp::Eq => {
                self.tighten_lo(val, true);
                self.tighten_hi(val, true);
            }
            CmpOp::Ne => self.neqs.push(val),
            CmpOp::Lt => self.tighten_hi(val, false),
            CmpOp::Le => self.tighten_hi(val, true),
            CmpOp::Gt => self.tighten_lo(val, false),
            CmpOp::Ge => self.tighten_lo(val, true),
        }
    }

    fn merge_from(&mut self, other: &Interval) {
        if let Some((v, inc)) = other.lo {
            self.tighten_lo(v, inc);
        }
        if let Some((v, inc)) = other.hi {
            self.tighten_hi(v, inc);
        }
        self.neqs.extend_from_slice(&other.neqs);
    }

    fn is_non_empty(&self) -> bool {
        if let (Some((l, l_inc)), Some((h, h_inc))) = (self.lo, self.hi) {
            if l > h + EPS {
                return false;
            }
            if (l - h).abs() <= EPS {
                if !l_inc || !h_inc {
                    return false;
                }
                for &neq in &self.neqs {
                    if (neq - l).abs() <= EPS {
                        return false;
                    }
                }
            }
        }
        true
    }
}

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }
    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }
    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[ra] = rb;
        }
    }
}

fn theory_consistent<'a>(atoms: &'a [Atom], assignment: &[Option<bool>]) -> bool {
    let mut var_ids: HashMap<&'a str, usize> = HashMap::new();
    let mut get_id = |name: &'a str| -> usize {
        let next = var_ids.len();
        *var_ids.entry(name).or_insert(next)
    };

    let mut num_cmps: Vec<(usize, CmpOp, f64)> = Vec::new();
    let mut var_eqs: Vec<(usize, usize)> = Vec::new();
    let mut var_neqs: Vec<(usize, usize)> = Vec::new();
    // Directed edge (u, v, strict) meaning u <= v (or u < v if strict)
    let mut var_orders: Vec<(usize, usize, bool)> = Vec::new();

    for (idx, atom) in atoms.iter().enumerate() {
        let Some(val) = assignment[idx + 1] else {
            continue;
        };
        match atom {
            Atom::Const(b) => {
                if val != *b {
                    return false;
                }
            }
            Atom::Bool(_) => {}
            Atom::AbsLeConst { bound_bits, .. } => {
                let bound = f64::from_bits(*bound_bits);
                if val && bound < -EPS {
                    return false;
                }
            }
            Atom::NumCmp { var, op, val_bits } => {
                let eff_op = if val { *op } else { op.negate() };
                let id = get_id(var.as_str());
                num_cmps.push((id, eff_op, f64::from_bits(*val_bits)));
            }
            Atom::VarCmp { lhs, op, rhs } => {
                let eff_op = if val { *op } else { op.negate() };
                let l = get_id(lhs.as_str());
                let r = get_id(rhs.as_str());
                match eff_op {
                    CmpOp::Eq => var_eqs.push((l, r)),
                    CmpOp::Ne => var_neqs.push((l, r)),
                    CmpOp::Lt => var_orders.push((l, r, true)),
                    CmpOp::Le => var_orders.push((l, r, false)),
                    CmpOp::Gt => var_orders.push((r, l, true)),
                    CmpOp::Ge => var_orders.push((r, l, false)),
                }
            }
        }
    }

    let n = var_ids.len();
    if n == 0 {
        return true;
    }

    let mut uf = UnionFind::new(n);
    for &(a, b) in &var_eqs {
        uf.union(a, b);
    }

    // Check x == y vs x != y
    for &(a, b) in &var_neqs {
        if uf.find(a) == uf.find(b) {
            return false;
        }
    }

    let mut intervals: BTreeMap<usize, Interval> = BTreeMap::new();
    for &(id, op, v) in &num_cmps {
        let rep = uf.find(id);
        intervals.entry(rep).or_default().apply_cmp(op, v);
    }

    for iv in intervals.values() {
        if !iv.is_non_empty() {
            return false;
        }
    }

    if !var_orders.is_empty() {
        // Check order graph over equivalence class reps:
        // 1. No self-strict edge (x < x)
        // 2. Propagate numeric intervals along u <= v / u < v and detect strict cycles
        let mut edges: Vec<(usize, usize, bool)> = Vec::new();
        for &(u, v, strict) in &var_orders {
            let ru = uf.find(u);
            let rv = uf.find(v);
            if ru == rv && strict {
                return false;
            }
            edges.push((ru, rv, strict));
        }

        // Iterative bound propagation (fixed point, at most n+1 rounds)
        for _ in 0..=n {
            let mut changed = false;
            for &(u, v, strict) in &edges {
                let u_lo = intervals.get(&u).and_then(|iv| iv.lo);
                if let Some((l, l_inc)) = u_lo {
                    let new_inc = l_inc && !strict;
                    let v_iv = intervals.entry(v).or_default();
                    let before = v_iv.lo;
                    v_iv.tighten_lo(l, new_inc);
                    if !v_iv.is_non_empty() {
                        return false;
                    }
                    if v_iv.lo != before {
                        changed = true;
                    }
                }
                let v_hi = intervals.get(&v).and_then(|iv| iv.hi);
                if let Some((h, h_inc)) = v_hi {
                    let new_inc = h_inc && !strict;
                    let u_iv = intervals.entry(u).or_default();
                    let before = u_iv.hi;
                    u_iv.tighten_hi(h, new_inc);
                    if !u_iv.is_non_empty() {
                        return false;
                    }
                    if u_iv.hi != before {
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }

        // Strict cycle detection via reachability: if u -> v (strict) and v reaches u, conflict!
        let mut adj: HashMap<usize, Vec<usize>> = HashMap::new();
        for &(u, v, _) in &edges {
            adj.entry(u).or_default().push(v);
        }
        for &(u, v, strict) in &edges {
            if !strict {
                continue;
            }
            // BFS from v to see if u is reachable
            let mut visited = vec![false; n];
            let mut stack = vec![v];
            visited[v] = true;
            while let Some(cur) = stack.pop() {
                if cur == u {
                    return false;
                }
                if let Some(nexts) = adj.get(&cur) {
                    for &nx in nexts {
                        if !visited[nx] {
                            visited[nx] = true;
                            stack.push(nx);
                        }
                    }
                }
            }
        }

        // Merge intervals if u <= v and v <= u
        for &(u, v, strict) in &edges {
            if strict {
                continue;
            }
            // Check if v reaches u
            let mut visited = vec![false; n];
            let mut stack = vec![v];
            visited[v] = true;
            let mut back = false;
            while let Some(cur) = stack.pop() {
                if cur == u {
                    back = true;
                    break;
                }
                if let Some(nexts) = adj.get(&cur) {
                    for &nx in nexts {
                        if !visited[nx] {
                            visited[nx] = true;
                            stack.push(nx);
                        }
                    }
                }
            }
            if back {
                // u == v implied; check against var_neqs and merged interval
                for &(na, nb) in &var_neqs {
                    let rna = uf.find(na);
                    let rnb = uf.find(nb);
                    if (rna == u && rnb == v) || (rna == v && rnb == u) {
                        return false;
                    }
                }
                let mut merged = intervals.get(&u).cloned().unwrap_or_default();
                if let Some(other) = intervals.get(&v) {
                    merged.merge_from(other);
                }
                if !merged.is_non_empty() {
                    return false;
                }
            }
        }
    }

    true
}

fn eval_lit(lit: i32, assignment: &[Option<bool>]) -> Option<bool> {
    let var = lit.unsigned_abs() as usize;
    assignment[var].map(|b| if lit > 0 { b } else { !b })
}

fn dpll(
    clauses: &[Vec<i32>],
    atoms: &[Atom],
    assignment: &mut [Option<bool>],
    steps: &mut usize,
) -> bool {
    *steps += 1;
    // Guard against pathological blowup; sound fallback returns SAT (unknown) only if exceeded
    if *steps > 200_000 {
        return true;
    }

    // Unit propagation loop
    let mut trail: Vec<usize> = Vec::new();
    loop {
        let mut propagated = false;
        for clause in clauses {
            let mut sat = false;
            let mut unassigned_lit = None;
            let mut unassigned_count = 0usize;
            for &lit in clause {
                match eval_lit(lit, assignment) {
                    Some(true) => {
                        sat = true;
                        break;
                    }
                    Some(false) => {}
                    None => {
                        unassigned_lit = Some(lit);
                        unassigned_count += 1;
                    }
                }
            }
            if sat {
                continue;
            }
            if unassigned_count == 0 {
                for v in trail {
                    assignment[v] = None;
                }
                return false;
            }
            if unassigned_count == 1 {
                let lit = unassigned_lit.unwrap();
                let var = lit.unsigned_abs() as usize;
                assignment[var] = Some(lit > 0);
                trail.push(var);
                propagated = true;
            }
        }
        if !propagated {
            break;
        }
        if !theory_consistent(atoms, assignment) {
            for v in trail {
                assignment[v] = None;
            }
            return false;
        }
    }

    if !theory_consistent(atoms, assignment) {
        for v in trail {
            assignment[v] = None;
        }
        return false;
    }

    // Find first unassigned variable occurring in an unsatisfied clause
    let mut branch_var = None;
    'outer: for clause in clauses {
        let mut sat = false;
        let mut first_unassigned = None;
        for &lit in clause {
            match eval_lit(lit, assignment) {
                Some(true) => {
                    sat = true;
                    break;
                }
                Some(false) => {}
                None => {
                    if first_unassigned.is_none() {
                        first_unassigned = Some(lit.unsigned_abs() as usize);
                    }
                }
            }
        }
        if !sat {
            if let Some(v) = first_unassigned {
                branch_var = Some(v);
                break 'outer;
            }
        }
    }

    let Some(var) = branch_var else {
        // All clauses satisfied and theory consistent!
        return true;
    };

    // Try true then false
    assignment[var] = Some(true);
    if dpll(clauses, atoms, assignment, steps) {
        return true;
    }
    assignment[var] = Some(false);
    if dpll(clauses, atoms, assignment, steps) {
        return true;
    }

    assignment[var] = None;
    for v in trail {
        assignment[v] = None;
    }
    false
}

/// Returns `true` if the conjunction of `exprs` is satisfiable under propositional + interval arithmetic logic.
pub fn is_satisfiable(exprs: &[&Expr]) -> bool {
    let mut builder = CnfBuilder::new();
    for expr in exprs {
        builder.assert_expr(expr);
    }
    let mut assignment = vec![None; builder.next_var as usize];
    let mut steps = 0usize;
    dpll(
        &builder.clauses,
        &builder.atoms,
        &mut assignment,
        &mut steps,
    )
}

/// Given an unsatisfiable slice of formulas, returns indices of a minimal unsatisfiable subset (MUS).
pub fn find_mus(exprs: &[&Expr]) -> Vec<usize> {
    if exprs.is_empty() || is_satisfiable(exprs) {
        return Vec::new();
    }
    let mut active: Vec<usize> = (0..exprs.len()).collect();
    let mut i = 0usize;
    while i < active.len() {
        let mut trial = Vec::with_capacity(active.len() - 1);
        for (pos, &idx) in active.iter().enumerate() {
            if pos != i {
                trial.push(exprs[idx]);
            }
        }
        if !is_satisfiable(&trial) {
            active.remove(i);
        } else {
            i += 1;
        }
    }
    active
}
