use crate::Ty;
use krelpin_span::Span;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct LocalBinding {
    pub name: String,
    pub ty: Ty,
    pub mutable: bool,
    pub span: Option<Span>,
    pub used: bool,
}

#[derive(Debug, Default)]
pub struct ScopeStack {
    scopes: Vec<HashMap<String, LocalBinding>>,
}

impl ScopeStack {
    pub fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    pub fn pop_scope(&mut self) -> HashMap<String, LocalBinding> {
        self.scopes.pop().unwrap_or_default()
    }

    pub fn declare(&mut self, name: String, ty: Ty, mutable: bool) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(
                name.clone(),
                LocalBinding {
                    name,
                    ty,
                    mutable,
                    span: None,
                    used: true,
                },
            );
        }
    }

    pub fn declare_local(&mut self, name: String, ty: Ty, mutable: bool, span: Span) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(
                name.clone(),
                LocalBinding {
                    name,
                    ty,
                    mutable,
                    span: Some(span),
                    used: false,
                },
            );
        }
    }

    pub fn mark_used(&mut self, name: &str) {
        for scope in self.scopes.iter_mut().rev() {
            if let Some(b) = scope.get_mut(name) {
                b.used = true;
                return;
            }
        }
    }

    pub fn depth(&self) -> usize {
        self.scopes.len()
    }

    pub fn lookup(&self, name: &str) -> Option<&LocalBinding> {
        for scope in self.scopes.iter().rev() {
            if let Some(b) = scope.get(name) {
                return Some(b);
            }
        }
        None
    }

    pub fn lookup_with_depth(&self, name: &str) -> Option<(&LocalBinding, usize)> {
        for (idx, scope) in self.scopes.iter().enumerate().rev() {
            if let Some(b) = scope.get(name) {
                return Some((b, idx));
            }
        }
        None
    }
}
