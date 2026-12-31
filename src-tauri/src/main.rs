// 说明：main.rs 只做入口转发，逻辑在 lib.rs（与 Tauri v2 官方模板一致）。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 1 && (args[1] == "trial" || args[1] == "download") {
        std::process::exit(songgrab_lib::run_cli(&args));
    }
    songgrab_lib::run();
}
