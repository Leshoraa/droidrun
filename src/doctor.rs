use std::env;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug)]
pub struct CheckResult {
    pub name: &'static str,
    pub status: Status,
    pub detail: String,
}

/// Run host environment diagnostics for Micro-AOSP execution.
pub fn run_checks() -> Vec<CheckResult> {
    vec![
        check_arch(),
        check_binder(),
        check_wayland(),
        check_gpu_dri(),
        check_container_tools(),
        check_runtime_dir(),
    ]
}

fn check_arch() -> CheckResult {
    let arch = env::consts::ARCH;
    let status = if arch == "x86_64" || arch == "aarch64" {
        Status::Ok
    } else {
        Status::Warn
    };
    let detail = if arch == "x86_64" {
        "x86_64 (needs libndk_translation/libhoudini for ARM-only .so)".to_string()
    } else {
        arch.to_string()
    };
    CheckResult {
        name: "Host CPU Arch",
        status,
        detail,
    }
}

fn check_binder() -> CheckResult {
    let has_rust_binder = Path::new("/sys/module/rust_binder").exists();
    let has_binder_linux = Path::new("/sys/module/binder_linux").exists();
    let has_dev_binder = Path::new("/dev/binder").exists() || Path::new("/dev/binderfs").exists();

    if has_rust_binder || has_binder_linux || has_dev_binder {
        let mut parts = Vec::new();
        if has_rust_binder {
            parts.push("rust_binder");
        }
        if has_binder_linux {
            parts.push("binder_linux");
        }
        if has_dev_binder {
            parts.push("/dev/binder*");
        }
        CheckResult {
            name: "Android Binder IPC",
            status: Status::Ok,
            detail: format!("available ({})", parts.join(", ")),
        }
    } else {
        CheckResult {
            name: "Android Binder IPC",
            status: Status::Fail,
            detail: "missing (load binder_linux or rust_binder kernel module)".to_string(),
        }
    }
}

fn check_wayland() -> CheckResult {
    let display = env::var("WAYLAND_DISPLAY").ok();
    let runtime_dir = env::var("XDG_RUNTIME_DIR").ok();

    match (display, runtime_dir) {
        (Some(d), Some(r)) => {
            let sock = Path::new(&r).join(&d);
            if sock.exists() {
                CheckResult {
                    name: "Wayland Compositor",
                    status: Status::Ok,
                    detail: format!("socket ready at {}", sock.display()),
                }
            } else {
                CheckResult {
                    name: "Wayland Compositor",
                    status: Status::Warn,
                    detail: format!("WAYLAND_DISPLAY={d}, but socket not found at {}", sock.display()),
                }
            }
        }
        _ => CheckResult {
            name: "Wayland Compositor",
            status: Status::Warn,
            detail: "WAYLAND_DISPLAY or XDG_RUNTIME_DIR not set".to_string(),
        },
    }
}

fn check_gpu_dri() -> CheckResult {
    let dri_path = Path::new("/dev/dri");
    if !dri_path.exists() {
        return CheckResult {
            name: "GPU / DRM Render Node",
            status: Status::Fail,
            detail: "/dev/dri not found".to_string(),
        };
    }

    let mut nodes = Vec::new();
    if let Ok(entries) = fs::read_dir(dri_path) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("renderD") {
                nodes.push(name);
            }
        }
    }
    nodes.sort();

    if nodes.is_empty() {
        CheckResult {
            name: "GPU / DRM Render Node",
            status: Status::Warn,
            detail: "no /dev/dri/renderD* found (will fallback to software rendering)".to_string(),
        }
    } else {
        CheckResult {
            name: "GPU / DRM Render Node",
            status: Status::Ok,
            detail: format!("available ({})", nodes.join(", ")),
        }
    }
}

fn check_container_tools() -> CheckResult {
    let has_lxc = command_exists("lxc-start");
    let has_unshare = command_exists("unshare");
    let has_adb = command_exists("adb");

    if has_lxc || has_unshare {
        CheckResult {
            name: "Namespace / Container",
            status: Status::Ok,
            detail: format!(
                "lxc-start={}, unshare={}, adb={}",
                yes_no(has_lxc),
                yes_no(has_unshare),
                yes_no(has_adb)
            ),
        }
    } else {
        CheckResult {
            name: "Namespace / Container",
            status: Status::Fail,
            detail: "neither lxc-start nor unshare found in PATH".to_string(),
        }
    }
}

fn check_runtime_dir() -> CheckResult {
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let base = Path::new(&home).join(".local/share/droidrun");
    let rootfs = base.join("rootfs");

    if rootfs.exists() {
        CheckResult {
            name: "Micro-AOSP Runtime",
            status: Status::Ok,
            detail: format!("initialized at {}", base.display()),
        }
    } else {
        CheckResult {
            name: "Micro-AOSP Runtime",
            status: Status::Warn,
            detail: format!("not initialized yet (run `droidrun init`, path: {})", base.display()),
        }
    }
}

fn command_exists(bin: &str) -> bool {
    let Some(paths) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&paths).any(|dir| dir.join(bin).is_file())
}

fn yes_no(b: bool) -> &'static str {
    if b {
        "yes"
    } else {
        "no"
    }
}

pub fn print_report() -> bool {
    println!("droidrun host diagnostics\n=========================");
    let results = run_checks();
    let mut all_ok = true;
    for r in &results {
        let tag = match r.status {
            Status::Ok => "[OK]  ",
            Status::Warn => "[WARN]",
            Status::Fail => {
                all_ok = false;
                "[FAIL]"
            }
        };
        println!("{tag} {:<24} {}", r.name, r.detail);
    }
    all_ok
}
