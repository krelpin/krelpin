use crate::borrow_set::{BorrowData, BorrowIndex, BorrowSet, RefOriginAnalysis, RefOriginState};
use crate::cfg::{BasicBlockId, CfgBody, CfgStmt, Location, Terminator};
use crate::dataflow::{
    ActiveBorrowsAnalysis, LivenessAnalysis, active_holder_for_borrow, apply_borrow_stmt,
    kill_dead_borrows,
};
use crate::move_data::{MoveAnalysis, MoveFlowState};
use crate::place::{AccessDepth, BorrowKind, LocalId, Place, PlaceElem, places_conflict};
use krelpin_ast::MethodKind;
use krelpin_sema::Ty;
use krelpin_span::{Diagnostic, Span};
use std::collections::HashSet;

pub(crate) fn check_cfg(
    body: &CfgBody,
    drop_classes: &HashSet<String>,
    errors: &mut Vec<Diagnostic>,
) {
    let moves = MoveAnalysis::compute(body);
    let borrow_set = BorrowSet::build(body);
    let origins = RefOriginAnalysis::compute(body, &borrow_set);
    let liveness = LivenessAnalysis::compute(body);
    let active_borrows = ActiveBorrowsAnalysis::compute(body, &borrow_set, &liveness, &origins);
    let reachable = body.reachable_blocks();

    let mut cx = MirBorrowckCtxt {
        body,
        drop_classes,
        moves: &moves,
        borrow_set: &borrow_set,
        liveness: &liveness,
        errors,
    };

    for (bb_idx, bb) in body.blocks.iter().enumerate() {
        if !reachable[bb_idx] {
            continue;
        }
        let Some(mut move_st) = moves.block_entry[bb_idx].clone() else {
            continue;
        };
        let Some(mut origin_st) = origins.block_entry[bb_idx].clone() else {
            continue;
        };
        let Some(mut active) = active_borrows.block_entry[bb_idx].clone() else {
            continue;
        };

        for (stmt_idx, stmt) in bb.stmts.iter().enumerate() {
            let loc = Location {
                block: BasicBlockId(bb_idx),
                stmt_index: stmt_idx,
            };
            let live_before = &liveness.live_before_stmt[bb_idx][stmt_idx];
            let live_after = &liveness.live_after_stmt[bb_idx][stmt_idx];
            kill_dead_borrows(&mut active, live_before, &origin_st);

            cx.check_stmt(stmt, loc, &move_st, &origin_st, &active, live_before, live_after);

            move_st.apply_stmt(stmt, &moves.data);
            apply_borrow_stmt(stmt, loc, &borrow_set, &mut active);
            origin_st.apply_stmt(stmt, loc, body, &borrow_set);

            kill_dead_borrows(&mut active, live_after, &origin_st);
        }

        cx.check_terminator(&bb.terminator, &move_st);
    }
}

struct MirBorrowckCtxt<'a> {
    body: &'a CfgBody,
    drop_classes: &'a HashSet<String>,
    moves: &'a MoveAnalysis,
    borrow_set: &'a BorrowSet,
    liveness: &'a LivenessAnalysis,
    errors: &'a mut Vec<Diagnostic>,
}

impl<'a> MirBorrowckCtxt<'a> {
    fn check_stmt(
        &mut self,
        stmt: &CfgStmt,
        loc: Location,
        move_st: &MoveFlowState,
        origin_st: &RefOriginState,
        active: &[bool],
        live_before: &[bool],
        live_after: &[bool],
    ) {
        let _ = (loc, self.liveness);
        match stmt {
            CfgStmt::Read { place, span } => {
                self.check_initialized(place, *span, move_st);
                self.check_access_conflicts(
                    place,
                    AccessDepth::Deep,
                    AccessKind::Read,
                    *span,
                    origin_st,
                    active,
                    live_before,
                );
            }
            CfgStmt::Mutate { place, depth, span } => {
                if !place.projections.is_empty() {
                    if let Some(parent) = place.parent() {
                        if !parent.has_deref() {
                            self.check_parent_initialized(&parent, *span, move_st);
                        }
                    }
                }
                self.check_access_conflicts(
                    place,
                    *depth,
                    AccessKind::Mutate,
                    *span,
                    origin_st,
                    active,
                    live_before,
                );
            }
            CfgStmt::Move { place, ty, span } => {
                self.check_initialized(place, *span, move_st);
                if !ty.is_copy() {
                    self.check_move_legality(place, *span);
                    self.check_access_conflicts(
                        place,
                        AccessDepth::Deep,
                        AccessKind::Move,
                        *span,
                        origin_st,
                        active,
                        live_before,
                    );
                }
            }
            CfgStmt::Borrow {
                kind,
                borrowed,
                span,
                ..
            } => {
                self.check_initialized(borrowed, *span, move_st);
                let ak = match kind {
                    BorrowKind::Shared => AccessKind::SharedBorrow,
                    BorrowKind::Mut => AccessKind::MutBorrow,
                };
                self.check_access_conflicts(
                    borrowed,
                    AccessDepth::Deep,
                    ak,
                    *span,
                    origin_st,
                    active,
                    live_before,
                );
            }
            CfgStmt::CallBorrows { borrows } => {
                let mut resolved: Vec<(Place, BorrowKind, Span)> = Vec::new();
                for (p, bk, sp) in borrows {
                    let expanded = self.resolve_effective_places(p, origin_st);
                    for ep in expanded {
                        resolved.push((ep, *bk, *sp));
                    }
                }
                for i in 0..resolved.len() {
                    for j in (i + 1)..resolved.len() {
                        let (p1, k1, _) = &resolved[i];
                        let (p2, k2, sp2) = &resolved[j];
                        if (*k1 == BorrowKind::Mut || *k2 == BorrowKind::Mut)
                            && places_conflict(p1, p2, AccessDepth::Deep)
                        {
                            let name = p2.display_with(&self.body.locals);
                            self.errors.push(
                                Diagnostic::error(
                                    format!(
                                        "cannot borrow '{}' as {} because it is already borrowed in this call",
                                        name, k2
                                    ),
                                    *sp2,
                                )
                                .with_note("Krelpin enforces aliasing XOR mutability: either multiple '&T' or a single '&mut T'"),
                            );
                        }
                    }
                }
            }
            CfgStmt::ReturnRef {
                src_local,
                origin_place,
                from_caller_this,
                span,
            } => {
                let escapes_local = if let Some(lid) = src_local {
                    let decl = &self.body.locals[lid.0];
                    if decl.is_ref_param {
                        false
                    } else if decl.is_this {
                        !matches!(
                            self.body.method_kind,
                            MethodKind::Borrow | MethodKind::MutBorrow
                        )
                    } else if matches!(decl.ty, Ty::Ref { .. }) {
                        origin_st.locals[lid.0].may_be_local_stack
                    } else {
                        true
                    }
                } else if *from_caller_this {
                    false
                } else if let Some(p) = origin_place {
                    let decl = &self.body.locals[p.local.0];
                    if decl.is_this {
                        !matches!(
                            self.body.method_kind,
                            MethodKind::Borrow | MethodKind::MutBorrow
                        )
                    } else if decl.is_ref_param {
                        false
                    } else if matches!(decl.ty, Ty::Ref { .. }) {
                        origin_st.locals[p.local.0].may_be_local_stack
                    } else {
                        true
                    }
                } else {
                    true
                };

                if escapes_local {
                    self.errors.push(
                        Diagnostic::error(
                            "cannot return reference to local variable or temporary value",
                            *span,
                        )
                        .with_note("returned references must borrow from '&this' or a reference parameter; return an owned value instead"),
                    );
                }
            }
            CfgStmt::IllegalAccess { msg, note, span } => {
                self.errors
                    .push(Diagnostic::error(msg.clone(), *span).with_note(note.clone()));
            }
            CfgStmt::StorageDead(local, span) => {
                let dead_place = Place::from_local(*local);
                for (i, &is_active) in active.iter().enumerate() {
                    if !is_active {
                        continue;
                    }
                    let bidx = BorrowIndex(i);
                    let bdata = &self.borrow_set.borrows[i];
                    if places_conflict(&bdata.borrowed_place, &dead_place, AccessDepth::Deep) {
                        if let Some(holder) =
                            active_holder_for_borrow(bidx, live_after, origin_st, self.body)
                        {
                            if holder != *local {
                                let dead_name = &self.body.locals[local.0].name;
                                let holder_name = &self.body.locals[holder.0].name;
                                let err_span = if span.end > span.start {
                                    *span
                                } else {
                                    bdata.span
                                };
                                self.errors.push(
                                    Diagnostic::error(
                                        format!(
                                            "'{}' does not live long enough; borrowed value is still used by '{}' after this scope",
                                            dead_name, holder_name
                                        ),
                                        err_span,
                                    )
                                    .with_note("value dropped here while still borrowed"),
                                );
                            }
                        }
                    }
                }
            }
            CfgStmt::Init { .. }
            | CfgStmt::CopyRef { .. }
            | CfgStmt::UseRef { .. } => {}
        }
    }

    fn check_terminator(&mut self, term: &Terminator, move_st: &MoveFlowState) {
        let span = match term {
            Terminator::Return(s) | Terminator::Throw(s) => *s,
            _ => return,
        };
        if self.body.method_kind != MethodKind::MutBorrow {
            return;
        }
        let Some(this_id) = self.body.this_local else {
            return;
        };
        let root_mpi = self.moves.data.local_paths[this_id.0];
        let mut desc = Vec::new();
        self.moves.data.collect_descendants(root_mpi, &mut desc);
        for d in desc {
            if d == root_mpi {
                continue;
            }
            if move_st.maybe_uninit[d.0] && move_st.ever_moved[d.0] {
                let pname = self.moves.data.paths[d.0].place.display_with(&self.body.locals);
                let err_span = move_st.last_move_span[d.0].unwrap_or(span);
                self.errors.push(
                    Diagnostic::error(
                        format!(
                            "cannot leave field '{}' uninitialized when exiting '&mut this' method",
                            pname
                        ),
                        err_span,
                    )
                    .with_note("reassign the field before returning or throwing, or make the method 'move'"),
                );
            }
        }
    }

    fn check_move_legality(&mut self, place: &Place, span: Span) {
        let root_decl = &self.body.locals[place.local.0];

        if place.has_deref() {
            let name = place.display_with(&self.body.locals);
            self.errors.push(
                Diagnostic::error(
                    format!("cannot move out of '{}' which is behind a reference", name),
                    span,
                )
                .with_note("moving out of a borrowed reference would leave the owner uninitialized"),
            );
            return;
        }

        if root_decl.is_this && !place.projections.is_empty() {
            if self.body.method_kind == MethodKind::Borrow {
                let name = place.display_with(&self.body.locals);
                self.errors.push(
                    Diagnostic::error(
                        format!("cannot move out of '{}' behind immutable '&this'", name),
                        span,
                    )
                    .with_note("borrow the field with '&this.field' or make the method 'move'"),
                );
                return;
            }
        }

        if !place.projections.is_empty() && !root_decl.is_this {
            if let Ty::Class(cls_name) = &root_decl.ty {
                if self.drop_classes.contains(cls_name) {
                    let name = place.display_with(&self.body.locals);
                    self.errors.push(
                        Diagnostic::error(
                            format!(
                                "cannot move out of field '{}' because type '{}' implements 'Drop'",
                                name, cls_name
                            ),
                            span,
                        )
                        .with_note("types with a 'drop()' destructor cannot be partially moved"),
                    );
                }
            }
        }
    }

    fn check_parent_initialized(&mut self, parent: &Place, span: Span, move_st: &MoveFlowState) {
        let Some(mpi) = self.moves.data.lookup(parent) else {
            return;
        };
        for anc in std::iter::once(mpi).chain(self.moves.data.ancestors(mpi)) {
            if move_st.maybe_uninit[anc.0] && move_st.ever_moved[anc.0] {
                self.report_move_error(anc, span, move_st);
                return;
            }
        }
    }

    fn check_initialized(&mut self, place: &Place, span: Span, move_st: &MoveFlowState) {
        if place.has_deref() {
            let local_place = Place::from_local(place.local);
            if let Some(mpi) = self.moves.data.lookup(&local_place) {
                if move_st.maybe_uninit[mpi.0] && move_st.ever_moved[mpi.0] {
                    self.report_move_error(mpi, span, move_st);
                }
            }
            return;
        }

        let Some(mpi) = self.moves.data.lookup(place) else {
            return;
        };

        for anc in self.moves.data.ancestors(mpi) {
            if move_st.maybe_uninit[anc.0] && move_st.ever_moved[anc.0] {
                self.report_move_error(anc, span, move_st);
                return;
            }
        }

        if move_st.maybe_uninit[mpi.0] && move_st.ever_moved[mpi.0] {
            self.report_move_error(mpi, span, move_st);
            return;
        }

        let mut desc = Vec::new();
        self.moves.data.collect_descendants(mpi, &mut desc);
        for d in desc {
            if d == mpi {
                continue;
            }
            if move_st.maybe_uninit[d.0] && move_st.ever_moved[d.0] {
                let whole = place.display_with(&self.body.locals);
                let field_name = self.moves.data.paths[d.0]
                    .place
                    .display_with(&self.body.locals);
                self.errors.push(
                    Diagnostic::error(format!("use of partially moved value '{}'", whole), span)
                        .with_note(format!("field '{}' was moved earlier", field_name)),
                );
                return;
            }
        }
    }

    fn report_move_error(
        &mut self,
        mpi: crate::move_data::MovePathIndex,
        use_span: Span,
        move_st: &MoveFlowState,
    ) {
        let name = self.moves.data.paths[mpi.0]
            .place
            .display_with(&self.body.locals);
        if move_st.moved_in_loop[mpi.0] {
            self.errors.push(
                Diagnostic::error(
                    format!("value '{}' moved inside loop in previous iteration", name),
                    use_span,
                )
                .with_note("a value moved inside a loop cannot be used across iterations unless reassigned"),
            );
        } else if move_st.def_moved[mpi.0] {
            self.errors.push(
                Diagnostic::error(format!("use of moved value '{}'", name), use_span)
                    .with_note("value was moved earlier and cannot be used again"),
            );
        } else {
            self.errors.push(
                Diagnostic::error(
                    format!("use of possibly-moved value '{}'", name),
                    use_span,
                )
                .with_note("value may have been moved in one of the preceding branches"),
            );
        }
    }

    fn resolve_effective_places(&self, place: &Place, origin_st: &RefOriginState) -> Vec<Place> {
        let mut out = vec![place.clone()];
        if let Some(PlaceElem::Deref) = place.projections.first() {
            let ref_borrows = &origin_st.locals[place.local.0].borrows;
            for &bidx in ref_borrows {
                let mut p = self.borrow_set.borrows[bidx.0].borrowed_place.clone();
                p.projections.extend_from_slice(&place.projections[1..]);
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
        out
    }

    fn check_access_conflicts(
        &mut self,
        place: &Place,
        depth: AccessDepth,
        access_kind: AccessKind,
        span: Span,
        origin_st: &RefOriginState,
        active: &[bool],
        live_before: &[bool],
    ) {
        let excluded: HashSet<BorrowIndex> =
            if matches!(place.projections.first(), Some(PlaceElem::Deref))
                || matches!(self.body.locals[place.local.0].ty, Ty::Ref { .. })
            {
                origin_st.locals[place.local.0].borrows.clone()
            } else {
                HashSet::new()
            };

        let effective_places = self.resolve_effective_places(place, origin_st);

        for (i, &is_active) in active.iter().enumerate() {
            if !is_active {
                continue;
            }
            let bidx = BorrowIndex(i);
            if excluded.contains(&bidx) {
                continue;
            }
            let bdata: &BorrowData = &self.borrow_set.borrows[i];

            let incompatible = match access_kind {
                AccessKind::Read | AccessKind::SharedBorrow => bdata.kind == BorrowKind::Mut,
                AccessKind::Mutate | AccessKind::Move | AccessKind::MutBorrow => true,
            };
            if !incompatible {
                continue;
            }

            let conflicts = effective_places
                .iter()
                .any(|ep| places_conflict(&bdata.borrowed_place, ep, depth));
            if !conflicts {
                continue;
            }

            let holder_name = active_holder_for_borrow(bidx, live_before, origin_st, self.body)
                .or(bdata.assigned_local)
                .map(|lid: LocalId| self.body.locals[lid.0].name.clone())
                .unwrap_or_else(|| "<borrow>".to_string());
            let target_name = place.display_with(&self.body.locals);

            let msg = match access_kind {
                AccessKind::Read => format!(
                    "cannot read '{}' while {} borrow '{}' is active",
                    target_name, bdata.kind, holder_name
                ),
                AccessKind::Mutate => format!(
                    "cannot mutate '{}' while {} borrow '{}' is active",
                    target_name, bdata.kind, holder_name
                ),
                AccessKind::Move => format!(
                    "cannot move out of '{}' while borrow '{}' is active",
                    target_name, holder_name
                ),
                AccessKind::SharedBorrow => format!(
                    "cannot borrow '{}' as immutable while {} borrow '{}' is active",
                    target_name, bdata.kind, holder_name
                ),
                AccessKind::MutBorrow => format!(
                    "cannot borrow '{}' as mutable while {} borrow '{}' is active",
                    target_name, bdata.kind, holder_name
                ),
            };

            let _ = bdata.span;
            self.errors.push(
                Diagnostic::error(msg, span)
                    .with_note("borrow is still used later; finish using the borrow before accessing the owner"),
            );
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AccessKind {
    Read,
    Mutate,
    Move,
    SharedBorrow,
    MutBorrow,
}
