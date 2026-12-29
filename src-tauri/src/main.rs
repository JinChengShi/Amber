#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        amber_lib::startup_log(&format!("PANIC: {info}"));
        default_hook(info);
    }));
    let args: Vec<String> = std::env::args().collect();
    amber_lib::startup_log(&format!(
        "main entry exe={:?} cwd={:?} args={args:?}",
        std::env::current_exe(),
        std::env::current_dir()
    ));
    amber_lib::run();
    amber_lib::startup_log("main exit");
}
