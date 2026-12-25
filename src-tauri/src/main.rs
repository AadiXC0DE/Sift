#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `sift mcp` talks to another program instead of opening a window.
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        std::process::exit(sift::mcp::run());
    }
    sift::run();
}
