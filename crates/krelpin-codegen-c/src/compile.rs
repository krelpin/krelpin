use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const RUNTIME_SOURCES: &[(&str, &str)] = &[
    ("mem.c", include_str!("../../../runtime/mem.c")),
    ("str.c", include_str!("../../../runtime/str.c")),
    ("int.c", include_str!("../../../runtime/int.c")),
    ("float.c", include_str!("../../../runtime/float.c")),
    ("os.c", include_str!("../../../runtime/os.c")),
    ("net.c", include_str!("../../../runtime/net.c")),
    ("sync.c", include_str!("../../../runtime/sync.c")),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptLevel {
    O0,
    O1,
    O2,
    O3,
}

impl OptLevel {
    pub fn as_flag(self) -> &'static str {
        match self {
            OptLevel::O0 => "-O0",
            OptLevel::O1 => "-O1",
            OptLevel::O2 => "-O2",
            OptLevel::O3 => "-O3",
        }
    }
}

#[derive(Debug, Clone)]
pub struct CompileOptions {
    pub opt_level: OptLevel,
    pub debug_info: bool,
    pub cc: String,
    pub target: Option<String>,
    pub c_warnings: bool,
    pub verbose: bool,
    pub link_libs: Vec<String>,
    pub lib_dirs: Vec<PathBuf>,
}

impl Default for CompileOptions {
    fn default() -> Self {
        Self {
            opt_level: OptLevel::O2,
            debug_info: false,
            cc: "cc".to_string(),
            target: None,
            c_warnings: false,
            verbose: false,
            link_libs: Vec::new(),
            lib_dirs: Vec::new(),
        }
    }
}

fn ensure_runtime_objects(opts: &CompileOptions) -> Result<Vec<PathBuf>, String> {
    let target_tag = opts
        .target
        .as_deref()
        .unwrap_or("host")
        .replace(['/', '\\', ' '], "_");
    let cache_dir = std::env::temp_dir().join(format!(
        "krelpin_rt_{}_{}_{}",
        env!("CARGO_PKG_VERSION"),
        opts.opt_level.as_flag().trim_start_matches('-'),
        target_tag
    ));
    fs::create_dir_all(&cache_dir)
        .map_err(|e| format!("failed to create runtime cache dir: {}", e))?;

    let mut objs = Vec::with_capacity(RUNTIME_SOURCES.len());
    for (name, src) in RUNTIME_SOURCES {
        let src_path = cache_dir.join(name);
        let obj_path = cache_dir.join(name.replace(".c", ".o"));

        let needs_rebuild = match (fs::read_to_string(&src_path), obj_path.exists()) {
            (Ok(existing), true) => existing != *src,
            _ => true,
        };

        if needs_rebuild {
            let tmp_src = cache_dir.join(format!("{}.{}.tmp", name, std::process::id()));
            let tmp_obj = cache_dir.join(format!("{}.{}.o.tmp", name, std::process::id()));
            fs::write(&tmp_src, src)
                .map_err(|e| format!("failed to write runtime '{}': {}", name, e))?;
            let _ = fs::rename(&tmp_src, &src_path);

            let mut rt_args = vec![
                "-std=c99".to_string(),
                opts.opt_level.as_flag().to_string(),
            ];
            if let Some(t) = &opts.target {
                rt_args.push(format!("--target={}", t));
            }
            rt_args.push("-c".to_string());
            rt_args.push(src_path.display().to_string());
            rt_args.push("-o".to_string());
            rt_args.push(tmp_obj.display().to_string());

            let out = Command::new(&opts.cc)
                .args(&rt_args)
                .output()
                .map_err(|e| format!("failed to compile runtime '{}': {}", name, e))?;

            if !out.status.success() {
                let _ = fs::remove_file(&tmp_obj);
                return Err(format!(
                    "runtime '{}' compilation failed:\n{}",
                    name,
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
            let _ = fs::rename(&tmp_obj, &obj_path);
        }

        objs.push(obj_path);
    }

    Ok(objs)
}

pub fn compile_c_to_binary(
    c_source: &str,
    c_path: &Path,
    bin_path: &Path,
    opts: &CompileOptions,
) -> Result<(), String> {
    fs::write(c_path, c_source)
        .map_err(|e| format!("failed to write C file '{}': {}", c_path.display(), e))?;

    let rt_objs = ensure_runtime_objects(opts)?;

    let mut args: Vec<String> = vec![
        "-std=c99".to_string(),
        opts.opt_level.as_flag().to_string(),
    ];

    if let Some(t) = &opts.target {
        args.push(format!("--target={}", t));
    }

    if opts.debug_info {
        args.push("-g".to_string());
    }
    if opts.c_warnings {
        args.push("-Wall".to_string());
        args.push("-Wextra".to_string());
    }
    args.push(c_path.display().to_string());
    for obj in &rt_objs {
        args.push(obj.display().to_string());
    }
    args.push("-o".to_string());
    args.push(bin_path.display().to_string());
    for dir in &opts.lib_dirs {
        args.push(format!("-L{}", dir.display()));
    }
    for lib in &opts.link_libs {
        if lib.ends_with(".a") || lib.ends_with(".o") || lib.ends_with(".so") || lib.ends_with(".dylib") {
            args.push(lib.clone());
        } else {
            args.push(format!("-l{}", lib));
        }
    }
    let is_windows_target = opts
        .target
        .as_deref()
        .map(|t| t.contains("windows"))
        .unwrap_or(cfg!(windows));
    let is_wasm_target = opts
        .target
        .as_deref()
        .map(|t| t.starts_with("wasm"))
        .unwrap_or(false);
    if is_windows_target {
        args.push("-lws2_32".to_string());
    } else if !is_wasm_target {
        args.push("-lm".to_string());
        args.push("-pthread".to_string());
    }

    if opts.verbose {
        eprintln!("[cc] {} {}", opts.cc, args.join(" "));
    }

    let output = Command::new(&opts.cc)
        .args(&args)
        .output()
        .map_err(|e| format!("failed to invoke C compiler '{}': {}", opts.cc, e))?;

    if opts.c_warnings && !output.stderr.is_empty() && output.status.success() {
        eprintln!("[cc warnings]\n{}", String::from_utf8_lossy(&output.stderr));
    }

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("C compiler failed:\n{}", stderr));
    }

    Ok(())
}
