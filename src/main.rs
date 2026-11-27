use std::process::ExitCode;

use claude_listen::server;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match args.first().map(String::as_str) {
        Some(server::ROLE) => server::main(),
        _ => {
            eprintln!("claude-listen: the launcher isn't built yet");
            ExitCode::FAILURE
        }
    }
}
