use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(output) = Command::new("where.exe").arg("rc.exe").output() {
        if output.status.success() {
            if let Some(first) = String::from_utf8_lossy(&output.stdout).lines().next() {
                let candidate = PathBuf::from(first.trim());
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    let kits_root = env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"))
        .join("Windows Kits")
        .join("10")
        .join("bin");

    let mut versions: Vec<PathBuf> = fs::read_dir(&kits_root)
        .ok()?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.is_dir())
        .collect();
    versions.sort();
    versions.reverse();

    for ver in versions {
        let candidate = ver.join("x64").join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=arcpi.rc");
    println!("cargo:rerun-if-changed=../../assets/arcpi.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = match env::var_os("OUT_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => {
            println!("cargo:warning=OUT_DIR not set; skipping Windows icon embedding");
            return;
        }
    };
    let rc_path = Path::new("arcpi.rc");
    let ico_path = Path::new("../../assets/arcpi.ico");
    if !rc_path.is_file() || !ico_path.is_file() {
        panic!("missing arcpi.rc or ../../assets/arcpi.ico");
    }

    let rc_exe = match find_rc_exe() {
        Some(path) => path,
        None => panic!("rc.exe not found in PATH or Windows Kits 10 SDK"),
    };

    let res_path = out_dir.join("arcpi.res");
    let status = Command::new(&rc_exe)
        .args(["/nologo", "/fo"])
        .arg(&res_path)
        .arg(rc_path)
        .status()
        .unwrap_or_else(|err| panic!("failed to run {}: {err}", rc_exe.display()));

    if !status.success() {
        panic!("rc.exe exited with status {status}");
    }

    println!("cargo:rustc-link-arg-bin=arcpi-app={}", res_path.display());
}
