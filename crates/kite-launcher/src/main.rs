#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Kite — a fast, native, CPU-rendered launcher for Windows built with Rust and CPUI.

use cpui::{App, Options, Ui};

struct Placeholder;

impl App for Placeholder {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.text("Kite");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("{}", kite_launcher::version_line());
        return;
    }
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("kite — CPUI 启动器\n用法: kite [--hidden] [--no-hotkey] [--version] [--wait-pid=PID]");
        return;
    }
    if let Err(err) = cpui::run_in_background(Options::new("Kite").size(780.0, 514.0), Placeholder) {
        eprintln!("kite: {err}");
    }
}
