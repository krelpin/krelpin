use crate::borrow_set::{BorrowIndex, BorrowSet, RefOriginAnalysis, RefOriginState};
use crate::cfg::{BasicBlockId, CfgBody, CfgStmt, Location};
use crate::place::LocalId;
use std::collections::{HashSet, VecDeque};

pub(crate) struct LivenessAnalysis {
    pub live_before_stmt: Vec<Vec<Vec<bool>>>,
    pub live_after_stmt: Vec<Vec<Vec<bool>>>,
}

impl LivenessAnalysis {
    pub(crate) fn compute(body: &CfgBody) -> Self {
        let num_locals = body.locals.len();
        let num_blocks = body.blocks.len();
        let preds = body.predecessors();

        let mut block_in: Vec<Vec<bool>> = vec![vec![false; num_locals]; num_blocks];
        let mut block_out: Vec<Vec<bool>> = vec![vec![false; num_locals]; num_blocks];

        let mut worklist: VecDeque<BasicBlockId> = (0..num_blocks).map(BasicBlockId).collect();

        while let Some(bb) = worklist.pop_front() {
            let mut out = vec![false; num_locals];
            for succ in body.blocks[bb.0].terminator.successors() {
                for i in 0..num_locals {
                    out[i] |= block_in[succ.0][i];
                }
            }
            block_out[bb.0] = out.clone();

            let mut cur = out;
            for stmt in body.blocks[bb.0].stmts.iter().rev() {
                apply_liveness_stmt(stmt, &mut cur);
            }

            if cur != block_in[bb.0] {
                block_in[bb.0] = cur;
                for &p in &preds[bb.0] {
                    worklist.push_back(p);
                }
            }
        }

        let mut live_before_stmt = Vec::with_capacity(num_blocks);
        let mut live_after_stmt = Vec::with_capacity(num_blocks);

        for bb_idx in 0..num_blocks {
            let stmts = &body.blocks[bb_idx].stmts;
            let mut after = vec![vec![false; num_locals]; stmts.len()];
            let mut before = vec![vec![false; num_locals]; stmts.len()];
            let mut cur = block_out[bb_idx].clone();
            for i in (0..stmts.len()).rev() {
                after[i] = cur.clone();
                apply_liveness_stmt(&stmts[i], &mut cur);
                before[i] = cur.clone();
            }
            live_before_stmt.push(before);
            live_after_stmt.push(after);
        }

        Self {
            live_before_stmt,
            live_after_stmt,
        }
    }
}

fn apply_liveness_stmt(stmt: &CfgStmt, live: &mut [bool]) {
    match stmt {
        CfgStmt::StorageDead(local, _) => {
            live[local.0] = false;
        }
        CfgStmt::Borrow {
            dest: Some(dest),
            borrowed,
            ..
        } => {
            live[dest.0] = false;
            live[borrowed.local.0] = true;
        }
        CfgStmt::Borrow {
            dest: None,
            borrowed,
            ..
        } => {
            live[borrowed.local.0] = true;
        }
        CfgStmt::CopyRef { dest, src, .. } => {
            live[dest.0] = false;
            if let Some(sid) = src {
                live[sid.0] = true;
            }
        }
        CfgStmt::UseRef { local, .. } => {
            live[local.0] = true;
        }
        CfgStmt::ReturnRef {
            src_local,
            origin_place,
            ..
        } => {
            if let Some(lid) = src_local {
                live[lid.0] = true;
            }
            if let Some(p) = origin_place {
                live[p.local.0] = true;
            }
        }
        CfgStmt::Read { place, .. } | CfgStmt::Move { place, .. } => {
            live[place.local.0] = true;
        }
        CfgStmt::Mutate { place, .. } => {
            if !place.projections.is_empty() {
                live[place.local.0] = true;
            }
        }
        CfgStmt::CallBorrows { borrows } => {
            for (p, _, _) in borrows {
                live[p.local.0] = true;
            }
        }
        CfgStmt::Init { .. } | CfgStmt::IllegalAccess { .. } => {}
    }
}

pub(crate) struct ActiveBorrowsAnalysis {
    pub block_entry: Vec<Option<Vec<bool>>>,
}

impl ActiveBorrowsAnalysis {
    pub(crate) fn compute(
        body: &CfgBody,
        borrow_set: &BorrowSet,
        liveness: &LivenessAnalysis,
        origins: &RefOriginAnalysis,
    ) -> Self {
        let num_borrows = borrow_set.borrows.len();
        let mut block_entry: Vec<Option<Vec<bool>>> = vec![None; body.blocks.len()];
        if body.blocks.is_empty() {
            return Self { block_entry };
        }

        block_entry[0] = Some(vec![false; num_borrows]);
        let mut worklist = VecDeque::new();
        worklist.push_back(BasicBlockId(0));

        while let Some(bb) = worklist.pop_front() {
            let Some(mut active) = block_entry[bb.0].clone() else {
                continue;
            };
            let Some(mut origin_st) = origins.block_entry[bb.0].clone() else {
                continue;
            };
            for (stmt_idx, stmt) in body.blocks[bb.0].stmts.iter().enumerate() {
                let loc = Location {
                    block: bb,
                    stmt_index: stmt_idx,
                };
                kill_dead_borrows(
                    &mut active,
                    &liveness.live_before_stmt[bb.0][stmt_idx],
                    &origin_st,
                );
                apply_borrow_stmt(stmt, loc, borrow_set, &mut active);
                origin_st.apply_stmt(stmt, loc, body, borrow_set);
                kill_dead_borrows(
                    &mut active,
                    &liveness.live_after_stmt[bb.0][stmt_idx],
                    &origin_st,
                );
            }

            for succ in body.blocks[bb.0].terminator.successors() {
                let changed = match &mut block_entry[succ.0] {
                    None => {
                        block_entry[succ.0] = Some(active.clone());
                        true
                    }
                    Some(existing) => {
                        let mut c = false;
                        for i in 0..num_borrows {
                            if active[i] && !existing[i] {
                                existing[i] = true;
                                c = true;
                            }
                        }
                        c
                    }
                };
                if changed {
                    worklist.push_back(succ);
                }
            }
        }

        Self { block_entry }
    }
}

pub(crate) fn apply_borrow_stmt(
    stmt: &CfgStmt,
    loc: Location,
    borrow_set: &BorrowSet,
    active: &mut [bool],
) {
    if let CfgStmt::Borrow { dest: Some(_), .. } = stmt {
        if let Some(&bidx) = borrow_set.location_map.get(&loc) {
            active[bidx.0] = true;
        }
    }
}

pub(crate) fn kill_dead_borrows(
    active: &mut [bool],
    live_locals: &[bool],
    origins: &RefOriginState,
) {
    let mut reachable: HashSet<BorrowIndex> = HashSet::new();
    for (idx, &is_live) in live_locals.iter().enumerate() {
        if is_live {
            for &b in &origins.locals[idx].borrows {
                reachable.insert(b);
            }
        }
    }
    for (i, slot) in active.iter_mut().enumerate() {
        if *slot && !reachable.contains(&BorrowIndex(i)) {
            *slot = false;
        }
    }
}

pub(crate) fn active_holder_for_borrow(
    bidx: BorrowIndex,
    live_locals: &[bool],
    origins: &RefOriginState,
    body: &CfgBody,
) -> Option<LocalId> {
    for (idx, &is_live) in live_locals.iter().enumerate() {
        if is_live && origins.locals[idx].borrows.contains(&bidx) {
            return Some(LocalId(idx));
        }
    }
    let _ = body;
    None
}
