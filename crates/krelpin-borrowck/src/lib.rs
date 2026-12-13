mod borrow_set;
mod cfg;
mod check;
mod dataflow;
mod move_data;
mod place;

use cfg::CfgBuilder;
use krelpin_ast::MethodKind;
use krelpin_sema::{TypedBlock, TypedClass, TypedProgram};
use krelpin_span::Diagnostic;
use std::collections::HashSet;

pub fn check_borrows(program: &TypedProgram) -> Result<(), Vec<Diagnostic>> {
    let mut errors = Vec::new();
    let drop_classes: HashSet<String> = program
        .classes
        .iter()
        .filter(|c| c.has_drop)
        .map(|c| c.name.clone())
        .collect();

    for class in &program.classes {
        check_class(class, &drop_classes, &mut errors);
    }
    for en in &program.enums {
        for m in &en.methods {
            check_body(&m.params, m.kind, &m.body, &drop_classes, &mut errors);
        }
    }
    for lam in &program.lambdas {
        let mut all_params = lam.captures.clone();
        all_params.extend(lam.params.clone());
        check_body(&all_params, MethodKind::Static, &lam.body, &drop_classes, &mut errors);
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn check_class(
    class: &TypedClass,
    drop_classes: &HashSet<String>,
    errors: &mut Vec<Diagnostic>,
) {
    for ctor in &class.constructors {
        check_body(
            &ctor.params,
            MethodKind::MutBorrow,
            &ctor.body,
            drop_classes,
            errors,
        );
    }
    for m in &class.methods {
        check_body(&m.params, m.kind, &m.body, drop_classes, errors);
    }
}

fn check_body(
    params: &[(String, krelpin_sema::Ty)],
    kind: MethodKind,
    body: &TypedBlock,
    drop_classes: &HashSet<String>,
    errors: &mut Vec<Diagnostic>,
) {
    let cfg = CfgBuilder::build(params, kind, body);
    check::check_cfg(&cfg, drop_classes, errors);
}
