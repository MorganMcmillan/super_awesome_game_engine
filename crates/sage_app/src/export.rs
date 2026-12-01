//! Desktop export (design doc 10.5, Milestone 6): turns a built game into a
//! folder that runs on a machine with no Python installed.
//!
//! ```text
//! <out>/
//!   <name>[.exe]        the game's executable
//!   <name>.sh           Linux only: starts it with ./lib on the library path
//!   lib/libpython*.so   Linux: the interpreter's shared library
//!   python3*.dll        Windows: the interpreter's DLL, next to the exe
//!   python/lib/pythonX.Y/...   (Windows: python/Lib and python/DLLs)
//!   assets/             the game's asset folder, if it has one
//! ```
//!
//! No new file format: it is a plain folder copy. The interpreter finds its
//! files through [`sage_script::bundled_home`]. Linux is built and tested;
//! the Windows branch follows CPython's documented layout but has not been
//! run, and macOS is not supported yet.

use std::fs;
use std::path::{Path, PathBuf};

use pyo3::prelude::*;

/// What to export.
pub struct Export {
    /// File name of the game, without extension.
    pub name: String,
    /// The built executable (usually `std::env::current_exe()`).
    pub exe: PathBuf,
    /// The folder to create. It must not exist yet, so nothing is overwritten.
    pub out: PathBuf,
    /// The game's asset folder, copied to `assets/`.
    pub assets: Option<PathBuf>,
}

/// Folders of the standard library that a game never needs.
const SKIP_TOP: &[&str] = &[
    "test",
    "idlelib",
    "tkinter",
    "turtledemo",
    "ensurepip",
    "site-packages",
    "lib2to3",
];

/// The folder of the game's assets when running from an export (`assets/`
/// next to the executable), otherwise `dev`.
pub fn asset_dir(dev: &str) -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|e| Some(e.parent()?.join("assets")))
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| PathBuf::from(dev))
}

fn copy_tree(from: &Path, to: &Path, top: bool, count: &mut usize) -> Result<(), String> {
    let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    fs::create_dir_all(to).map_err(|e| io(to, e))?;
    let mut entries: Vec<_> = fs::read_dir(from)
        .map_err(|e| io(from, e))?
        .collect::<Result<_, _>>()
        .map_err(|e| io(from, e))?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name();
        let name_s = name.to_string_lossy();
        let path = entry.path();
        if path.is_dir() {
            if name_s == "__pycache__" || (top && SKIP_TOP.contains(&name_s.as_ref())) {
                continue;
            }
            if top && name_s.starts_with("config-") {
                continue;
            }
            copy_tree(&path, &to.join(&name), false, count)?;
        } else if !name_s.ends_with(".pyc") {
            fs::copy(&path, to.join(&name)).map_err(|e| io(&path, e))?;
            *count += 1;
        }
    }
    Ok(())
}

/// Asks the running interpreter where its files are: the standard library,
/// its Python version and (Windows) the base prefix.
fn interpreter() -> Result<(PathBuf, (u8, u8), PathBuf), String> {
    sage_script::init().map_err(|e| e.to_string())?;
    Python::attach(|py| -> PyResult<_> {
        let sysconfig = py.import("sysconfig")?;
        let stdlib: String = sysconfig.call_method1("get_path", ("stdlib",))?.extract()?;
        let sys = py.import("sys")?;
        let v = sys.getattr("version_info")?;
        let base: String = sys.getattr("base_prefix")?.extract()?;
        Ok((
            PathBuf::from(stdlib),
            (v.get_item(0)?.extract()?, v.get_item(1)?.extract()?),
            PathBuf::from(base),
        ))
    })
    .map_err(|e| format!("asking Python for its paths: {e}"))
}

/// The `libpython` the executable links, found with `ldd`.
#[cfg(target_os = "linux")]
fn shared_library(exe: &Path) -> Result<PathBuf, String> {
    let out = std::process::Command::new("ldd")
        .arg(exe)
        .output()
        .map_err(|e| format!("ldd: {e}"))?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.trim_start().starts_with("libpython"))
        .find_map(|l| {
            l.split("=>")
                .nth(1)?
                .split_whitespace()
                .next()
                .map(PathBuf::from)
        })
        .ok_or_else(|| {
            format!(
                "{} does not link a shared libpython (a static one needs no copy, but then \
                 the standard library is still needed)",
                exe.display()
            )
        })
}

/// Makes the folder. Returns one line per step, for the command to print.
pub fn export(plan: &Export) -> Result<Vec<String>, String> {
    let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    if plan.out.exists() {
        return Err(format!(
            "{} exists; choose a new folder",
            plan.out.display()
        ));
    }
    let (stdlib, (major, minor), base) = interpreter()?;
    let _ = &base;
    let mut log = Vec::new();
    fs::create_dir_all(&plan.out).map_err(|e| io(&plan.out, e))?;

    // The executable.
    let exe_name = if cfg!(windows) {
        format!("{}.exe", plan.name)
    } else {
        plan.name.clone()
    };
    let exe_out = plan.out.join(&exe_name);
    fs::copy(&plan.exe, &exe_out).map_err(|e| io(&plan.exe, e))?;
    log.push(format!("{exe_name}: copied"));

    // The interpreter's library.
    #[cfg(target_os = "linux")]
    {
        let lib = shared_library(&plan.exe)?;
        let libdir = plan.out.join("lib");
        fs::create_dir_all(&libdir).map_err(|e| io(&libdir, e))?;
        let file = lib.file_name().ok_or("libpython has no file name")?;
        fs::copy(&lib, libdir.join(file)).map_err(|e| io(&lib, e))?;
        let launcher = format!(
            "#!/bin/sh\nhere=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n\
             LD_LIBRARY_PATH=\"$here/lib${{LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}}\" \
             exec \"$here/{}\" \"$@\"\n",
            plan.name
        );
        let sh = plan.out.join(format!("{}.sh", plan.name));
        fs::write(&sh, launcher).map_err(|e| io(&sh, e))?;
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&sh, fs::Permissions::from_mode(0o755)).map_err(|e| io(&sh, e))?;
        log.push(format!("lib/{}: copied", file.to_string_lossy()));
        log.push(format!("{}.sh: written", plan.name));
    }
    #[cfg(windows)]
    {
        let dll = format!("python{major}{minor}.dll");
        let src = base.join(&dll);
        fs::copy(&src, plan.out.join(&dll)).map_err(|e| io(&src, e))?;
        let dlls = base.join("DLLs");
        let mut n = 0;
        copy_tree(&dlls, &plan.out.join("python").join("DLLs"), false, &mut n)?;
        log.push(format!("{dll}: copied (not tested on this machine)"));
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    return Err("export supports Linux and Windows so far".into());

    // The standard library.
    #[cfg(not(windows))]
    let lib_out = plan
        .out
        .join("python")
        .join("lib")
        .join(format!("python{major}.{minor}"));
    #[cfg(windows)]
    let lib_out = plan.out.join("python").join("Lib");
    let mut n = 0;
    copy_tree(&stdlib, &lib_out, true, &mut n)?;
    log.push(format!("python: {n} standard library files"));

    // Assets.
    if let Some(assets) = &plan.assets {
        let mut n = 0;
        copy_tree(assets, &plan.out.join("assets"), false, &mut n)?;
        log.push(format!("assets: {n} files"));
    }
    Ok(log)
}

/// The `export --out DIR` command of a game.
pub fn command(name: &str, assets: &str, out: Option<&str>) -> Result<(), String> {
    let out = out.ok_or("export needs --out DIR")?;
    let plan = Export {
        name: name.into(),
        exe: std::env::current_exe().map_err(|e| e.to_string())?,
        out: PathBuf::from(out),
        assets: Path::new(assets).is_dir().then(|| PathBuf::from(assets)),
    };
    for line in export(&plan)? {
        println!("{line}");
    }
    println!("exported to {out}");
    Ok(())
}

/// Every directory `sys.path` names, for checking that a bundled interpreter
/// reads nothing from the machine around it.
pub fn python_paths() -> Result<Vec<String>, String> {
    sage_script::init().map_err(|e| e.to_string())?;
    Python::attach(|py| -> PyResult<Vec<String>> { py.import("sys")?.getattr("path")?.extract() })
        .map_err(|e| e.to_string())
}
