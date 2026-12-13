use krelpin_ast::{ImportDecl, ImportKind, Item, Program};
use krelpin_lexer::lex;
use krelpin_macro::expand_macros;
use krelpin_parser::parse;
use krelpin_span::Diagnostic;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StdLayer {
    Core,
    Alloc,
    Std,
}

struct StdModule {
    layer: StdLayer,
    package: &'static str,
    reexport_pkg: Option<&'static str>,
    unit: &'static str,
    source: &'static str,
}

const STD_MODULES: &[StdModule] = &[
    StdModule {
        layer: StdLayer::Core,
        package: "core.math",
        reexport_pkg: Some("std.math"),
        unit: "Math",
        source: include_str!("../../../std/core/math/Math.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.char",
        reexport_pkg: Some("std.char"),
        unit: "Char",
        source: include_str!("../../../std/core/char/Char.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.clone",
        reexport_pkg: Some("std.clone"),
        unit: "Clone",
        source: include_str!("../../../std/core/clone/Clone.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.ops",
        reexport_pkg: Some("std.ops"),
        unit: "Drop",
        source: include_str!("../../../std/core/ops/Drop.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.ops",
        reexport_pkg: Some("std.ops"),
        unit: "Range",
        source: include_str!("../../../std/core/ops/Range.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.ops",
        reexport_pkg: Some("std.ops"),
        unit: "RangeInclusive",
        source: include_str!("../../../std/core/ops/RangeInclusive.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.cmp",
        reexport_pkg: Some("std.cmp"),
        unit: "Ordering",
        source: include_str!("../../../std/core/cmp/Ordering.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.cmp",
        reexport_pkg: Some("std.cmp"),
        unit: "Comparable",
        source: include_str!("../../../std/core/cmp/Comparable.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.error",
        reexport_pkg: Some("std.error"),
        unit: "Error",
        source: include_str!("../../../std/core/error/Error.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.iter",
        reexport_pkg: Some("std.iter"),
        unit: "Iterator",
        source: include_str!("../../../std/core/iter/Iterator.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.hash",
        reexport_pkg: Some("std.hash"),
        unit: "Hash",
        source: include_str!("../../../std/core/hash/Hash.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.hash",
        reexport_pkg: Some("std.hash"),
        unit: "Hasher",
        source: include_str!("../../../std/core/hash/Hasher.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.convert",
        reexport_pkg: Some("std.convert"),
        unit: "Parse",
        source: include_str!("../../../std/core/convert/Parse.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.random",
        reexport_pkg: Some("std.random"),
        unit: "Random",
        source: include_str!("../../../std/core/random/Random.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.time",
        reexport_pkg: Some("std.time"),
        unit: "Duration",
        source: include_str!("../../../std/core/time/Duration.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.future",
        reexport_pkg: Some("std.future"),
        unit: "Poll",
        source: include_str!("../../../std/core/future/Poll.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.future",
        reexport_pkg: Some("std.future"),
        unit: "Future",
        source: include_str!("../../../std/core/future/Future.krp"),
    },
    StdModule {
        layer: StdLayer::Core,
        package: "core.exception",
        reexport_pkg: Some("std.exception"),
        unit: "Assert",
        source: include_str!("../../../std/core/exception/Assert.krp"),
    },
    StdModule {
        layer: StdLayer::Alloc,
        package: "alloc.collections",
        reexport_pkg: Some("std.collections"),
        unit: "Stack",
        source: include_str!("../../../std/alloc/collections/Stack.krp"),
    },
    StdModule {
        layer: StdLayer::Alloc,
        package: "alloc.collections",
        reexport_pkg: Some("std.collections"),
        unit: "Queue",
        source: include_str!("../../../std/alloc/collections/Queue.krp"),
    },
    StdModule {
        layer: StdLayer::Alloc,
        package: "alloc.collections",
        reexport_pkg: Some("std.collections"),
        unit: "Deque",
        source: include_str!("../../../std/alloc/collections/Deque.krp"),
    },
    StdModule {
        layer: StdLayer::Alloc,
        package: "alloc.collections",
        reexport_pkg: Some("std.collections"),
        unit: "LinkedList",
        source: include_str!("../../../std/alloc/collections/LinkedList.krp"),
    },
    StdModule {
        layer: StdLayer::Alloc,
        package: "alloc.collections",
        reexport_pkg: Some("std.collections"),
        unit: "Pair",
        source: include_str!("../../../std/alloc/collections/Pair.krp"),
    },
    StdModule {
        layer: StdLayer::Alloc,
        package: "alloc.collections",
        reexport_pkg: Some("std.collections"),
        unit: "BinaryHeap",
        source: include_str!("../../../std/alloc/collections/BinaryHeap.krp"),
    },
    StdModule {
        layer: StdLayer::Alloc,
        package: "alloc.collections",
        reexport_pkg: Some("std.collections"),
        unit: "BTreeSet",
        source: include_str!("../../../std/alloc/collections/BTreeSet.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.io",
        reexport_pkg: None,
        unit: "Console",
        source: include_str!("../../../std/std/io/Console.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.fs",
        reexport_pkg: None,
        unit: "IoError",
        source: include_str!("../../../std/std/fs/IoError.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.fs",
        reexport_pkg: None,
        unit: "File",
        source: include_str!("../../../std/std/fs/File.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.fs",
        reexport_pkg: None,
        unit: "Dir",
        source: include_str!("../../../std/std/fs/Dir.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.path",
        reexport_pkg: None,
        unit: "Path",
        source: include_str!("../../../std/std/path/Path.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.env",
        reexport_pkg: None,
        unit: "Env",
        source: include_str!("../../../std/std/env/Env.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.time",
        reexport_pkg: None,
        unit: "Time",
        source: include_str!("../../../std/std/time/Time.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.time",
        reexport_pkg: None,
        unit: "Instant",
        source: include_str!("../../../std/std/time/Instant.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.process",
        reexport_pkg: None,
        unit: "ProcessOutput",
        source: include_str!("../../../std/std/process/ProcessOutput.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.process",
        reexport_pkg: None,
        unit: "Command",
        source: include_str!("../../../std/std/process/Command.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.net",
        reexport_pkg: None,
        unit: "NetError",
        source: include_str!("../../../std/std/net/NetError.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.net",
        reexport_pkg: None,
        unit: "IpAddress",
        source: include_str!("../../../std/std/net/IpAddress.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.net",
        reexport_pkg: None,
        unit: "SocketAddress",
        source: include_str!("../../../std/std/net/SocketAddress.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.net",
        reexport_pkg: None,
        unit: "TcpStream",
        source: include_str!("../../../std/std/net/TcpStream.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.net",
        reexport_pkg: None,
        unit: "TcpListener",
        source: include_str!("../../../std/std/net/TcpListener.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.net",
        reexport_pkg: None,
        unit: "UdpSocket",
        source: include_str!("../../../std/std/net/UdpSocket.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.sync",
        reexport_pkg: None,
        unit: "AtomicInt",
        source: include_str!("../../../std/std/sync/AtomicInt.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.sync",
        reexport_pkg: None,
        unit: "AtomicBool",
        source: include_str!("../../../std/std/sync/AtomicBool.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.sync",
        reexport_pkg: None,
        unit: "Mutex",
        source: include_str!("../../../std/std/sync/Mutex.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.sync",
        reexport_pkg: None,
        unit: "IntChannel",
        source: include_str!("../../../std/std/sync/IntChannel.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.sync",
        reexport_pkg: None,
        unit: "StringChannel",
        source: include_str!("../../../std/std/sync/StringChannel.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.thread",
        reexport_pkg: None,
        unit: "JoinHandle",
        source: include_str!("../../../std/std/thread/JoinHandle.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.thread",
        reexport_pkg: None,
        unit: "Thread",
        source: include_str!("../../../std/std/thread/Thread.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.encoding",
        reexport_pkg: None,
        unit: "Base64",
        source: include_str!("../../../std/std/encoding/Base64.krp"),
    },
    StdModule {
        layer: StdLayer::Std,
        package: "std.encoding",
        reexport_pkg: None,
        unit: "Hex",
        source: include_str!("../../../std/std/encoding/Hex.krp"),
    },
];

pub struct ModuleLoader {
    loaded_files: HashSet<PathBuf>,
    loaded_std: HashSet<String>,
    include_dirs: Vec<PathBuf>,
    items: Vec<Item>,
    no_std: bool,
    color: bool,
    verbose: bool,
}

impl ModuleLoader {
    pub fn new(include_dirs: Vec<PathBuf>, no_std: bool, color: bool, verbose: bool) -> Self {
        Self {
            loaded_files: HashSet::new(),
            loaded_std: HashSet::new(),
            include_dirs,
            items: Vec::new(),
            no_std,
            color,
            verbose,
        }
    }

    pub fn load_root(
        mut self,
        root_path: &Path,
        root_source: &str,
        root_ast: &Program,
    ) -> Result<Program, String> {
        if has_no_std_annotation(root_ast) {
            self.no_std = true;
        }

        let canonical = fs::canonicalize(root_path).unwrap_or_else(|_| root_path.to_path_buf());
        self.loaded_files.insert(canonical);

        let project_root = compute_package_root(root_path, root_ast);
        let base_dir = root_path.parent().unwrap_or_else(|| Path::new("."));

        let filename = root_path.display().to_string();
        for imp in &root_ast.imports {
            self.resolve_import(imp, base_dir, &project_root, &filename, root_source)?;
        }

        let body_start = root_ast
            .imports
            .iter()
            .map(|i| i.span.end)
            .max()
            .unwrap_or(0)
            .min(root_source.len());
        let body_slice = &root_source[body_start..];
        for imp in &root_ast.imports {
            if let ImportKind::Package {
                segments,
                wildcard: false,
            } = &imp.kind
            {
                if let Some(unit) = segments.last() {
                    if !contains_ident(body_slice, unit) {
                        let w = Diagnostic::warning(
                            format!("unused import '{}'", segments.join(".")),
                            imp.span,
                        );
                        eprintln!("{}", w.render_colored(&filename, root_source, self.color));
                    }
                }
            }
        }

        let expanded = expand_macros(root_ast, root_source)
            .map_err(|errs| render_all(&errs, &filename, root_source, self.color))?;
        if self.verbose {
            for (m, p, sym) in &expanded.registered_routes {
                eprintln!("[macro @Route] {} {} -> {}", m, p, sym);
            }
        }
        self.items.extend(expanded.program.items);

        let existing_types: HashSet<String> = self
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Class(c) => Some(c.name.clone()),
                Item::Interface(i) => Some(i.name.clone()),
                Item::Enum(e) => Some(e.name.clone()),
                Item::Extern(ext) => Some(ext.name.clone()),
                Item::Macro(_) => None,
            })
            .collect();

        let mut prelude: Vec<(&str, &str)> = if self.no_std {
            vec![("core.math", "Math")]
        } else {
            vec![("core.math", "Math"), ("std.io", "Console")]
        };
        let needs_future = self.items.iter().any(|it| match it {
            Item::Class(c) => c.methods.iter().any(|m| m.is_async),
            _ => false,
        });
        if needs_future {
            prelude.push(("core.future", "Poll"));
            prelude.push(("core.future", "Future"));
        }

        let mut prelude_items = Vec::new();
        for &(pkg, unit) in &prelude {
            if let Some(m) = find_std_module(pkg, unit, self.no_std) {
                let key = format!("{}.{}", m.package, m.unit);
                if !self.loaded_std.contains(&key) && !existing_types.contains(unit) {
                    self.loaded_std.insert(key);
                    self.load_std_module_into(m, &mut prelude_items)?;
                }
            }
        }

        prelude_items.extend(self.items);
        Ok(Program {
            package: root_ast.package.clone(),
            imports: Vec::new(),
            items: prelude_items,
        })
    }

    fn resolve_import(
        &mut self,
        imp: &ImportDecl,
        base_dir: &Path,
        project_root: &Path,
        filename: &str,
        source: &str,
    ) -> Result<(), String> {
        let res = match &imp.kind {
            ImportKind::File(rel) => {
                let dep_path = base_dir.join(rel);
                self.load_file_module(&dep_path, project_root)
            }
            ImportKind::Package { segments, wildcard } => {
                let root = segments.first().map(|s| s.as_str());
                if matches!(root, Some("core" | "alloc" | "std")) {
                    self.load_std_import(segments, *wildcard)
                } else {
                    self.load_user_package_import(segments, *wildcard, project_root)
                }
            }
        };
        res.map_err(|raw| {
            if raw.contains("-->") {
                raw
            } else {
                let msg = raw.strip_prefix("error: ").unwrap_or(&raw);
                Diagnostic::error(msg, imp.span).render_colored(filename, source, self.color)
            }
        })
    }

    fn load_std_import(&mut self, segments: &[String], wildcard: bool) -> Result<(), String> {
        if self.no_std && segments.first().map(|s| s.as_str()) == Some("std") {
            let full = if wildcard {
                format!("{}.*", segments.join("."))
            } else {
                segments.join(".")
            };
            return Err(format!(
                "error: cannot import '{}' in --no-std / @NoStd mode (only 'core' and 'alloc' are available)",
                full
            ));
        }

        if wildcard {
            let pkg = segments.join(".");
            let matching: Vec<&StdModule> = STD_MODULES
                .iter()
                .filter(|m| {
                    if self.no_std && m.layer == StdLayer::Std {
                        return false;
                    }
                    m.package == pkg || (!self.no_std && m.reexport_pkg == Some(pkg.as_str()))
                })
                .collect();
            if matching.is_empty() {
                return Err(format!("error: unknown library package '{}.*'", pkg));
            }
            for m in matching {
                let key = format!("{}.{}", m.package, m.unit);
                if self.loaded_std.insert(key) {
                    let mut buf = Vec::new();
                    self.load_std_module_into(m, &mut buf)?;
                    self.items.extend(buf);
                }
            }
            Ok(())
        } else {
            if segments.len() < 2 {
                return Err(format!(
                    "error: invalid import '{}' (expected e.g. 'import alloc.collections.Stack;')",
                    segments.join(".")
                ));
            }
            let pkg = segments[..segments.len() - 1].join(".");
            let unit = segments.last().unwrap().as_str();
            let Some(m) = find_std_module(&pkg, unit, self.no_std) else {
                return Err(format!("error: unknown library type '{}.{}'", pkg, unit));
            };
            let key = format!("{}.{}", m.package, m.unit);
            if self.loaded_std.insert(key) {
                let mut buf = Vec::new();
                self.load_std_module_into(m, &mut buf)?;
                self.items.extend(buf);
            }
            Ok(())
        }
    }

    fn load_user_package_import(
        &mut self,
        segments: &[String],
        wildcard: bool,
        project_root: &Path,
    ) -> Result<(), String> {
        let mut search_roots: Vec<PathBuf> = Vec::with_capacity(1 + self.include_dirs.len());
        search_roots.push(project_root.to_path_buf());
        search_roots.extend(self.include_dirs.iter().cloned());

        for root in &search_roots {
            let mut path = root.clone();
            for seg in segments {
                path.push(seg);
            }
            if wildcard {
                if path.is_dir() {
                    return self.load_dir_modules(&path, root, segments);
                }
            } else {
                path.set_extension("krp");
                if path.is_file() {
                    return self.load_file_module(&path, root);
                }
            }
        }

        let mut fallback = project_root.to_path_buf();
        for seg in segments {
            fallback.push(seg);
        }
        if wildcard {
            self.load_dir_modules(&fallback, project_root, segments)
        } else {
            fallback.set_extension("krp");
            self.load_file_module(&fallback, project_root)
        }
    }

    fn load_dir_modules(
        &mut self,
        dir: &Path,
        project_root: &Path,
        segments: &[String],
    ) -> Result<(), String> {
        let entries = fs::read_dir(dir).map_err(|e| {
            format!(
                "error: could not open package directory '{}' (for 'import {}.*;'): {}",
                dir.display(),
                segments.join("."),
                e
            )
        })?;
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("krp"))
            .collect();
        files.sort();
        for f in files {
            self.load_file_module(&f, project_root)?;
        }
        Ok(())
    }

    fn load_file_module(&mut self, path: &Path, project_root: &Path) -> Result<(), String> {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if !self.loaded_files.insert(canonical) {
            return Ok(());
        }

        let filename = path.display().to_string();
        let source = fs::read_to_string(path)
            .map_err(|e| format!("error: could not read '{}': {}", filename, e))?;

        let tokens = lex(&source).map_err(|errs| render_all(&errs, &filename, &source, self.color))?;
        let ast = parse(&tokens).map_err(|errs| render_all(&errs, &filename, &source, self.color))?;

        let dep_base = path.parent().unwrap_or_else(|| Path::new("."));
        for imp in &ast.imports {
            self.resolve_import(imp, dep_base, project_root, &filename, &source)?;
        }

        let expanded = expand_macros(&ast, &source)
            .map_err(|errs| render_all(&errs, &filename, &source, self.color))?;
        if self.verbose {
            for (m, p, sym) in &expanded.registered_routes {
                eprintln!("[macro @Route] {} {} -> {}", m, p, sym);
            }
        }
        self.items.extend(expanded.program.items);
        Ok(())
    }

    fn load_std_module_into(&mut self, m: &StdModule, out: &mut Vec<Item>) -> Result<(), String> {
        let vname = format!("<std>/{}/{}.krp", m.package.replace('.', "/"), m.unit);
        let tokens = lex(m.source).map_err(|errs| render_all(&errs, &vname, m.source, self.color))?;
        let ast = parse(&tokens).map_err(|errs| render_all(&errs, &vname, m.source, self.color))?;
        for imp in &ast.imports {
            if let ImportKind::Package { segments, wildcard } = &imp.kind {
                self.load_std_import(segments, *wildcard)?;
            }
        }
        let expanded = expand_macros(&ast, m.source)
            .map_err(|errs| render_all(&errs, &vname, m.source, self.color))?;
        for mut item in expanded.program.items {
            mark_item_std(&mut item);
            out.push(item);
        }
        Ok(())
    }
}

fn mark_class_std(c: &mut krelpin_ast::ClassDecl) {
    c.is_std = true;
    for nested in &mut c.nested_classes {
        mark_class_std(nested);
    }
}

fn mark_item_std(item: &mut Item) {
    match item {
        Item::Class(c) => mark_class_std(c),
        Item::Enum(e) => e.is_std = true,
        _ => {}
    }
}

fn has_no_std_annotation(ast: &Program) -> bool {
    ast.items.iter().any(|item| match item {
        Item::Class(c) => c.annotations.iter().any(|a| a.name == "NoStd"),
        Item::Enum(e) => e.annotations.iter().any(|a| a.name == "NoStd"),
        _ => false,
    })
}

fn find_std_module(package: &str, unit: &str, no_std: bool) -> Option<&'static StdModule> {
    STD_MODULES.iter().find(|m| {
        if no_std && m.layer == StdLayer::Std {
            return false;
        }
        m.unit == unit && (m.package == package || (!no_std && m.reexport_pkg == Some(package)))
    })
}

fn compute_package_root(file_path: &Path, ast: &Program) -> PathBuf {
    let mut dir = file_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    if let Some(pkg) = &ast.package {
        for _ in &pkg.segments {
            if let Some(parent) = dir.parent() {
                dir = parent.to_path_buf();
            }
        }
    }
    dir
}

pub fn render_all(errs: &[Diagnostic], filename: &str, source: &str, color: bool) -> String {
    errs.iter()
        .map(|d| d.render_colored(filename, source, color))
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn contains_ident(haystack: &str, ident: &str) -> bool {
    if ident.is_empty() {
        return false;
    }
    let bytes = haystack.as_bytes();
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(ident) {
        let pos = start + rel;
        let end = pos + ident.len();
        let left_ok = pos == 0 || !is_ident_byte(bytes[pos - 1]);
        let right_ok = end == bytes.len() || !is_ident_byte(bytes[end]);
        if left_ok && right_ok {
            return true;
        }
        start = pos + 1;
    }
    false
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}
