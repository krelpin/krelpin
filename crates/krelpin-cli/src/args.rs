use krelpin_codegen_c::{CompileOptions, OptLevel};
use std::io::IsTerminal;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmitKind {
    Tokens,
    Ast,
    Expanded,
    Mir,
    C,
    Bin,
}

impl EmitKind {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "tokens" => Ok(EmitKind::Tokens),
            "ast" => Ok(EmitKind::Ast),
            "expanded" => Ok(EmitKind::Expanded),
            "mir" => Ok(EmitKind::Mir),
            "c" => Ok(EmitKind::C),
            "bin" => Ok(EmitKind::Bin),
            other => Err(format!(
                "unknown emit target '{}' (expected: tokens, ast, expanded, mir, c, bin)",
                other
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    Auto,
    Always,
    Never,
}

impl ColorMode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "auto" => Ok(ColorMode::Auto),
            "always" => Ok(ColorMode::Always),
            "never" => Ok(ColorMode::Never),
            other => Err(format!(
                "unknown color mode '{}' (expected: auto, always, never)",
                other
            )),
        }
    }

    pub fn should_color_stderr(self) -> bool {
        match self {
            ColorMode::Always => true,
            ColorMode::Never => false,
            ColorMode::Auto => std::io::stderr().is_terminal(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DriverConfig {
    pub compile_opts: CompileOptions,
    pub include_dirs: Vec<PathBuf>,
    pub no_std: bool,
    pub timings: bool,
    pub color: ColorMode,
}

impl Default for DriverConfig {
    fn default() -> Self {
        Self {
            compile_opts: CompileOptions::default(),
            include_dirs: Vec::new(),
            no_std: false,
            timings: false,
            color: ColorMode::Auto,
        }
    }
}

#[derive(Debug)]
pub enum Command {
    Version,
    Help(Option<String>),
    Build {
        input: PathBuf,
        output: Option<PathBuf>,
        emit: EmitKind,
        keep_c: Option<PathBuf>,
        config: DriverConfig,
    },
    Run {
        input: PathBuf,
        program_args: Vec<String>,
        config: DriverConfig,
    },
    Check {
        input: PathBuf,
        config: DriverConfig,
    },
    Dump {
        kind: EmitKind,
        input: PathBuf,
        config: DriverConfig,
    },
}

pub fn version_string() -> String {
    format!(
        "krelpin {} ({}-{})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        std::env::consts::OS
    )
}

pub fn parse_args(args: &[String]) -> Result<Command, String> {
    if args.len() < 2 {
        return Ok(Command::Help(None));
    }

    match args[1].as_str() {
        "-V" | "--version" | "version" => Ok(Command::Version),
        "-h" | "--help" => Ok(Command::Help(None)),
        "help" => Ok(Command::Help(args.get(2).cloned())),
        "build" => parse_build(&args[2..]),
        "run" => parse_run(&args[2..]),
        "check" => parse_check(&args[2..]),
        "dump" => parse_dump(&args[2..]),
        "emit-c" => {
            let mut rest = vec!["c".to_string()];
            rest.extend_from_slice(&args[2..]);
            parse_dump(&rest)
        }
        other => Err(format!(
            "unknown subcommand '{}'. Run 'krelpin --help' for usage.",
            other
        )),
    }
}

fn parse_build(args: &[String]) -> Result<Command, String> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        return Ok(Command::Help(Some("build".to_string())));
    }

    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut emit = EmitKind::Bin;
    let mut keep_c: Option<PathBuf> = None;
    let mut config = DriverConfig::default();

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if let Some(consumed) = parse_common_flag(args, i, &mut config)? {
            i += consumed;
            continue;
        }
        match arg {
            "-o" | "--output" => {
                let val = next_val(args, i, arg)?;
                output = Some(PathBuf::from(val));
                i += 2;
            }
            "--emit" => {
                let val = next_val(args, i, arg)?;
                emit = EmitKind::parse(val)?;
                i += 2;
            }
            "--keep-c" => {
                let val = next_val(args, i, arg)?;
                keep_c = Some(PathBuf::from(val));
                i += 2;
            }
            s if s.starts_with("--emit=") => {
                emit = EmitKind::parse(&s["--emit=".len()..])?;
                i += 1;
            }
            s if s.starts_with('-') => return Err(format!("unknown build flag '{}'", s)),
            path => {
                if input.is_some() {
                    return Err(format!("unexpected extra positional argument '{}'", path));
                }
                input = Some(PathBuf::from(path));
                i += 1;
            }
        }
    }

    let input = input.ok_or_else(|| "missing input file for 'build'".to_string())?;
    Ok(Command::Build {
        input,
        output,
        emit,
        keep_c,
        config,
    })
}

fn parse_run(args: &[String]) -> Result<Command, String> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        return Ok(Command::Help(Some("run".to_string())));
    }

    let mut input: Option<PathBuf> = None;
    let mut program_args = Vec::new();
    let mut config = DriverConfig::default();

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--" {
            program_args.extend_from_slice(&args[i + 1..]);
            break;
        }
        if let Some(consumed) = parse_common_flag(args, i, &mut config)? {
            i += consumed;
            continue;
        }
        if arg.starts_with('-') {
            return Err(format!("unknown run flag '{}'", arg));
        }
        if input.is_some() {
            return Err(format!(
                "unexpected extra positional argument '{}' (use '--' before program args)",
                arg
            ));
        }
        input = Some(PathBuf::from(arg));
        i += 1;
    }

    let input = input.ok_or_else(|| "missing input file for 'run'".to_string())?;
    Ok(Command::Run {
        input,
        program_args,
        config,
    })
}

fn parse_check(args: &[String]) -> Result<Command, String> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        return Ok(Command::Help(Some("check".to_string())));
    }

    let mut input: Option<PathBuf> = None;
    let mut config = DriverConfig::default();

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if let Some(consumed) = parse_common_flag(args, i, &mut config)? {
            i += consumed;
            continue;
        }
        if arg.starts_with('-') {
            return Err(format!("unknown check flag '{}'", arg));
        }
        if input.is_some() {
            return Err(format!("unexpected extra positional argument '{}'", arg));
        }
        input = Some(PathBuf::from(arg));
        i += 1;
    }

    let input = input.ok_or_else(|| "missing input file for 'check'".to_string())?;
    Ok(Command::Check { input, config })
}

fn parse_dump(args: &[String]) -> Result<Command, String> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        return Ok(Command::Help(Some("dump".to_string())));
    }
    if args.len() < 2 {
        return Err("usage: krelpin dump <tokens|ast|expanded|mir|c> <file.krp>".to_string());
    }

    let kind = EmitKind::parse(&args[0])?;
    if kind == EmitKind::Bin {
        return Err("cannot dump binary; use 'tokens', 'ast', 'expanded', 'mir', or 'c'".to_string());
    }

    let mut input: Option<PathBuf> = None;
    let mut config = DriverConfig::default();

    let mut i = 1;
    while i < args.len() {
        let arg = args[i].as_str();
        if let Some(consumed) = parse_common_flag(args, i, &mut config)? {
            i += consumed;
            continue;
        }
        if arg.starts_with('-') {
            return Err(format!("unknown dump flag '{}'", arg));
        }
        input = Some(PathBuf::from(arg));
        i += 1;
    }

    let input = input.ok_or_else(|| "missing input file for 'dump'".to_string())?;
    Ok(Command::Dump {
        kind,
        input,
        config,
    })
}

fn parse_common_flag(
    args: &[String],
    i: usize,
    config: &mut DriverConfig,
) -> Result<Option<usize>, String> {
    match args[i].as_str() {
        "-O0" => {
            config.compile_opts.opt_level = OptLevel::O0;
            Ok(Some(1))
        }
        "-O1" => {
            config.compile_opts.opt_level = OptLevel::O1;
            Ok(Some(1))
        }
        "-O2" => {
            config.compile_opts.opt_level = OptLevel::O2;
            Ok(Some(1))
        }
        "-O3" | "--release" => {
            config.compile_opts.opt_level = OptLevel::O3;
            Ok(Some(1))
        }
        "-g" | "--debug" => {
            config.compile_opts.debug_info = true;
            Ok(Some(1))
        }
        "--no-std" => {
            config.no_std = true;
            Ok(Some(1))
        }
        "-W" | "--c-warnings" => {
            config.compile_opts.c_warnings = true;
            Ok(Some(1))
        }
        "-v" | "--verbose" => {
            config.compile_opts.verbose = true;
            Ok(Some(1))
        }
        "--timings" => {
            config.timings = true;
            Ok(Some(1))
        }
        "--cc" => {
            let val = next_val(args, i, "--cc")?;
            config.compile_opts.cc = val.to_string();
            Ok(Some(2))
        }
        "--target" => {
            let val = next_val(args, i, "--target")?;
            config.compile_opts.target = Some(val.to_string());
            Ok(Some(2))
        }
        s if s.starts_with("--target=") => {
            config.compile_opts.target = Some(s["--target=".len()..].to_string());
            Ok(Some(1))
        }
        "-l" | "--link" => {
            let val = next_val(args, i, "--link")?;
            config.compile_opts.link_libs.push(val.to_string());
            Ok(Some(2))
        }
        "-I" | "--include" => {
            let val = next_val(args, i, "--include")?;
            config.include_dirs.push(PathBuf::from(val));
            Ok(Some(2))
        }
        "-L" | "--lib-dir" => {
            let val = next_val(args, i, "--lib-dir")?;
            config.compile_opts.lib_dirs.push(PathBuf::from(val));
            Ok(Some(2))
        }
        "--color" => {
            let val = next_val(args, i, "--color")?;
            config.color = ColorMode::parse(val)?;
            Ok(Some(2))
        }
        s if s.starts_with("--color=") => {
            config.color = ColorMode::parse(&s["--color=".len()..])?;
            Ok(Some(1))
        }
        _ => Ok(None),
    }
}

fn next_val<'a>(args: &'a [String], i: usize, flag: &str) -> Result<&'a str, String> {
    args.get(i + 1)
        .map(|s| s.as_str())
        .ok_or_else(|| format!("flag '{}' requires a value", flag))
}

pub fn print_help(topic: Option<&str>) {
    match topic {
        Some("build") => {
            println!("Usage: krelpin build <file.krp> [OPTIONS]\n");
            println!("Compile a Krelpin source file to a native binary or intermediate representation.\n");
            println!("Options:");
            println!("  -o, --output <path>            Output file path");
            println!("  --emit <tokens|ast|mir|c|bin>  Artifact to emit (default: bin)");
            println!("  --keep-c <path>                Save intermediate C99 source to path");
            println!("  -O0, -O1, -O2, -O3, --release  Optimization level (default: -O2, --release = -O3)");
            println!("  -g, --debug                    Include native debug symbols");
            println!("  --no-std                       Disable 'std' OS layer (only 'core' and 'alloc' available)");
            println!("  -l, --link <lib>               Link against native library");
            println!("  -L, --lib-dir <dir>            Add native library search directory");
            println!("  --cc <compiler>                C compiler binary to invoke (default: cc)");
            println!("  -W, --c-warnings               Enable -Wall -Wextra on generated C");
            println!("  -v, --verbose                  Show compilation phases and cc command");
            println!("  --timings                      Print per-phase compilation timings");
            println!("  --color <auto|always|never>    Diagnostic color output");
        }
        Some("run") => {
            println!("Usage: krelpin run <file.krp> [OPTIONS] [-- <program-args...>]\n");
            println!("Compile a Krelpin source file to a temporary native binary and execute it.\n");
            println!("Options:");
            println!("  -O0..-O3, --release, -g, -l <lib>, -L <dir>, --cc <cc>, -v, --timings, --color <mode>");
        }
        Some("check") => {
            println!("Usage: krelpin check <file.krp> [OPTIONS]\n");
            println!("Run lexer, parser, type checker, and borrow checker without codegen.\n");
            println!("Options:");
            println!("  -v, --verbose, --timings, --color <auto|always|never>");
        }
        Some("dump") => {
            println!("Usage: krelpin dump <tokens|ast|expanded|mir|c> <file.krp> [OPTIONS]\n");
            println!("Inspect compiler intermediate representations for debugging.");
        }
        _ => {
            println!("{}\n", version_string());
            println!("Usage: krelpin <COMMAND> [OPTIONS]\n");
            println!("Commands:");
            println!("  build <file.krp>               Compile to native binary or IR (--emit)");
            println!("  run   <file.krp> [-- args...]  Compile and execute native binary");
            println!("  check <file.krp>               Fast type + borrow check (no C codegen)");
            println!("  dump  <stage> <file.krp>       Dump tokens, ast, expanded, mir, or c");
            println!("  version                        Print compiler version and target");
            println!("  help  [command]                Show help for a command\n");
            println!("Global Flags:");
            println!("  -V, --version                  Print compiler version");
            println!("  -h, --help                     Print help information");
        }
    }
}
