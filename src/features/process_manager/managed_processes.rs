use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use crate::core::app_configuration::CustomProcessNickname;
use crate::core::interface_catalog::{coded, InterfaceCatalog};
use crate::core::process_kind::classify_process_kind;
use crate::core::process_record::{
    ExecutionState, ManagedProcessStatus, ProcessListItem, ProcessRecord,
};
use crate::core::project_nickname::nickname_key;
use crate::core::restart_command::{build_restart_spec, RestartCommandSpec};
use crate::infrastructure::process_control::{
    current_unix_seconds, kill_process, output_log_path_for, pause_process, resume_process,
    spawn_detached_process, terminate_process, wait_for_process_exit,
};
use crate::infrastructure::system_snapshot::SystemSnapshot;

pub const MAXIMUM_ACTIVITY_LOG_ENTRIES: usize = 300;

#[derive(Clone, Debug)]
pub struct ActivityLogEntry {
    pub unix_seconds: u64,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct ManagedProcess {
    pub entry_key: u64,
    pub record: ProcessRecord,
    pub managed_status: ManagedProcessStatus,
    pub output_log_path: Option<PathBuf>,
    pub was_spawned_by_this_application: bool,
    pending_spawn_process_identifier: Option<u32>,
    termination_was_requested: bool,
}

impl ManagedProcess {
    fn to_list_item(&self, custom_nicknames: &HashMap<String, String>) -> ProcessListItem {
        let custom_nickname = custom_nicknames
            .get(&nickname_key(
                &self.record.working_directory,
                &self.record.command_line(),
            ))
            .cloned();
        ProcessListItem {
            entry_key: self.entry_key,
            record: self.record.clone(),
            managed_status: self.managed_status,
            custom_nickname,
        }
    }
}

pub struct ManagedProcessesState {
    processes: Vec<ManagedProcess>,
    next_entry_key: u64,
    custom_nicknames: HashMap<String, String>,
    pub activity_log: Vec<ActivityLogEntry>,
}

impl ManagedProcessesState {
    pub fn new() -> Self {
        Self {
            processes: Vec::new(),
            next_entry_key: 1,
            custom_nicknames: HashMap::new(),
            activity_log: Vec::new(),
        }
    }

    pub fn log(&mut self, message: impl Into<String>) {
        self.activity_log.push(ActivityLogEntry {
            unix_seconds: current_unix_seconds(),
            message: message.into(),
        });
        if self.activity_log.len() > MAXIMUM_ACTIVITY_LOG_ENTRIES {
            let excess = self.activity_log.len() - MAXIMUM_ACTIVITY_LOG_ENTRIES;
            self.activity_log.drain(0..excess);
        }
    }

    pub fn set_custom_nicknames(&mut self, custom_nicknames: &[CustomProcessNickname]) {
        self.custom_nicknames = custom_nicknames
            .iter()
            .map(|entry| (entry.key.clone(), entry.nickname.clone()))
            .collect();
    }

    pub fn custom_nickname_for(&self, entry_key: u64) -> Option<String> {
        let entry = self.get_process(entry_key)?;
        self.custom_nicknames
            .get(&nickname_key(
                &entry.record.working_directory,
                &entry.record.command_line(),
            ))
            .cloned()
    }

    pub fn list_item_for(&self, entry_key: u64) -> Option<ProcessListItem> {
        self.get_process(entry_key)
            .map(|entry| entry.to_list_item(&self.custom_nicknames))
    }

    pub fn list_items(&self) -> Vec<ProcessListItem> {
        self.processes
            .iter()
            .map(|process| process.to_list_item(&self.custom_nicknames))
            .collect()
    }

    pub fn get_process(&self, entry_key: u64) -> Option<&ManagedProcess> {
        self.processes
            .iter()
            .find(|process| process.entry_key == entry_key)
    }

    pub fn running_process_count(&self) -> usize {
        self.processes
            .iter()
            .filter(|process| process.managed_status == ManagedProcessStatus::Running)
            .count()
    }

    pub fn stopped_process_count(&self) -> usize {
        self.processes
            .iter()
            .filter(|process| process.managed_status == ManagedProcessStatus::Stopped)
            .count()
    }

    pub fn merge_snapshot(&mut self, snapshot: &SystemSnapshot) {
        let mut pending_log_messages: Vec<String> = Vec::new();
        let mut matched_process_identifiers: HashSet<u32> = HashSet::new();
        let mut matched_entry_keys: HashSet<u64> = HashSet::new();

        for entry in self.processes.iter_mut() {
            let matching_record = snapshot.records.iter().find(|record| {
                if let Some(pending_identifier) = entry.pending_spawn_process_identifier {
                    record.process_identifier == pending_identifier
                } else {
                    record.process_identifier == entry.record.process_identifier
                        && record.start_time_unix_seconds == entry.record.start_time_unix_seconds
                }
            });

            match matching_record {
                Some(record) => {
                    matched_process_identifiers.insert(record.process_identifier);
                    matched_entry_keys.insert(entry.entry_key);
                    entry.record = record.clone();
                    if entry.pending_spawn_process_identifier.is_some() {
                        entry.pending_spawn_process_identifier = None;
                        entry.managed_status = ManagedProcessStatus::Running;
                        entry.termination_was_requested = false;
                        pending_log_messages.push(coded(
                            "appeared_after_start",
                            &[
                                ("name", &record.process_name),
                                ("pid", &record.process_identifier.to_string()),
                            ],
                        ));
                    } else if record.execution_state == ExecutionState::Stopped {
                        entry.managed_status = ManagedProcessStatus::Paused;
                    } else if entry.managed_status == ManagedProcessStatus::Paused
                        && record.execution_state != ExecutionState::Stopped
                    {
                        entry.managed_status = ManagedProcessStatus::Running;
                    } else if entry.managed_status == ManagedProcessStatus::Stopped {
                        entry.managed_status = ManagedProcessStatus::Running;
                        entry.termination_was_requested = false;
                    }
                }
                None => {
                    if entry.managed_status != ManagedProcessStatus::Stopped {
                        entry.managed_status = ManagedProcessStatus::Stopped;
                        entry.pending_spawn_process_identifier = None;
                        if entry.termination_was_requested {
                            pending_log_messages.push(coded(
                                "kept_stopped",
                                &[
                                    ("name", &entry.record.process_name),
                                    ("pid", &entry.record.process_identifier.to_string()),
                                ],
                            ));
                        } else {
                            pending_log_messages.push(coded(
                                "exited_outside",
                                &[
                                    ("name", &entry.record.process_name),
                                    ("pid", &entry.record.process_identifier.to_string()),
                                ],
                            ));
                        }
                        entry.termination_was_requested = false;
                    }
                }
            }
        }

        for record in &snapshot.records {
            if matched_process_identifiers.contains(&record.process_identifier) {
                continue;
            }
            if record.execution_state == ExecutionState::Dead
                || record.execution_state == ExecutionState::Zombie
            {
                continue;
            }
            let entry_key = self.next_entry_key;
            self.next_entry_key = self.next_entry_key.saturating_add(1).max(1);
            let managed_status = if record.execution_state == ExecutionState::Stopped {
                ManagedProcessStatus::Paused
            } else {
                ManagedProcessStatus::Running
            };
            self.processes.push(ManagedProcess {
                entry_key,
                record: record.clone(),
                managed_status,
                output_log_path: None,
                was_spawned_by_this_application: false,
                pending_spawn_process_identifier: None,
                termination_was_requested: false,
            });
            matched_entry_keys.insert(entry_key);
        }
        let _ = matched_entry_keys;
        for message in pending_log_messages {
            self.log(message);
        }
    }

    fn find_process_mut(&mut self, entry_key: u64) -> Option<&mut ManagedProcess> {
        self.processes
            .iter_mut()
            .find(|process| process.entry_key == entry_key)
    }

    pub fn terminate(&mut self, entry_key: u64) -> Result<String, String> {
        let Some(entry) = self.find_process_mut(entry_key) else {
            return Err(coded("not_in_list_action", &[]));
        };
        if entry.managed_status == ManagedProcessStatus::Stopped {
            return Err(coded(
                "already_stopped",
                &[("name", &entry.record.process_name)],
            ));
        }
        let process_name = entry.record.process_name.clone();
        let process_identifier = entry.record.process_identifier;
        terminate_process(process_identifier)?;
        entry.managed_status = ManagedProcessStatus::Stopped;
        entry.termination_was_requested = true;
        let message = coded(
            "terminated",
            &[
                ("name", &process_name),
                ("pid", &process_identifier.to_string()),
            ],
        );
        self.log(message.clone());
        Ok(message)
    }

    pub fn kill(&mut self, entry_key: u64) -> Result<String, String> {
        let Some(entry_index) = self
            .processes
            .iter()
            .position(|process| process.entry_key == entry_key)
        else {
            return Err(coded("not_in_list_action", &[]));
        };
        let entry = &self.processes[entry_index];
        let process_name = entry.record.process_name.clone();
        let process_identifier = entry.record.process_identifier;
        let was_stopped = entry.managed_status == ManagedProcessStatus::Stopped;
        if was_stopped {
            let message = coded(
                "removed",
                &[
                    ("name", &process_name),
                    ("pid", &process_identifier.to_string()),
                ],
            );
            self.processes.remove(entry_index);
            self.log(message.clone());
            return Ok(message);
        }
        kill_process(process_identifier)?;
        let message = coded(
            "killed",
            &[
                ("name", &process_name),
                ("pid", &process_identifier.to_string()),
            ],
        );
        self.processes.remove(entry_index);
        self.log(message.clone());
        Ok(message)
    }

    pub fn remove_from_list(&mut self, entry_key: u64) -> Result<String, String> {
        let Some(entry_index) = self
            .processes
            .iter()
            .position(|process| process.entry_key == entry_key)
        else {
            return Err(coded("not_in_list_action", &[]));
        };
        let entry = self.processes.remove(entry_index);
        let message = coded(
            "removed",
            &[
                ("name", &entry.record.process_name),
                ("pid", &entry.record.process_identifier.to_string()),
            ],
        );
        self.log(message.clone());
        Ok(message)
    }

    pub fn pause(&mut self, entry_key: u64) -> Result<String, String> {
        let Some(entry) = self.find_process_mut(entry_key) else {
            return Err(coded("not_in_list_action", &[]));
        };
        if entry.managed_status != ManagedProcessStatus::Running {
            return Err(coded("only_running_pause", &[]));
        }
        let process_name = entry.record.process_name.clone();
        let process_identifier = entry.record.process_identifier;
        pause_process(process_identifier)?;
        entry.managed_status = ManagedProcessStatus::Paused;
        let message = coded(
            "paused_msg",
            &[
                ("name", &process_name),
                ("pid", &process_identifier.to_string()),
            ],
        );
        self.log(message.clone());
        Ok(message)
    }

    pub fn resume(&mut self, entry_key: u64) -> Result<String, String> {
        let Some(entry) = self.find_process_mut(entry_key) else {
            return Err(coded("not_in_list_action", &[]));
        };
        if entry.managed_status != ManagedProcessStatus::Paused {
            return Err(coded("only_paused_resume", &[]));
        }
        let process_name = entry.record.process_name.clone();
        let process_identifier = entry.record.process_identifier;
        resume_process(process_identifier)?;
        entry.managed_status = ManagedProcessStatus::Running;
        entry.record.execution_state = ExecutionState::Sleeping;
        let message = coded(
            "resumed",
            &[
                ("name", &process_name),
                ("pid", &process_identifier.to_string()),
            ],
        );
        self.log(message.clone());
        Ok(message)
    }

    fn spawn_from_specification(
        &mut self,
        entry_key: u64,
        specification: &RestartCommandSpec,
        working_directory: String,
    ) -> Result<String, String> {
        let now_seconds = current_unix_seconds();
        let output_log_path = output_log_path_for(entry_key, now_seconds);
        let new_process_identifier =
            spawn_detached_process(specification, &working_directory, &output_log_path)?;
        let Some(entry) = self.find_process_mut(entry_key) else {
            return Err(coded("vanished_during_restart", &[]));
        };
        entry.record.process_identifier = new_process_identifier;
        entry.record.ports.clear();
        entry.record.start_time_unix_seconds = now_seconds;
        entry.record.execution_state = ExecutionState::Running;
        entry.record.cpu_percent = 0.0;
        entry.record.memory_bytes = 0;
        entry.pending_spawn_process_identifier = Some(new_process_identifier);
        entry.managed_status = ManagedProcessStatus::Running;
        entry.output_log_path = Some(output_log_path);
        entry.was_spawned_by_this_application = true;
        entry.termination_was_requested = false;
        let message = coded(
            "restarted",
            &[
                ("pid", &new_process_identifier.to_string()),
                ("strategy", &specification.port_strategy_description),
            ],
        );
        self.log(message.clone());
        Ok(message)
    }

    pub fn restart(
        &mut self,
        entry_key: u64,
        new_port: Option<u16>,
        text: &InterfaceCatalog,
    ) -> Result<String, String> {
        let (record_snapshot, was_running, process_name) = match self.get_process(entry_key) {
            Some(entry) => (
                entry.record.clone(),
                entry.managed_status != ManagedProcessStatus::Stopped,
                entry.record.process_name.clone(),
            ),
            None => return Err(coded("not_in_list_action", &[])),
        };

        if was_running {
            terminate_process(record_snapshot.process_identifier)?;
            if let Some(entry) = self.find_process_mut(entry_key) {
                entry.managed_status = ManagedProcessStatus::Stopped;
                entry.termination_was_requested = true;
            }
            wait_for_process_exit(record_snapshot.process_identifier, Duration::from_secs(3))?;
        }

        let specification = build_restart_spec(&record_snapshot, new_port, text);
        let message = self.spawn_from_specification(
            entry_key,
            &specification,
            record_snapshot.working_directory.clone(),
        )?;
        let _ = process_name;
        Ok(message)
    }

    pub fn spawn_new_process(
        &mut self,
        specification: RestartCommandSpec,
        working_directory: String,
        new_port: Option<u16>,
        text: &InterfaceCatalog,
    ) -> Result<String, String> {
        let entry_key = self.next_entry_key;
        self.next_entry_key = self.next_entry_key.saturating_add(1).max(1);
        let program_name = std::path::Path::new(&specification.program)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| specification.program.clone());
        let mut command_arguments: Vec<String> = vec![specification.program.clone()];
        command_arguments.extend(specification.arguments.clone());
        let kind = classify_process_kind(&program_name, &specification.program, &command_arguments);
        let stub_record = ProcessRecord {
            process_identifier: 0,
            parent_process_identifier: None,
            process_name: program_name,
            executable_path: specification.program.clone(),
            command_arguments,
            working_directory: working_directory.clone(),
            kind,
            cpu_percent: 0.0,
            memory_bytes: 0,
            thread_count: None,
            open_file_count: None,
            connection_count: None,
            start_time_unix_seconds: current_unix_seconds(),
            execution_state: ExecutionState::Running,
            project_nickname: None,
            project_nickname_source: None,
            ports: Vec::new(),
            user_name: text.phrase("current_user").to_string(),
        };
        self.processes.push(ManagedProcess {
            entry_key,
            record: stub_record,
            managed_status: ManagedProcessStatus::Running,
            output_log_path: None,
            was_spawned_by_this_application: true,
            pending_spawn_process_identifier: None,
            termination_was_requested: false,
        });
        match self.spawn_from_specification(entry_key, &specification, working_directory) {
            Ok(message) => {
                let shown = text.present(&message);
                if let Some(port) = new_port {
                    Ok(coded(
                        "spawned_on_port",
                        &[("port", &port.to_string()), ("message", &shown)],
                    ))
                } else {
                    Ok(coded("spawned", &[("message", &shown)]))
                }
            }
            Err(error) => {
                self.remove_from_list(entry_key).ok();
                Err(error)
            }
        }
    }
}

impl Default for ManagedProcessesState {
    fn default() -> Self {
        Self::new()
    }
}

impl From<ExecutionState> for ManagedProcessStatus {
    fn from(state: ExecutionState) -> Self {
        match state {
            ExecutionState::Stopped => ManagedProcessStatus::Paused,
            ExecutionState::Dead | ExecutionState::Zombie => ManagedProcessStatus::Stopped,
            _ => ManagedProcessStatus::Running,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::process_kind::ProcessKind;
    use crate::core::process_record::{PortBinding, ProtocolKind};

    fn make_record(process_identifier: u32, start_time_unix_seconds: u64) -> ProcessRecord {
        ProcessRecord {
            process_identifier,
            parent_process_identifier: None,
            process_name: "node".to_string(),
            executable_path: "/usr/bin/node".to_string(),
            command_arguments: vec![
                "node".to_string(),
                "server.js".to_string(),
                "--port=3000".to_string(),
            ],
            working_directory: "/tmp".to_string(),
            kind: ProcessKind::Node,
            cpu_percent: 1.0,
            memory_bytes: 1024,
            thread_count: None,
            open_file_count: None,
            connection_count: None,
            start_time_unix_seconds,
            execution_state: ExecutionState::Sleeping,
            project_nickname: None,
            project_nickname_source: None,
            ports: vec![PortBinding {
                protocol: ProtocolKind::Tcp,
                address: "0.0.0.0".to_string(),
                port: 3000,
                is_listening: true,
            }],
            user_name: "test".to_string(),
        }
    }

    fn make_snapshot(records: Vec<ProcessRecord>) -> SystemSnapshot {
        SystemSnapshot {
            records,
            host_name: "testhost".to_string(),
            system_uptime_seconds: 3600,
            system_cpu_percent: 5.0,
            total_memory_bytes: 16_000_000_000,
            used_memory_bytes: 8_000_000_000,
            network: crate::infrastructure::system_snapshot::NetworkThroughput {
                download_bytes_per_second: 0.0,
                upload_bytes_per_second: 0.0,
                total_received_bytes: 0,
                total_transmitted_bytes: 0,
            },
            collected_at_unix_seconds: 1_700_000_000,
        }
    }

    #[test]
    fn terminated_process_stays_in_list_as_stopped() {
        let mut state = ManagedProcessesState::new();
        state.merge_snapshot(&make_snapshot(vec![make_record(100, 500)]));
        assert_eq!(state.list_items().len(), 1);
        let entry_key = state.list_items()[0].entry_key;
        state.merge_snapshot(&make_snapshot(Vec::new()));
        let items = state.list_items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].entry_key, entry_key);
        assert_eq!(items[0].managed_status, ManagedProcessStatus::Stopped);
    }

    #[test]
    fn killed_entry_removed_via_remove_from_list() {
        let mut state = ManagedProcessesState::new();
        state.merge_snapshot(&make_snapshot(vec![make_record(100, 500)]));
        let entry_key = state.list_items()[0].entry_key;
        let _ = state.remove_from_list(entry_key);
        assert!(state.list_items().is_empty());
    }
}
