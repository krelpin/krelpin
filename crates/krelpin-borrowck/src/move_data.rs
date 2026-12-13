use crate::cfg::{BasicBlockId, CfgBody, CfgStmt, Location};
use crate::place::{LocalId, Place};
use krelpin_span::Span;
use std::collections::{HashMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct MovePathIndex(pub usize);

#[derive(Debug, Clone)]
pub(crate) struct MovePath {
    pub parent: Option<MovePathIndex>,
    pub children: Vec<MovePathIndex>,
    pub place: Place,
}

#[derive(Debug, Clone)]
pub(crate) struct MoveData {
    pub paths: Vec<MovePath>,
    pub rev_lookup: HashMap<Place, MovePathIndex>,
    pub local_paths: Vec<MovePathIndex>,
}

impl MoveData {
    pub(crate) fn build(body: &CfgBody) -> Self {
        let mut data = Self {
            paths: Vec::new(),
            rev_lookup: HashMap::new(),
            local_paths: Vec::with_capacity(body.locals.len()),
        };

        for idx in 0..body.locals.len() {
            let p = Place::from_local(LocalId(idx));
            let mpi = data.intern_place(&p);
            data.local_paths.push(mpi);
        }

        for bb in &body.blocks {
            for stmt in &bb.stmts {
                match stmt {
                    CfgStmt::Init { place, .. }
                    | CfgStmt::Move { place, .. }
                    | CfgStmt::Read { place, .. }
                    | CfgStmt::Mutate { place, .. }
                    | CfgStmt::Borrow {
                        borrowed: place, ..
                    } => {
                        if !place.has_deref() {
                            data.intern_place(place);
                        }
                    }
                    _ => {}
                }
            }
        }

        data
    }

    fn intern_place(&mut self, place: &Place) -> MovePathIndex {
        if let Some(&idx) = self.rev_lookup.get(place) {
            return idx;
        }
        let parent = place.parent().map(|p| self.intern_place(&p));
        let idx = MovePathIndex(self.paths.len());
        self.paths.push(MovePath {
            parent,
            children: Vec::new(),
            place: place.clone(),
        });
        if let Some(pid) = parent {
            self.paths[pid.0].children.push(idx);
        }
        self.rev_lookup.insert(place.clone(), idx);
        idx
    }

    pub(crate) fn lookup(&self, place: &Place) -> Option<MovePathIndex> {
        self.rev_lookup.get(place).copied()
    }

    pub(crate) fn collect_descendants(&self, root: MovePathIndex, out: &mut Vec<MovePathIndex>) {
        out.push(root);
        let mut stack = self.paths[root.0].children.clone();
        while let Some(c) = stack.pop() {
            out.push(c);
            stack.extend_from_slice(&self.paths[c.0].children);
        }
    }

    pub(crate) fn ancestors(&self, idx: MovePathIndex) -> Vec<MovePathIndex> {
        let mut res = Vec::new();
        let mut cur = self.paths[idx.0].parent;
        while let Some(p) = cur {
            res.push(p);
            cur = self.paths[p.0].parent;
        }
        res
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MoveFlowState {
    pub maybe_uninit: Vec<bool>,
    pub def_moved: Vec<bool>,
    pub ever_moved: Vec<bool>,
    pub moved_in_loop: Vec<bool>,
    pub last_move_span: Vec<Option<Span>>,
}

impl MoveFlowState {
    fn bottom(n: usize) -> Self {
        Self {
            maybe_uninit: vec![false; n],
            def_moved: vec![true; n],
            ever_moved: vec![false; n],
            moved_in_loop: vec![false; n],
            last_move_span: vec![None; n],
        }
    }

    fn entry(data: &MoveData, body: &CfgBody) -> Self {
        let n = data.paths.len();
        let mut st = Self {
            maybe_uninit: vec![true; n],
            def_moved: vec![false; n],
            ever_moved: vec![false; n],
            moved_in_loop: vec![false; n],
            last_move_span: vec![None; n],
        };
        for (idx, decl) in body.locals.iter().enumerate() {
            if decl.is_param {
                let mpi = data.local_paths[idx];
                let mut desc = Vec::new();
                data.collect_descendants(mpi, &mut desc);
                for d in desc {
                    st.maybe_uninit[d.0] = false;
                }
            }
        }
        st
    }

    fn join_from(&mut self, other: &Self, is_back_edge: bool) -> bool {
        let mut changed = false;
        for i in 0..self.maybe_uninit.len() {
            let new_uninit = self.maybe_uninit[i] || other.maybe_uninit[i];
            if new_uninit != self.maybe_uninit[i] {
                self.maybe_uninit[i] = new_uninit;
                changed = true;
            }
            let new_def = self.def_moved[i] && other.def_moved[i];
            if new_def != self.def_moved[i] {
                self.def_moved[i] = new_def;
                changed = true;
            }
            let new_ever = self.ever_moved[i] || other.ever_moved[i];
            if new_ever != self.ever_moved[i] {
                self.ever_moved[i] = new_ever;
                changed = true;
            }
            let back_moved = is_back_edge && other.maybe_uninit[i] && other.ever_moved[i];
            let new_loop = self.moved_in_loop[i] || other.moved_in_loop[i] || back_moved;
            if new_loop != self.moved_in_loop[i] {
                self.moved_in_loop[i] = new_loop;
                changed = true;
            }
            if self.last_move_span[i].is_none() && other.last_move_span[i].is_some() {
                self.last_move_span[i] = other.last_move_span[i];
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn apply_stmt(&mut self, stmt: &CfgStmt, data: &MoveData) {
        match stmt {
            CfgStmt::Init { place, .. } => {
                if let Some(mpi) = data.lookup(place) {
                    let mut desc = Vec::new();
                    data.collect_descendants(mpi, &mut desc);
                    for d in desc {
                        self.maybe_uninit[d.0] = false;
                        self.def_moved[d.0] = false;
                        self.ever_moved[d.0] = false;
                        self.moved_in_loop[d.0] = false;
                        self.last_move_span[d.0] = None;
                    }
                    let mut cur = data.paths[mpi.0].parent;
                    while let Some(pid) = cur {
                        let children = &data.paths[pid.0].children;
                        if !children.is_empty()
                            && children.iter().all(|c| !self.maybe_uninit[c.0])
                        {
                            self.maybe_uninit[pid.0] = false;
                            self.def_moved[pid.0] = false;
                            self.moved_in_loop[pid.0] = false;
                        }
                        cur = data.paths[pid.0].parent;
                    }
                }
            }
            CfgStmt::Move { place, ty, span } => {
                if ty.is_copy() {
                    return;
                }
                if let Some(mpi) = data.lookup(place) {
                    let mut desc = Vec::new();
                    data.collect_descendants(mpi, &mut desc);
                    for d in desc {
                        self.maybe_uninit[d.0] = true;
                        self.def_moved[d.0] = true;
                        self.ever_moved[d.0] = true;
                        self.last_move_span[d.0] = Some(*span);
                    }
                }
            }
            CfgStmt::StorageDead(local, _) => {
                let mpi = data.local_paths[local.0];
                let mut desc = Vec::new();
                data.collect_descendants(mpi, &mut desc);
                for d in desc {
                    self.maybe_uninit[d.0] = true;
                    self.def_moved[d.0] = false;
                    self.ever_moved[d.0] = false;
                    self.moved_in_loop[d.0] = false;
                    self.last_move_span[d.0] = None;
                }
            }
            _ => {}
        }
    }
}

pub(crate) struct MoveAnalysis {
    pub data: MoveData,
    pub block_entry: Vec<Option<MoveFlowState>>,
}

impl MoveAnalysis {
    pub(crate) fn compute(body: &CfgBody) -> Self {
        let data = MoveData::build(body);
        let n = data.paths.len();
        let mut block_entry: Vec<Option<MoveFlowState>> = vec![None; body.blocks.len()];
        if body.blocks.is_empty() {
            return Self { data, block_entry };
        }

        block_entry[0] = Some(MoveFlowState::entry(&data, body));
        let mut worklist = VecDeque::new();
        worklist.push_back(BasicBlockId(0));

        while let Some(bb) = worklist.pop_front() {
            let Some(mut state) = block_entry[bb.0].clone() else {
                continue;
            };
            for stmt in &body.blocks[bb.0].stmts {
                state.apply_stmt(stmt, &data);
            }
            for succ in body.blocks[bb.0].terminator.successors() {
                let is_back = body.back_edges.contains(&(bb, succ));
                let changed = match &mut block_entry[succ.0] {
                    None => {
                        let mut fresh = MoveFlowState::bottom(n);
                        fresh.maybe_uninit = state.maybe_uninit.clone();
                        fresh.def_moved = state.def_moved.clone();
                        fresh.ever_moved = state.ever_moved.clone();
                        fresh.moved_in_loop = state.moved_in_loop.clone();
                        fresh.last_move_span = state.last_move_span.clone();
                        if is_back {
                            for i in 0..n {
                                if state.maybe_uninit[i] && state.ever_moved[i] {
                                    fresh.moved_in_loop[i] = true;
                                }
                            }
                        }
                        block_entry[succ.0] = Some(fresh);
                        true
                    }
                    Some(existing) => existing.join_from(&state, is_back),
                };
                if changed {
                    worklist.push_back(succ);
                }
            }
        }

        Self { data, block_entry }
    }

    #[allow(dead_code)]
    pub(crate) fn state_at(&self, body: &CfgBody, loc: Location) -> Option<MoveFlowState> {
        let mut st = self.block_entry[loc.block.0].clone()?;
        for stmt in body.blocks[loc.block.0].stmts.iter().take(loc.stmt_index) {
            st.apply_stmt(stmt, &self.data);
        }
        Some(st)
    }
}
