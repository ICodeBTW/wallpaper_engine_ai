use super::engine_settings_url;
use super::session::read_session;

/// Opens the **Engine Settings UI** at the tokenized URL of the running
/// daemon.
pub fn open_engine_settings_ui() -> Result<(), String> {
    let session = read_session()?;
    let url = engine_settings_url(&session);
    open_in_browser(&url)
}

/// Opens a URL in the user's browser.
pub fn open_in_browser(url: &str) -> Result<(), String> {
    let status = std::process::Command::new("xdg-open")
        .arg(url)
        .status()
        .map_err(|err| format!("cannot launch xdg-open: {err}"))?;
    if !status.success() {
        return Err(format!("xdg-open exited with {status}"));
    }
    Ok(())
}
