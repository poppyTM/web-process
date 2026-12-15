use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::core::app_configuration::cache_directory;
use crate::core::interface_catalog::coded;
use crate::core::restart_command::RestartCommandSpec;

#[cfg(unix)]
fn send_unix_signal(process_identifier: u32, signal: i32, signal_name: &str) -> Result<(), String> {
    // SAFETY: kill(2) with a valid pid_t and one of our fixed signal constants; no memory is accessed.
    let result = unsafe { libc::kill(process_identifier as i32, signal) };
    if result == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EPERM) => Err(coded(
            "signal_denied",
            &[
                ("signal", signal_name),
                ("pid", &process_identifier.to_string()),
            ],
        )),
        Some(libc::ESRCH) => Err(coded(
            "signal_gone",
            &[("pid", &process_identifier.to_string())],
        )),
        _ => Err(coded(
            "signal_failed",
            &[
                ("signal", signal_name),
                ("pid", &process_identifier.to_string()),
                ("detail", &error.to_string()),
            ],
        )),
    }
}

#[cfg(unix)]
pub fn process_exists_unix(process_identifier: u32) -> bool {
    // SAFETY: kill(pid, 0) only probes existence/permissions; no memory is accessed.
    let result = unsafe { libc::kill(process_identifier as i32, 0) };
    result == 0
}

pub fn terminate_process(process_identifier: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        send_unix_signal(process_identifier, libc::SIGTERM, "SIGTERM")
    }
    #[cfg(windows)]
    {
        let output = Command::new("taskkill")
            .args(["/PID", &process_identifier.to_string()])
            .output()
            .map_err(|error| coded("taskkill_failed", &[("detail", &error.to_string())]))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(coded(
                "taskkill_terminate_failed",
                &[
                    ("pid", &process_identifier.to_string()),
                    ("detail", String::from_utf8_lossy(&output.stderr).trim()),
                ],
            ))
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(coded("terminate_unsupported", &[]))
    }
}

pub fn kill_process(process_identifier: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        send_unix_signal(process_identifier, libc::SIGKILL, "SIGKILL")
    }
    #[cfg(windows)]
    {
        let output = Command::new("taskkill")
            .args(["/PID", &process_identifier.to_string(), "/F"])
            .output()
            .map_err(|error| coded("taskkill_failed", &[("detail", &error.to_string())]))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(coded(
                "taskkill_kill_failed",
                &[
                    ("pid", &process_identifier.to_string()),
                    ("detail", String::from_utf8_lossy(&output.stderr).trim()),
                ],
            ))
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(coded("kill_unsupported", &[]))
    }
}

pub fn pause_process(process_identifier: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        send_unix_signal(process_identifier, libc::SIGSTOP, "SIGSTOP")
    }
    #[cfg(windows)]
    {
        let _ = process_identifier;
        Err(coded("pause_unsupported_windows", &[]))
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(coded("pause_unsupported", &[]))
    }
}

pub fn resume_process(process_identifier: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        send_unix_signal(process_identifier, libc::SIGCONT, "SIGCONT")
    }
    #[cfg(windows)]
    {
        let _ = process_identifier;
        Err(coded("resume_unsupported_windows", &[]))
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(coded("resume_unsupported", &[]))
    }
}

pub fn wait_for_process_exit(process_identifier: u32, timeout: Duration) -> Result<(), String> {
    #[cfg(unix)]
    {
        let deadline = Instant::now() + timeout;
        loop {
            if !process_exists_unix(process_identifier) {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(coded(
                    "exit_timeout",
                    &[
                        ("pid", &process_identifier.to_string()),
                        ("seconds", &timeout.as_secs().to_string()),
                    ],
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    #[cfg(not(unix))]
    {
        let _ = process_identifier;
        let _ = timeout;
        Ok(())
    }
}

pub fn output_log_path_for(entry_key: u64, started_at_unix_seconds: u64) -> PathBuf {
    cache_directory().join("logs").join(format!(
        "processo-{entry_key}-{started_at_unix_seconds}.log"
    ))
}

pub fn current_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub fn spawn_detached_process(
    specification: &RestartCommandSpec,
    working_directory: &str,
    output_log_path: &Path,
) -> Result<u32, String> {
    if let Some(parent_directory) = output_log_path.parent() {
        std::fs::create_dir_all(parent_directory).map_err(|error| {
            coded(
                "log_dir_failed",
                &[
                    ("path", &parent_directory.display().to_string()),
                    ("detail", &error.to_string()),
                ],
            )
        })?;
    }
    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(output_log_path)
        .map_err(|error| {
            coded(
                "log_open_failed",
                &[
                    ("path", &output_log_path.display().to_string()),
                    ("detail", &error.to_string()),
                ],
            )
        })?;
    let log_file_for_stderr = log_file
        .try_clone()
        .map_err(|error| coded("log_dup_failed", &[("detail", &error.to_string())]))?;

    let mut command = Command::new(&specification.program);
    command
        .args(&specification.arguments)
        .envs(
            specification
                .environment_variables
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(log_file_for_stderr));
    if !working_directory.is_empty() && Path::new(working_directory).is_dir() {
        command.current_dir(working_directory);
    }

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }

    {
        let mut header = format!(
            "\n--- iniciado em {} por PortoCraft: {} {} ---\n",
            current_unix_seconds(),
            specification.program,
            specification.arguments.join(" ")
        );
        let _ = header.pop();
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .append(true)
            .open(output_log_path)
        {
            let _ = file.write_all(header.as_bytes());
        }
    }

    let mut child = command.spawn().map_err(|error| {
        if working_directory.is_empty() {
            coded(
                "spawn_failed",
                &[
                    ("program", &specification.program),
                    ("detail", &error.to_string()),
                ],
            )
        } else {
            coded(
                "spawn_failed_in",
                &[
                    ("program", &specification.program),
                    ("directory", working_directory),
                    ("detail", &error.to_string()),
                ],
            )
        }
    })?;
    let child_identifier = child.id();
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(child_identifier)
}

pub fn read_tail_lines(path: &Path, maximum_lines: usize) -> Vec<String> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let lines: Vec<String> = content.lines().map(|line| line.to_string()).collect();
    if lines.len() > maximum_lines {
        lines[lines.len() - maximum_lines..].to_vec()
    } else {
        lines
    }
}

#[cfg(unix)]
pub fn is_running_with_elevated_privileges() -> bool {
    // SAFETY: geteuid() takes no arguments and accesses no memory.
    let effective_user_identifier = unsafe { libc::geteuid() };
    effective_user_identifier == 0
}

#[cfg(not(unix))]
pub fn is_running_with_elevated_privileges() -> bool {
    false
}

pub fn open_url_in_browser(url: &str) -> bool {
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .is_ok()
    }
    #[cfg(target_os = "macos")]
    {
        return std::process::Command::new("open").arg(url).spawn().is_ok();
    }
    #[cfg(target_os = "windows")]
    {
        return std::process::Command::new("cmd")
            .args(["/C", "start", url])
            .spawn()
            .is_ok();
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = url;
        false
    }
}
