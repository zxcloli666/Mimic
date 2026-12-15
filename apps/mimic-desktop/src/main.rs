mod app;
mod icon;
mod ipc;
mod macos_menu;

fn main() {
    if let Err(err) = app::run() {
        eprintln!("Mimic failed to start: {err}");
        std::process::exit(1);
    }
}
