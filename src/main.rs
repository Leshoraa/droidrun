mod apk;
mod doctor;
mod runtime;

use std::env;
use std::path::Path;
use std::process;

fn print_usage() {
    println!(
        "droidrun - Micro-AOSP Native Android App Runner (Linux/Wayland)\n\n\
         USAGE:\n\
         \tdroidrun doctor                 Check host kernel, Binder, Wayland & GPU readiness\n\
         \tdroidrun inspect <app.apk>      Inspect APK package, ABIs, DEX & ARM translation needs\n\
         \tdroidrun init                   Initialize ~/.local/share/droidrun workspace & LXC config\n\
         \tdroidrun prepare-rootfs [dir]   Strip AOSP/Waydroid images into Micro-AOSP rootfs\n\
         \tdroidrun daemon <start|stop|status>  Manage pre-warmed Micro-AOSP daemon\n\
         \tdroidrun run <app.apk>          Install and launch APK in native Wayland window"
    );
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let Some(cmd) = args.get(1).map(String::as_str) else {
        print_usage();
        process::exit(1);
    };

    match cmd {
        "doctor" => {
            let ok = doctor::print_report();
            if !ok {
                process::exit(1);
            }
        }
        "inspect" => {
            let Some(apk_path) = args.get(2) else {
                eprintln!("Usage: droidrun inspect <app.apk>");
                process::exit(1);
            };
            match apk::inspect_apk(Path::new(apk_path)) {
                Ok(summary) => {
                    println!("APK: {apk_path}");
                    if let Some(pkg) = &summary.package_name {
                        println!("  Package Name   : {pkg}");
                    }
                    println!("  Valid Manifest : {}", summary.has_manifest);
                    println!("  Total Entries  : {}", summary.total_entries);
                    println!("  DEX Files      : {}", summary.dex_files.join(", "));
                    let abis: Vec<&str> = summary.abis.iter().map(String::as_str).collect();
                    println!(
                        "  Native ABIs    : {}",
                        if abis.is_empty() { "none (pure Java/Kotlin)".to_string() } else { abis.join(", ") }
                    );
                    println!(
                        "  ARM Translation: {}",
                        if summary.needs_arm_translation() {
                            "REQUIRED (no x86_64 .so found)"
                        } else {
                            "not required (native x86_64 or pure DEX)"
                        }
                    );
                }
                Err(e) => {
                    eprintln!("Failed to inspect APK '{apk_path}': {e}");
                    process::exit(1);
                }
            }
        }
        "init" => match runtime::init_workspace() {
            Ok(paths) => {
                println!("Initialized droidrun workspace:");
                println!("  Base   : {}", paths.base.display());
                println!("  RootFS : {}", paths.rootfs.display());
                println!("  Data   : {}", paths.data.display());
                println!("  Config : {}", paths.config.display());
                println!("\nNext: populate {} with your stripped Micro-AOSP rootfs.", paths.rootfs.display());
            }
            Err(e) => {
                eprintln!("Failed to initialize workspace: {e}");
                process::exit(1);
            }
        },
        "prepare-rootfs" => {
            let img_dir = args
                .get(2)
                .map(String::as_str)
                .unwrap_or("/var/lib/waydroid/images");
            let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/strip-aosp.sh");
            println!("Running Micro-AOSP stripper: {} {}", script.display(), img_dir);
            let status = process::Command::new("bash")
                .arg(&script)
                .arg(img_dir)
                .status();
            match status {
                Ok(s) if s.success() => {}
                Ok(s) => {
                    eprintln!("strip-aosp.sh exited with {s}");
                    process::exit(1);
                }
                Err(e) => {
                    eprintln!("Failed to run strip-aosp.sh: {e}");
                    process::exit(1);
                }
            }
        }
        "daemon" => {
            let sub = args.get(2).map(String::as_str).unwrap_or("status");
            match sub {
                "status" => println!("Micro-AOSP daemon: {}", runtime::daemon_status()),
                "start" => match runtime::start_daemon() {
                    Ok(()) => println!("Micro-AOSP daemon started."),
                    Err(e) => {
                        eprintln!("Failed to start daemon: {e}");
                        process::exit(1);
                    }
                },
                "stop" => match runtime::stop_daemon() {
                    Ok(()) => println!("Micro-AOSP daemon stopped."),
                    Err(e) => {
                        eprintln!("Failed to stop daemon: {e}");
                        process::exit(1);
                    }
                },
                other => {
                    eprintln!("Unknown daemon subcommand '{other}' (use start|stop|status)");
                    process::exit(1);
                }
            }
        }
        "run" => {
            let Some(apk_path) = args.get(2) else {
                eprintln!("Usage: droidrun run <app.apk>");
                process::exit(1);
            };
            let path = Path::new(apk_path);
            match apk::inspect_apk(path) {
                Ok(summary) => {
                    println!("Preparing to run: {apk_path}");
                    if let Some(pkg) = &summary.package_name {
                        println!("  -> Package: {pkg}");
                    }
                    if summary.needs_arm_translation() {
                        println!("  -> Mode   : ARM->x86_64 native bridge (libndk_translation)");
                    } else {
                        println!("  -> Mode   : Native x86_64 ART/NDK");
                    }
                    if let Err(e) = runtime::install_and_launch(path, summary.package_name.as_deref()) {
                        eprintln!("Run failed: {e}");
                        process::exit(1);
                    }
                }
                Err(e) => {
                    eprintln!("Cannot open APK '{apk_path}': {e}");
                    process::exit(1);
                }
            }
        }
        "-h" | "--help" | "help" => print_usage(),
        other => {
            eprintln!("Unknown command: {other}\n");
            print_usage();
            process::exit(1);
        }
    }
}
