// Hide the extra console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `tidylocal --mcp` is a headless JSON-RPC server for Claude Desktop,
    // Cursor and other local agents. It never opens a window.
    if std::env::args().skip(1).any(|argument| argument == "--mcp") {
        tidylocal_lib::mcp::run_stdio();
        return;
    }

    tidylocal_lib::run();
}
