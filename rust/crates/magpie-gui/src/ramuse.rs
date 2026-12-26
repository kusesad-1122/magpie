//! Lightweight process memory sampling for the tray and Settings page.
//!
//! macOS exposes the figures Activity Monitor calls RSS, MEM and footprint via
//! three system utilities. The desktop shell polls only `ps -o rss=` while it
//! is visible; the heavier `top` and `footprint` readers remain available to
//! acceptance harnesses through explicit calls.

use std::process::Command;

/// Process memory figures in bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemorySample {
    /// Process id sampled.
    pub pid: u32,
    /// Resident set size reported by `ps`.
    pub rss_bytes: u64,
    /// MEM column from `top`, when sampled.
    pub mem_bytes: Option<u64>,
    /// Phys footprint from `footprint`, when sampled.
    pub footprint_bytes: Option<u64>,
}

impl MemorySample {
    /// MiB value for the compact tray line.
    pub fn rss_mib(&self) -> f64 {
        self.rss_bytes as f64 / (1024.0 * 1024.0)
    }
}

/// Errors raised while querying a process.
#[derive(Debug, thiserror::Error)]
pub enum RamUseError {
    /// The command could not be started or exited unsuccessfully.
    #[error("failed to run {program}: {message}")]
    Command {
        /// Utility name that failed.
        program: &'static str,
        /// Stderr or launch error.
        message: String,
    },
    /// The utility returned text that could not be parsed.
    #[error("could not parse memory output from {program}: {output:?}")]
    Parse {
        /// Utility name.
        program: &'static str,
        /// Offending output.
        output: String,
    },
}

/// Sample this process with the cheap RSS query used by the tray.
pub fn sample_current_process() -> Result<MemorySample, RamUseError> {
    sample_rss(std::process::id())
}

/// Query only RSS (KB in `ps`, normalized to bytes).
pub fn sample_rss(pid: u32) -> Result<MemorySample, RamUseError> {
    let output = Command::new("/bin/ps")
        .args(["-o", "rss=", "-p", &pid.to_string()])
        .output()
        .map_err(|error| RamUseError::Command {
            program: "ps",
            message: error.to_string(),
        })?;
    if !output.status.success() {
        return Err(RamUseError::Command {
            program: "ps",
            message: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(MemorySample {
        pid,
        rss_bytes: parse_ps_rss(&text)?,
        mem_bytes: None,
        footprint_bytes: None,
    })
}

/// Query RSS, Activity Monitor MEM and phys footprint for acceptance runs.
pub fn sample_full(pid: u32) -> Result<MemorySample, RamUseError> {
    let mut sample = sample_rss(pid)?;
    if let Ok(output) = Command::new("/usr/bin/top")
        .args(["-l", "1", "-pid", &pid.to_string(), "-stats", "mem"])
        .output()
        && output.status.success()
        && let Ok(bytes) = parse_top_mem(&String::from_utf8_lossy(&output.stdout))
    {
        sample.mem_bytes = Some(bytes);
    }
    if let Ok(output) = Command::new("/usr/bin/footprint")
        .args(["-p", &pid.to_string()])
        .output()
        && output.status.success()
        && let Ok(bytes) = parse_footprint(&String::from_utf8_lossy(&output.stdout))
    {
        sample.footprint_bytes = Some(bytes);
    }
    Ok(sample)
}

/// Parse macOS `ps -o rss=` output (KiB).
pub fn parse_ps_rss(output: &str) -> Result<u64, RamUseError> {
    let kib = output
        .split_whitespace()
        .next()
        .and_then(|value| value.parse::<u64>().ok())
        .ok_or_else(|| RamUseError::Parse {
            program: "ps",
            output: output.to_string(),
        })?;
    Ok(kib.saturating_mul(1024))
}

/// Parse the MEM cell in `top -l 1 -pid N -stats mem`.
pub fn parse_top_mem(output: &str) -> Result<u64, RamUseError> {
    let bytes = output
        .lines()
        .rev()
        .filter_map(|line| line.split_whitespace().last())
        .find_map(parse_human_bytes);
    bytes.ok_or_else(|| RamUseError::Parse {
        program: "top",
        output: output.to_string(),
    })
}

/// Parse the `phys_footprint:` line emitted by macOS `footprint`.
pub fn parse_footprint(output: &str) -> Result<u64, RamUseError> {
    let value = output.lines().find_map(|line| {
        let (label, value) = line.split_once(':')?;
        label
            .trim()
            .eq_ignore_ascii_case("phys_footprint")
            .then_some(value.trim())
    });
    value
        .and_then(parse_numeric_bytes)
        .ok_or_else(|| RamUseError::Parse {
            program: "footprint",
            output: output.to_string(),
        })
}

fn parse_human_bytes(value: &str) -> Option<u64> {
    let compact = value.trim().trim_end_matches('+').replace(',', "");
    let number_end = compact
        .char_indices()
        .take_while(|(_, character)| character.is_ascii_digit() || *character == '.')
        .map(|(index, character)| index + character.len_utf8())
        .last()?;
    let number = compact[..number_end].parse::<f64>().ok()?;
    let suffix = compact[number_end..].trim().to_ascii_lowercase();
    let scale = match suffix.as_str() {
        "" | "b" | "byte" | "bytes" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((number * scale) as u64)
}

fn parse_numeric_bytes(value: &str) -> Option<u64> {
    parse_human_bytes(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsers_cover_kib_mib_and_footprint_units() {
        assert_eq!(parse_ps_rss(" 5176\n").expect("rss"), 5176 * 1024);
        assert_eq!(
            parse_top_mem("PID COMMAND MEM\n42 magpie 1234K\n").expect("mem"),
            1234 * 1024
        );
        assert_eq!(
            parse_top_mem("PID COMMAND MEM\n42 magpie 12M+\n").expect("mem"),
            12 * 1024 * 1024
        );
        assert_eq!(
            parse_footprint("Footprint:\n  phys_footprint: 1.5 MB\n").expect("footprint"),
            1_572_864
        );
        assert_eq!(
            parse_footprint("  phys_footprint: 2,097,152 bytes\n").expect("footprint"),
            2_097_152
        );
    }

    #[test]
    fn bad_output_is_a_parse_error() {
        assert!(matches!(
            parse_ps_rss("n/a"),
            Err(RamUseError::Parse { .. })
        ));
        assert!(matches!(
            parse_footprint("no footprint line"),
            Err(RamUseError::Parse { .. })
        ));
    }

    #[test]
    fn current_process_sample_is_plausible_on_macos() {
        if cfg!(target_os = "macos") {
            let sample = sample_current_process().expect("ps sample");
            assert_eq!(sample.pid, std::process::id());
            assert!(sample.rss_bytes >= 128 * 1024);
            assert!(sample.rss_bytes < 4 * 1024 * 1024 * 1024);
            assert!(sample.rss_mib() > 0.0);
        }
    }
}
