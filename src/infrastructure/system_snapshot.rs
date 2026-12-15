use std::collections::HashMap;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use sysinfo::{
    NetworkData, Networks, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind,
};

use crate::core::process_kind::{classify_process_kind, script_detail_from_command_arguments};
use crate::core::process_record::{ExecutionState, ProcessRecord};
use crate::core::project_nickname::{nickname_from_script_name, DetectedNickname};
use crate::infrastructure::port_discovery::discover_process_ports_and_extras;
use crate::infrastructure::project_nickname_discovery::detect_project_nickname;

#[derive(Clone, Debug)]
pub struct NetworkThroughput {
    pub download_bytes_per_second: f64,
    pub upload_bytes_per_second: f64,
    pub total_received_bytes: u64,
    pub total_transmitted_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct SystemSnapshot {
    pub records: Vec<ProcessRecord>,
    pub host_name: String,
    pub system_uptime_seconds: u64,
    pub system_cpu_percent: f32,
    pub total_memory_bytes: u64,
    pub used_memory_bytes: u64,
    pub network: NetworkThroughput,
    pub collected_at_unix_seconds: u64,
}

pub fn calculate_bytes_per_second(
    previous_total: u64,
    current_total: u64,
    elapsed_seconds: f64,
) -> f64 {
    if elapsed_seconds <= 0.0 {
        return 0.0;
    }
    if current_total >= previous_total {
        (current_total - previous_total) as f64 / elapsed_seconds
    } else {
        current_total as f64 / elapsed_seconds
    }
}

fn execution_state_from_sysinfo_status(status: ProcessStatus) -> ExecutionState {
    match status {
        ProcessStatus::Idle => ExecutionState::Idle,
        ProcessStatus::Run => ExecutionState::Running,
        ProcessStatus::Sleep => ExecutionState::Sleeping,
        ProcessStatus::Stop => ExecutionState::Stopped,
        ProcessStatus::Zombie => ExecutionState::Zombie,
        ProcessStatus::Dead => ExecutionState::Dead,
        _ => ExecutionState::Unknown,
    }
}

fn current_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub struct SystemCollector {
    system: System,
    networks: Networks,
    previous_network_totals: Option<(u64, u64, Instant)>,
}

impl SystemCollector {
    pub fn new() -> Self {
        Self {
            system: System::new(),
            networks: Networks::new_with_refreshed_list(),
            previous_network_totals: None,
        }
    }

    pub fn collect(&mut self) -> SystemSnapshot {
        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            ProcessRefreshKind::new()
                .with_cpu()
                .with_memory()
                .with_cmd(UpdateKind::Always)
                .with_cwd(UpdateKind::Always)
                .with_exe(UpdateKind::Always),
        );
        self.networks.refresh();

        let mut total_received_bytes: u64 = 0;
        let mut total_transmitted_bytes: u64 = 0;
        for network_data in self.networks.values() {
            let data: &NetworkData = network_data;
            total_received_bytes = total_received_bytes.saturating_add(data.received());
            total_transmitted_bytes = total_transmitted_bytes.saturating_add(data.transmitted());
        }

        let collection_instant = Instant::now();
        let (download_bytes_per_second, upload_bytes_per_second) =
            match self.previous_network_totals {
                Some((previous_received, previous_transmitted, previous_instant)) => {
                    let elapsed_seconds = collection_instant
                        .duration_since(previous_instant)
                        .as_secs_f64();
                    (
                        calculate_bytes_per_second(
                            previous_received,
                            total_received_bytes,
                            elapsed_seconds,
                        ),
                        calculate_bytes_per_second(
                            previous_transmitted,
                            total_transmitted_bytes,
                            elapsed_seconds,
                        ),
                    )
                }
                None => (0.0, 0.0),
            };
        self.previous_network_totals = Some((
            total_received_bytes,
            total_transmitted_bytes,
            collection_instant,
        ));

        let discovery = discover_process_ports_and_extras();
        let mut nickname_cache: HashMap<String, Option<DetectedNickname>> = HashMap::new();

        let mut records: Vec<ProcessRecord> = Vec::new();
        for (process_identifier, process) in self.system.processes() {
            let process_identifier_value = process_identifier.as_u32();
            let process_name = process.name().to_string_lossy().into_owned();
            let executable_path = process
                .exe()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut command_arguments: Vec<String> = process
                .cmd()
                .iter()
                .map(|argument| argument.to_string_lossy().into_owned())
                .collect();
            if command_arguments.is_empty() {
                command_arguments.push(if executable_path.is_empty() {
                    process_name.clone()
                } else {
                    executable_path.clone()
                });
            }
            let working_directory = process
                .cwd()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default();
            let kind = classify_process_kind(&process_name, &executable_path, &command_arguments);
            let detected_nickname = if working_directory.is_empty() {
                None
            } else {
                nickname_cache
                    .entry(working_directory.clone())
                    .or_insert_with(|| detect_project_nickname(&working_directory))
                    .clone()
            }
            .or_else(|| {
                script_detail_from_command_arguments(&command_arguments)
                    .and_then(|script| nickname_from_script_name(&script))
            });
            let extras = discovery.extras_by_process.get(&process_identifier_value);
            let execution_state = extras
                .and_then(|extras| extras.execution_state_override)
                .unwrap_or_else(|| execution_state_from_sysinfo_status(process.status()));
            records.push(ProcessRecord {
                process_identifier: process_identifier_value,
                parent_process_identifier: process
                    .parent()
                    .map(|parent_identifier| parent_identifier.as_u32()),
                process_name,
                executable_path,
                command_arguments,
                working_directory,
                kind,
                cpu_percent: process.cpu_usage(),
                memory_bytes: process.memory(),
                thread_count: extras.and_then(|extras| extras.thread_count),
                open_file_count: extras.and_then(|extras| extras.open_file_count),
                connection_count: extras.and_then(|extras| extras.connection_count),
                start_time_unix_seconds: process.start_time(),
                execution_state,
                project_nickname: detected_nickname
                    .as_ref()
                    .map(|detected| detected.name.clone()),
                project_nickname_source: detected_nickname
                    .as_ref()
                    .map(|detected| detected.source.clone()),
                ports: discovery
                    .ports_by_process
                    .get(&process_identifier_value)
                    .cloned()
                    .unwrap_or_default(),
                user_name: extras
                    .map(|extras| extras.user_name.clone())
                    .unwrap_or_default(),
            });
        }
        records.sort_by_key(|record| record.process_identifier);

        SystemSnapshot {
            records,
            host_name: System::host_name().unwrap_or_default(),
            system_uptime_seconds: System::uptime(),
            system_cpu_percent: self.system.global_cpu_usage(),
            total_memory_bytes: self.system.total_memory(),
            used_memory_bytes: self.system.used_memory(),
            network: NetworkThroughput {
                download_bytes_per_second,
                upload_bytes_per_second,
                total_received_bytes,
                total_transmitted_bytes,
            },
            collected_at_unix_seconds: current_unix_seconds(),
        }
    }
}

impl Default for SystemCollector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculates_throughput_from_counter_difference() {
        assert_eq!(calculate_bytes_per_second(1_000, 3_000, 2.0), 1_000.0);
        assert_eq!(calculate_bytes_per_second(1_000, 3_000, 0.0), 0.0);
        assert_eq!(calculate_bytes_per_second(5_000, 500, 1.0), 500.0);
    }
}
