use std::process::ExitCode;

use claude_listen::{helper, server};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match args.first().map(String::as_str) {
        Some(server::ROLE) => server::main(),
        Some(helper::COPY_ROLE) => helper::copy(),
        Some(helper::REGISTER_ROLE) => helper::register(),
        _ => {
            eprintln!("claude-listen: the launcher isn't built yet");
            ExitCode::FAILURE
        }
    }
}
