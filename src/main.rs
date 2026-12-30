use std::process::ExitCode;

mod daemon;

const USAGE: &str = "usage: wallpaper-engine <daemon|ui>";

fn main() -> ExitCode {
    let command = std::env::args().nth(1);
    let result = match command.as_deref() {
        Some("daemon") => daemon::run(),
        Some("ui") => wallpaper_engine_ai::ui::open_engine_settings_ui(),
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("wallpaper-engine: {err}");
            ExitCode::FAILURE
        }
    }
}
