mod args;
mod modules;
mod pipeline;

use args::{parse_args, print_help, version_string, Command, EmitKind};
use pipeline::{check_only, run_pipeline, EmittedArtifact};
use std::env;
use std::fs;
use std::process::{self, Command as SysCommand};

fn main() {
    let raw_args: Vec<String> = env::args().collect();
    let cmd = match parse_args(&raw_args) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("error: {}", err);
            process::exit(1);
        }
    };

    match cmd {
        Command::Version => {
            println!("{}", version_string());
        }
        Command::Help(topic) => {
            print_help(topic.as_deref());
        }
        Command::Check { input, config } => {
            if let Err(err) = check_only(&input, &config) {
                eprintln!("{}", err);
                process::exit(1);
            }
            println!("ok: '{}' passed type & borrow checks.", input.display());
        }
        Command::Dump {
            kind,
            input,
            config,
        } => match run_pipeline(&input, kind, None, None, &config) {
            Ok(EmittedArtifact::Text(text)) => print!("{}", text),
            Ok(EmittedArtifact::Binary) => {}
            Err(err) => {
                eprintln!("{}", err);
                process::exit(1);
            }
        },
        Command::Build {
            input,
            output,
            emit,
            keep_c,
            config,
        } => {
            let out_path = output.unwrap_or_else(|| match emit {
                EmitKind::Bin => input.with_extension(""),
                EmitKind::C => input.with_extension("c"),
                EmitKind::Mir => input.with_extension("mir.txt"),
                EmitKind::Ast => input.with_extension("ast.txt"),
                EmitKind::Expanded => input.with_extension("expanded.txt"),
                EmitKind::Tokens => input.with_extension("tokens.txt"),
            });

            match run_pipeline(&input, emit, Some(&out_path), keep_c.as_deref(), &config) {
                Ok(EmittedArtifact::Binary) => {
                    println!("built native binary: {}", out_path.display());
                }
                Ok(EmittedArtifact::Text(text)) => {
                    if let Err(e) = fs::write(&out_path, text) {
                        eprintln!("error: failed to write '{}': {}", out_path.display(), e);
                        process::exit(1);
                    }
                    println!("emitted {:?}: {}", emit, out_path.display());
                }
                Err(err) => {
                    eprintln!("{}", err);
                    process::exit(1);
                }
            }
        }
        Command::Run {
            input,
            program_args,
            config,
        } => {
            let tmp_bin = env::temp_dir().join(format!("krelpin_run_{}", process::id()));
            if let Err(err) =
                run_pipeline(&input, EmitKind::Bin, Some(&tmp_bin), None, &config)
            {
                eprintln!("{}", err);
                process::exit(1);
            }
            let status = SysCommand::new(&tmp_bin).args(&program_args).status();
            let _ = fs::remove_file(&tmp_bin);
            match status {
                Ok(s) => process::exit(s.code().unwrap_or(1)),
                Err(e) => {
                    eprintln!("error: failed to execute binary: {}", e);
                    process::exit(1);
                }
            }
        }
    }
}
