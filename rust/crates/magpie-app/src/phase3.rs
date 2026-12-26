//! Phase 3 desktop commands: native iced window and menu-bar daemon.

use std::path::Path;
use std::process::ExitCode;

use magpie_gui::{DesktopConfig, DesktopMode, run_desktop};

use crate::phase1::resolve_cli_config_dir;

type AppResult<T> = Result<T, Box<dyn std::error::Error>>;

/// Run `magpie-rs gui` or `magpie-rs tray` against an explicitly isolated
/// configuration directory.
pub fn cmd_desktop(
    config_dir: Option<&Path>,
    host: &str,
    port: u16,
    mode: DesktopMode,
) -> AppResult<ExitCode> {
    let dir = resolve_cli_config_dir(config_dir)?;
    validate_desktop_port(port)?;
    let config = DesktopConfig::new(dir, host, port, mode);
    run_desktop(config)?;
    Ok(ExitCode::SUCCESS)
}

fn validate_desktop_port(port: u16) -> Result<(), String> {
    if port < 1024 {
        return Err("desktop gateway port must be between 1024 and 65535".to_string());
    }
    if port == magpie_core::DEFAULT_GATEWAY_PORT {
        return Err(format!(
            "desktop gateway refuses the installed app's port {port}; use the isolated port 13425"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_port_rejects_privileged_and_installed_app_ports() {
        assert!(validate_desktop_port(80).is_err());
        assert!(validate_desktop_port(magpie_core::DEFAULT_GATEWAY_PORT).is_err());
        assert!(validate_desktop_port(magpie_core::ISOLATED_TEST_PORT).is_ok());
    }
}
