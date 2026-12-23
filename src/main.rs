#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(not(windows))]
compile_error!("swish is Windows-only");

mod art;
mod clean;
mod cli;
mod closer;
mod debloat;
mod deleter;
mod discover;
mod diskmap;
mod disks;
mod gui;
mod i18n;
mod icons;
mod install;
mod junk;
mod mascot;
mod memory;
mod registry;
mod rules;
mod settings;
mod shell;
mod special;
mod startup;
mod stats;
mod sys;
mod sysinfo;
mod theme;
mod tweaks;
mod uninstall;
mod update;
mod util;
mod wizard;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        if install::installed().is_none() && !settings::load().install_asked {
            wizard::run_install();
        } else {
            install::refresh_version();
            gui::run();
        }
    } else if args[0] == "--delete" && args.len() == 2 {
        gui::run_deleter(args[1].clone().into());
    } else if matches!(
        args[0].as_str(),
        "--install" | "--uninstall" | "--uninstall-run"
    ) {
        let silent = args
            .iter()
            .any(|a| a == "--silent" || a.eq_ignore_ascii_case("/S"));
        if silent {
            sys::attach_console();
            std::process::exit(install::cli(&args).unwrap_or(2));
        }
        match args[0].as_str() {
            "--install" => wizard::run_install(),
            "--uninstall-run" if args.len() >= 2 => wizard::run_uninstall(args[1].clone().into()),
            _ => {
                if let Err(e) = install::start_uninstall(false) {
                    sys::attach_console();
                    eprintln!("{e}");
                }
            }
        }
    } else {
        sys::attach_console();
        cli::run(args);
    }
}
