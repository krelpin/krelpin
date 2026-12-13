mod builtins;
mod eval;
mod template;

use krelpin_ast::{ClassDecl, Item, MacroDecl, Program};
use krelpin_span::Diagnostic;
use std::collections::HashMap;

#[derive(Debug)]
pub struct MacroOutput {
    pub program: Program,
    pub registered_routes: Vec<(String, String, String)>,
}

struct Expander<'a> {
    user_macros: HashMap<String, MacroDecl>,
    source: &'a str,
    errors: Vec<Diagnostic>,
    registered_routes: Vec<(String, String, String)>,
}

impl<'a> Expander<'a> {
    fn expand_class(&mut self, cls: &ClassDecl) -> (ClassDecl, Vec<Item>) {
        let mut expanded: ClassDecl = cls.clone();
        let mut siblings: Vec<Item> = Vec::new();

        let nested = std::mem::take(&mut expanded.nested_classes);
        let mut new_nested: Vec<ClassDecl> = Vec::with_capacity(nested.len());
        for n in &nested {
            let (n_exp, n_siblings) = self.expand_class(n);
            new_nested.push(n_exp);
            for s in n_siblings {
                match s {
                    Item::Class(c) => new_nested.push(c),
                    other => siblings.push(other),
                }
            }
        }
        expanded.nested_classes = new_nested;

        for ann in &cls.annotations {
            if let Some(mdecl) = self.user_macros.get(&ann.name).cloned() {
                eval::run_class_macro(
                    &mdecl,
                    ann,
                    &mut expanded,
                    &mut siblings,
                    &mut self.registered_routes,
                    self.source,
                    &mut self.errors,
                );
            } else if !builtins::try_expand_class_builtin(
                ann,
                &mut expanded,
                &mut siblings,
                &mut self.errors,
            ) {
                self.errors.push(Diagnostic::error(
                    format!("unknown annotation macro '@{}'", ann.name),
                    ann.span,
                ));
            }
        }

        let ctor_count = expanded.constructors.len();
        for idx in 0..ctor_count {
            let anns = expanded.constructors[idx].annotations.clone();
            for ann in &anns {
                if let Some(mdecl) = self.user_macros.get(&ann.name).cloned() {
                    eval::run_constructor_macro(
                        &mdecl,
                        ann,
                        idx,
                        &mut expanded,
                        &mut siblings,
                        &mut self.registered_routes,
                        self.source,
                        &mut self.errors,
                    );
                } else if !builtins::try_expand_constructor_builtin(
                    ann,
                    idx,
                    &mut expanded,
                    &mut self.errors,
                ) {
                    self.errors.push(Diagnostic::error(
                        format!("unknown constructor annotation macro '@{}'", ann.name),
                        ann.span,
                    ));
                }
            }
        }

        let method_count = expanded.methods.len();
        for idx in 0..method_count {
            let anns = expanded.methods[idx].annotations.clone();
            let mname = expanded.methods[idx].name.clone();
            let symbol = format!("{}.{}", expanded.name, mname);
            for ann in &anns {
                if ann.name == "Test" {
                    continue;
                }
                if let Some(mdecl) = self.user_macros.get(&ann.name).cloned() {
                    eval::run_method_macro(
                        &mdecl,
                        ann,
                        &symbol,
                        &mut expanded,
                        &mut siblings,
                        &mut self.registered_routes,
                        self.source,
                        &mut self.errors,
                    );
                } else {
                    self.errors.push(Diagnostic::error(
                        format!("unknown method annotation macro '@{}'", ann.name),
                        ann.span,
                    ));
                }
            }
        }

        builtins::synthesize_test_runner(&mut expanded, &mut self.errors);

        (expanded, siblings)
    }
}

pub fn expand_macros(program: &Program, source: &str) -> Result<MacroOutput, Vec<Diagnostic>> {
    let mut user_macros: HashMap<String, MacroDecl> = HashMap::new();
    for item in &program.items {
        if let Item::Macro(m) = item {
            user_macros.insert(m.name.clone(), m.clone());
        }
    }

    let mut expander = Expander {
        user_macros,
        source,
        errors: Vec::new(),
        registered_routes: Vec::new(),
    };

    let mut out_items = Vec::new();
    let mut siblings = Vec::new();

    for item in &program.items {
        match item {
            Item::Macro(_) => {}
            Item::Class(cls) => {
                let (expanded, sibs) = expander.expand_class(cls);
                out_items.push(Item::Class(expanded));
                siblings.extend(sibs);
            }
            other => out_items.push(other.clone()),
        }
    }

    out_items.extend(siblings);

    if expander.errors.is_empty() {
        Ok(MacroOutput {
            program: Program {
                package: program.package.clone(),
                imports: program.imports.clone(),
                items: out_items,
            },
            registered_routes: expander.registered_routes,
        })
    } else {
        Err(expander.errors)
    }
}
