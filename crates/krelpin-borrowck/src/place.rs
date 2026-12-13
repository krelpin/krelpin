use krelpin_sema::Ty;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct LocalId(pub usize);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum PlaceElem {
    Field(String),
    Deref,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Place {
    pub local: LocalId,
    pub projections: Vec<PlaceElem>,
}

impl Place {
    pub(crate) fn from_local(local: LocalId) -> Self {
        Self {
            local,
            projections: Vec::new(),
        }
    }

    pub(crate) fn field(mut self, name: String) -> Self {
        self.projections.push(PlaceElem::Field(name));
        self
    }

    pub(crate) fn deref(mut self) -> Self {
        self.projections.push(PlaceElem::Deref);
        self
    }

    pub(crate) fn parent(&self) -> Option<Place> {
        if self.projections.is_empty() {
            return None;
        }
        let mut p = self.clone();
        p.projections.pop();
        Some(p)
    }

    pub(crate) fn has_deref(&self) -> bool {
        self.projections.iter().any(|e| matches!(e, PlaceElem::Deref))
    }

    pub(crate) fn display_with(&self, locals: &[LocalDecl]) -> String {
        let mut s = locals[self.local.0].name.clone();
        for elem in &self.projections {
            match elem {
                PlaceElem::Field(f) => {
                    s.push('.');
                    s.push_str(f);
                }
                PlaceElem::Deref => {
                    s = format!("*{}", s);
                }
            }
        }
        s
    }
}

#[derive(Debug, Clone)]
pub(crate) struct LocalDecl {
    pub name: String,
    pub ty: Ty,
    pub is_param: bool,
    pub is_this: bool,
    pub is_ref_param: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AccessDepth {
    Shallow,
    Deep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BorrowKind {
    Shared,
    Mut,
}

impl fmt::Display for BorrowKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BorrowKind::Shared => write!(f, "immutable"),
            BorrowKind::Mut => write!(f, "mutable"),
        }
    }
}

pub(crate) fn places_conflict(
    borrow_place: &Place,
    access_place: &Place,
    access_depth: AccessDepth,
) -> bool {
    if borrow_place.local != access_place.local {
        return false;
    }

    if borrow_place.projections.is_empty() && access_place.projections.is_empty() {
        return true;
    }

    for (b_elem, a_elem) in borrow_place
        .projections
        .iter()
        .zip(access_place.projections.iter())
    {
        match (b_elem, a_elem) {
            (PlaceElem::Field(bf), PlaceElem::Field(af)) => {
                if bf != af {
                    return false;
                }
            }
            (PlaceElem::Deref, PlaceElem::Deref) => {}
            _ => return true,
        }
    }

    if borrow_place.projections.len() > access_place.projections.len() {
        if access_depth == AccessDepth::Shallow {
            for elem in &borrow_place.projections[access_place.projections.len()..] {
                if matches!(elem, PlaceElem::Deref) {
                    return false;
                }
            }
        }
        return true;
    }

    true
}
