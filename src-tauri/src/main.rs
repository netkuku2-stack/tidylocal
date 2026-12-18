// Hide the extra console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

fn main() {
    // `tidylocal --mcp` is a headless JSON-RPC server for Claude Desktop,
    // Cursor and other local agents. It never opens a window.
    let arguments: Vec<String> = std::env::args().skip(1).collect();

    // `tidylocal --json <folder>` is a one-shot, headless scanner: it prints a
    // JSON report and exits without opening a window or moving any file.
    if let Some(index) = arguments.iter().position(|argument| argument == "--json") {
        let code = tidylocal_lib::cli::run(&arguments[index + 1..]);
        if code != 0 {
            std::process::exit(code);
        }
        return;
    }

    if arguments.iter().any(|argument| argument == "--mcp") {
        tidylocal_lib::mcp::run_stdio();
        return;
    }

    tidylocal_lib::run();
}
