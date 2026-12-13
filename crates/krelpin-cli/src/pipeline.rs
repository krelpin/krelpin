use crate::args::{DriverConfig, EmitKind};
use crate::modules::{render_all, ModuleLoader};
use krelpin_borrowck::check_borrows;
use krelpin_codegen_c::{compile_c_to_binary, emit_c};
use krelpin_lexer::lex;
use krelpin_mir::{lower_program, MirProgram};
use krelpin_parser::parse;
use krelpin_sema::check_program;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Timings {
    pub phases: Vec<(&'static str, Duration)>,
}

impl Timings {
    fn record(&mut self, name: &'static str, start: Instant, verbose: bool) {
        let elapsed = start.elapsed();
        if verbose {
            eprintln!("[phase] {:<10} {:.2?}", name, elapsed);
        }
        self.phases.push((name, elapsed));
    }

    pub fn print_summary(&self) {
        let total: Duration = self.phases.iter().map(|(_, d)| *d).sum();
        eprintln!("--- Compilation Timings ---");
        for (name, dur) in &self.phases {
            eprintln!("  {:<12} {:>8.2?}", name, dur);
        }
        eprintln!("  {:<12} {:>8.2?}", "total", total);
    }
}

pub enum EmittedArtifact {
    Text(String),
    Binary,
}

pub fn run_pipeline(
    path: &Path,
    emit: EmitKind,
    out_bin: Option<&Path>,
    keep_c: Option<&Path>,
    config: &DriverConfig,
) -> Result<EmittedArtifact, String> {
    let color = config.color.should_color_stderr();
    let verbose = config.compile_opts.verbose;
    let mut timings = Timings::default();

    let filename = path.display().to_string();
    let source = fs::read_to_string(path)
        .map_err(|e| format!("error: could not read '{}': {}", filename, e))?;

    let t = Instant::now();
    let tokens = lex(&source).map_err(|errs| render_all(&errs, &filename, &source, color))?;
    timings.record("lex", t, verbose);
    if emit == EmitKind::Tokens {
        if config.timings {
            timings.print_summary();
        }
        return Ok(EmittedArtifact::Text(format!("{:#?}\n", tokens)));
    }

    let t = Instant::now();
    let ast = parse(&tokens).map_err(|errs| render_all(&errs, &filename, &source, color))?;
    timings.record("parse", t, verbose);
    if emit == EmitKind::Ast {
        if config.timings {
            timings.print_summary();
        }
        return Ok(EmittedArtifact::Text(format!("{:#?}\n", ast)));
    }

    let t = Instant::now();
    let loader = ModuleLoader::new(config.include_dirs.clone(), config.no_std, color, verbose);
    let merged_program = loader.load_root(path, &source, &ast)?;
    timings.record("macro", t, verbose);
    if emit == EmitKind::Expanded {
        if config.timings {
            timings.print_summary();
        }
        return Ok(EmittedArtifact::Text(format!("{:#?}\n", merged_program)));
    }

    let t = Instant::now();
    let typed =
        check_program(&merged_program).map_err(|errs| render_all(&errs, &filename, &source, color))?;
    timings.record("sema", t, verbose);
    for w in &typed.warnings {
        if w.span.end > w.span.start && w.span.end <= source.len() {
            let slice = &source[w.span.start..w.span.end];
            if slice.contains("=") || slice.contains("var ") {
                eprintln!("{}", w.render_colored(&filename, &source, color));
            }
        }
    }

    let t = Instant::now();
    check_borrows(&typed).map_err(|errs| render_all(&errs, &filename, &source, color))?;
    timings.record("borrowck", t, verbose);

    let t = Instant::now();
    let mir: MirProgram = lower_program(&typed);
    timings.record("mir", t, verbose);
    if emit == EmitKind::Mir {
        if config.timings {
            timings.print_summary();
        }
        return Ok(EmittedArtifact::Text(format!("{:#?}\n", mir)));
    }

    let t = Instant::now();
    let c_source = emit_c(&mir);
    timings.record("codegen-c", t, verbose);
    if emit == EmitKind::C {
        if config.timings {
            timings.print_summary();
        }
        return Ok(EmittedArtifact::Text(c_source));
    }

    let bin_path =
        out_bin.ok_or_else(|| "internal error: missing output binary path".to_string())?;
    let tmp_c = match keep_c {
        Some(p) => p.to_path_buf(),
        None => std::env::temp_dir().join(format!("krelpin_{}.c", std::process::id())),
    };
    let mut compile_opts = config.compile_opts.clone();
    for lib in mir.link_libs.iter().cloned() {
        if !compile_opts.link_libs.contains(&lib) {
            compile_opts.link_libs.push(lib);
        }
    }

    let t = Instant::now();
    compile_c_to_binary(&c_source, &tmp_c, bin_path, &compile_opts)?;
    timings.record("cc", t, verbose);

    if keep_c.is_none() {
        let _ = fs::remove_file(&tmp_c);
    }

    if config.timings {
        timings.print_summary();
    }

    Ok(EmittedArtifact::Binary)
}

pub fn check_only(path: &Path, config: &DriverConfig) -> Result<(), String> {
    let _ = run_pipeline(path, EmitKind::Mir, None, None, config)?;
    Ok(())
}
