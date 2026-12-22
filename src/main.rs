#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(not(windows))]
compile_error!("swish is Windows-only");

mod art;
mod clean;
mod cli;
mod debloat;
mod deleter;
mod disks;
mod gui;
mod i18n;
mod icons;
mod junk;
mod mascot;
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        gui::run();
    } else if args[0] == "--delete" && args.len() == 2 {
        gui::run_deleter(args[1].clone().into());
    } else {
        sys::attach_console();
        cli::run(args);
    }
}
