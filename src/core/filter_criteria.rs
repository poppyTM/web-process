use crate::core::process_kind::script_detail_from_command_arguments;
use crate::core::process_record::{ManagedProcessStatus, ProcessListItem, ProtocolKind};
use crate::core::visible_columns::ColumnKind;

#[derive(Clone, Debug)]
pub struct FilterCriteria {
    pub search_text: String,
    pub show_only_web_processes: bool,
    pub show_stopped_processes: bool,
    pub show_processes_without_ports: bool,
    pub protocol_filter: Option<ProtocolKind>,
    pub sort_column: ColumnKind,
    pub sort_is_ascending: bool,
}

pub fn friendly_process_name(item: &ProcessListItem) -> String {
    let record = &item.record;
    if let Some(custom_nickname) = &item.custom_nickname {
        if !custom_nickname.is_empty() {
            return custom_nickname.clone();
        }
    }
    if let Some(detected_nickname) = &record.project_nickname {
        if !detected_nickname.is_empty() {
            return detected_nickname.clone();
        }
    }
    let kind_label = record.kind.label();
    if let Some(script) = script_detail_from_command_arguments(&record.command_arguments) {
        if script != record.process_name {
            return format!("{kind_label} — {script}");
        }
    }
    if !record.process_name.is_empty()
        && record.process_name.to_lowercase() != kind_label.to_lowercase()
        && record.kind != crate::core::process_kind::ProcessKind::Other
    {
        return format!("{kind_label} — {}", record.process_name);
    }
    if record.process_name.is_empty() {
        return kind_label.to_string();
    }
    record.process_name.clone()
}

fn item_matches_search(item: &ProcessListItem, search_text_lowercase: &str) -> bool {
    if search_text_lowercase.is_empty() {
        return true;
    }
    let record = &item.record;
    let mut haystacks: Vec<String> = vec![
        friendly_process_name(item),
        record.process_name.clone(),
        record.kind.label().to_string(),
        record.command_line(),
        record.process_identifier.to_string(),
        record.executable_path.clone(),
        record.working_directory.clone(),
    ];
    if let Some(custom_nickname) = &item.custom_nickname {
        haystacks.push(custom_nickname.clone());
    }
    if let Some(detected_nickname) = &record.project_nickname {
        haystacks.push(detected_nickname.clone());
    }
    for binding in &record.ports {
        haystacks.push(format!(":{}", binding.port));
        haystacks.push(binding.port.to_string());
        haystacks.push(binding.address.clone());
    }
    haystacks
        .iter()
        .any(|haystack| haystack.to_lowercase().contains(search_text_lowercase))
}

fn item_passes_filters(item: &ProcessListItem, criteria: &FilterCriteria) -> bool {
    let record = &item.record;
    if criteria.show_only_web_processes && !record.kind.is_web_process() {
        return false;
    }
    if !criteria.show_stopped_processes && item.managed_status == ManagedProcessStatus::Stopped {
        return false;
    }
    if !criteria.show_processes_without_ports
        && item.managed_status == ManagedProcessStatus::Running
        && !record.has_listening_port()
    {
        return false;
    }
    if let Some(protocol) = criteria.protocol_filter {
        if !record
            .ports
            .iter()
            .any(|binding| binding.protocol == protocol)
        {
            return false;
        }
    }
    true
}

fn primary_sort_value(item: &ProcessListItem, column: ColumnKind) -> f64 {
    let record = &item.record;
    match column {
        ColumnKind::LocalPort => record.primary_port().map_or(f64::MAX, f64::from),
        ColumnKind::CpuUsage => f64::from(record.cpu_percent),
        ColumnKind::MemoryUsage => record.memory_bytes as f64,
        ColumnKind::ThreadCount => record.thread_count.map_or(f64::MAX, f64::from),
        ColumnKind::ConnectionCount => record.connection_count.map_or(f64::MAX, f64::from),
        ColumnKind::RunningTime => record.start_time_unix_seconds as f64,
        _ => 0.0,
    }
}

pub fn apply_filter_criteria(
    items: &[ProcessListItem],
    criteria: &FilterCriteria,
) -> Vec<ProcessListItem> {
    let search_text_lowercase = criteria.search_text.trim().to_lowercase();
    let mut visible: Vec<ProcessListItem> = items
        .iter()
        .filter(|item| {
            item_passes_filters(item, criteria) && item_matches_search(item, &search_text_lowercase)
        })
        .cloned()
        .collect();

    let sort_column = criteria.sort_column;
    let ascending = criteria.sort_is_ascending;
    visible.sort_by(|left, right| {
        let ordering = match sort_column {
            ColumnKind::Process => friendly_process_name(left)
                .to_lowercase()
                .cmp(&friendly_process_name(right).to_lowercase()),
            ColumnKind::Status => left
                .managed_status
                .label()
                .cmp(right.managed_status.label()),
            ColumnKind::Protocol => left
                .record
                .ports
                .first()
                .map_or("", |binding| binding.protocol.label())
                .cmp(
                    right
                        .record
                        .ports
                        .first()
                        .map_or("", |binding| binding.protocol.label()),
                ),
            ColumnKind::Address => left
                .record
                .ports
                .first()
                .map_or("", |binding| binding.address.as_str())
                .cmp(
                    right
                        .record
                        .ports
                        .first()
                        .map_or("", |binding| binding.address.as_str()),
                ),
            _ => primary_sort_value(left, sort_column)
                .partial_cmp(&primary_sort_value(right, sort_column))
                .unwrap_or(std::cmp::Ordering::Equal),
        };
        let ordering = if ascending {
            ordering
        } else {
            ordering.reverse()
        };
        ordering.then_with(|| {
            left.record
                .process_identifier
                .cmp(&right.record.process_identifier)
        })
    });
    visible
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::process_kind::ProcessKind;
    use crate::core::process_record::{ExecutionState, PortBinding, ProcessRecord};

    fn make_item(
        entry_key: u64,
        process_name: &str,
        kind: ProcessKind,
        port: Option<u16>,
        status: ManagedProcessStatus,
    ) -> ProcessListItem {
        let ports = match port {
            Some(port) => vec![PortBinding {
                protocol: ProtocolKind::Tcp,
                address: "0.0.0.0".to_string(),
                port,
                is_listening: true,
            }],
            None => Vec::new(),
        };
        ProcessListItem {
            entry_key,
            managed_status: status,
            custom_nickname: None,
            record: ProcessRecord {
                process_identifier: entry_key as u32 * 100,
                parent_process_identifier: None,
                process_name: process_name.to_string(),
                executable_path: format!("/usr/bin/{process_name}"),
                command_arguments: vec![process_name.to_string()],
                working_directory: "/tmp".to_string(),
                kind,
                cpu_percent: 1.0,
                memory_bytes: 1024,
                thread_count: None,
                open_file_count: None,
                connection_count: None,
                start_time_unix_seconds: 1_700_000_000,
                execution_state: ExecutionState::Sleeping,
                project_nickname: None,
                project_nickname_source: None,
                ports,
                user_name: "test".to_string(),
            },
        }
    }

    fn default_criteria() -> FilterCriteria {
        FilterCriteria {
            search_text: String::new(),
            show_only_web_processes: false,
            show_stopped_processes: true,
            show_processes_without_ports: true,
            protocol_filter: None,
            sort_column: ColumnKind::Process,
            sort_is_ascending: true,
        }
    }

    #[test]
    fn hides_stopped_and_non_web_when_requested() {
        let items = vec![
            make_item(
                1,
                "node",
                ProcessKind::Node,
                Some(3000),
                ManagedProcessStatus::Running,
            ),
            make_item(
                2,
                "bash",
                ProcessKind::Other,
                Some(4000),
                ManagedProcessStatus::Running,
            ),
            make_item(
                3,
                "python3",
                ProcessKind::Python,
                Some(5000),
                ManagedProcessStatus::Stopped,
            ),
        ];
        let mut criteria = default_criteria();
        criteria.show_only_web_processes = true;
        criteria.show_stopped_processes = false;
        let visible = apply_filter_criteria(&items, &criteria);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible.first().map(|item| item.entry_key), Some(1));
    }

    #[test]
    fn search_matches_port_and_pid() {
        let items = vec![
            make_item(
                1,
                "node",
                ProcessKind::Node,
                Some(3000),
                ManagedProcessStatus::Running,
            ),
            make_item(
                2,
                "python3",
                ProcessKind::Python,
                Some(5000),
                ManagedProcessStatus::Running,
            ),
        ];
        let mut criteria = default_criteria();
        criteria.search_text = "5000".to_string();
        let visible = apply_filter_criteria(&items, &criteria);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible.first().map(|item| item.entry_key), Some(2));
    }
}
