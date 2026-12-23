#[cfg(windows)]
mod clipboard;
#[cfg(any(windows, test))]
mod markdown;

use std::process::ExitCode;

fn main() -> ExitCode {
    #[cfg(windows)]
    let result = clipboard::run();
    #[cfg(not(windows))]
    let result: Result<(), &str> = Err("mdclip requires Windows.");

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            anstream::eprintln!("\x1b[31mError:\x1b[0m {error}");
            ExitCode::FAILURE
        }
    }
}
