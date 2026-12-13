use crate::cfg::{BasicBlockId, CfgBody, CfgStmt, Location};
use crate::place::{BorrowKind, LocalId, Place};
use krelpin_ast::MethodKind;
use krelpin_span::Span;
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct BorrowIndex(pub usize);

#[derive(Debug, Clone)]
pub(crate) struct BorrowData {
    pub kind: BorrowKind,
    pub borrowed_place: Place,
    pub assigned_local: Option<LocalId>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub(crate) struct BorrowSet {
    pub borrows: Vec<BorrowData>,
    pub location_map: HashMap<Location, BorrowIndex>,
}

impl BorrowSet {
    pub(crate) fn build(body: &CfgBody) -> Self {
        let mut borrows = Vec::new();
        let mut location_map = HashMap::new();

        for (bb_idx, bb) in body.blocks.iter().enumerate() {
            for (stmt_idx, stmt) in bb.stmts.iter().enumerate() {
                if let CfgStmt::Borrow {
                    dest,
                    kind,
                    borrowed,
                    span,
                } = stmt
                {
                    let loc = Location {
                        block: BasicBlockId(bb_idx),
                        stmt_index: stmt_idx,
                    };
                    let bidx = BorrowIndex(borrows.len());
                    borrows.push(BorrowData {
                        kind: *kind,
                        borrowed_place: borrowed.clone(),
                        assigned_local: *dest,
                        span: *span,
                    });
                    location_map.insert(loc, bidx);
                }
            }
        }

        Self {
            borrows,
            location_map,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RefOriginInfo {
    pub may_be_local_stack: bool,
    pub borrows: HashSet<BorrowIndex>,
}

impl RefOriginInfo {
    pub(crate) fn empty() -> Self {
        Self {
            may_be_local_stack: false,
            borrows: HashSet::new(),
        }
    }

    pub(crate) fn local_stack() -> Self {
        Self {
            may_be_local_stack: true,
            borrows: HashSet::new(),
        }
    }

    pub(crate) fn join_from(&mut self, other: &Self) -> bool {
        let mut changed = false;
        if other.may_be_local_stack && !self.may_be_local_stack {
            self.may_be_local_stack = true;
            changed = true;
        }
        for &b in &other.borrows {
            if self.borrows.insert(b) {
                changed = true;
            }
        }
        changed
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RefOriginState {
    pub locals: Vec<RefOriginInfo>,
}

impl RefOriginState {
    fn new(body: &CfgBody) -> Self {
        let locals = vec![RefOriginInfo::empty(); body.locals.len()];
        Self { locals }
    }

    fn join_from(&mut self, other: &Self) -> bool {
        let mut changed = false;
        for (a, b) in self.locals.iter_mut().zip(other.locals.iter()) {
            if a.join_from(b) {
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn apply_stmt(
        &mut self,
        stmt: &CfgStmt,
        loc: Location,
        body: &CfgBody,
        borrow_set: &BorrowSet,
    ) {
        match stmt {
            CfgStmt::Borrow {
                dest: Some(dest),
                borrowed,
                ..
            } => {
                let mut info = RefOriginInfo::empty();
                if let Some(&bidx) = borrow_set.location_map.get(&loc) {
                    info.borrows.insert(bidx);
                }
                let root_decl = &body.locals[borrowed.local.0];
                if root_decl.is_this {
                    if !matches!(body.method_kind, MethodKind::Borrow | MethodKind::MutBorrow) {
                        info.may_be_local_stack = true;
                    }
                } else if root_decl.is_ref_param {
                } else if matches!(root_decl.ty, krelpin_sema::Ty::Ref { .. }) {
                    let src_info = self.locals[borrowed.local.0].clone();
                    info.join_from(&src_info);
                } else {
                    info.may_be_local_stack = true;
                }
                self.locals[dest.0] = info;
            }
            CfgStmt::CopyRef {
                dest,
                src,
                from_caller_this,
                ..
            } => {
                if let Some(sid) = src {
                    let sdecl = &body.locals[sid.0];
                    if sdecl.is_ref_param {
                        self.locals[dest.0] = RefOriginInfo::empty();
                    } else {
                        self.locals[dest.0] = self.locals[sid.0].clone();
                    }
                } else if *from_caller_this {
                    self.locals[dest.0] = RefOriginInfo::empty();
                } else {
                    self.locals[dest.0] = RefOriginInfo::local_stack();
                }
            }
            CfgStmt::StorageDead(local, _) => {
                self.locals[local.0] = RefOriginInfo::empty();
            }
            _ => {}
        }
    }
}

pub(crate) struct RefOriginAnalysis {
    pub block_entry: Vec<Option<RefOriginState>>,
}

impl RefOriginAnalysis {
    pub(crate) fn compute(body: &CfgBody, borrow_set: &BorrowSet) -> Self {
        let mut block_entry: Vec<Option<RefOriginState>> = vec![None; body.blocks.len()];
        if body.blocks.is_empty() {
            return Self { block_entry };
        }
        block_entry[0] = Some(RefOriginState::new(body));
        let mut worklist = VecDeque::new();
        worklist.push_back(BasicBlockId(0));

        while let Some(bb) = worklist.pop_front() {
            let Some(mut state) = block_entry[bb.0].clone() else {
                continue;
            };
            for (stmt_idx, stmt) in body.blocks[bb.0].stmts.iter().enumerate() {
                let loc = Location {
                    block: bb,
                    stmt_index: stmt_idx,
                };
                state.apply_stmt(stmt, loc, body, borrow_set);
            }
            for succ in body.blocks[bb.0].terminator.successors() {
                let changed = match &mut block_entry[succ.0] {
                    None => {
                        block_entry[succ.0] = Some(state.clone());
                        true
                    }
                    Some(existing) => existing.join_from(&state),
                };
                if changed {
                    worklist.push_back(succ);
                }
            }
        }

        Self { block_entry }
    }
}
