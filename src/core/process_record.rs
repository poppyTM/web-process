use crate::core::process_kind::ProcessKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProtocolKind {
    Tcp,
    Udp,
}

impl ProtocolKind {
    pub fn label(self) -> &'static str {
        match self {
            ProtocolKind::Tcp => "TCP",
            ProtocolKind::Udp => "UDP",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortBinding {
    pub protocol: ProtocolKind,
    pub address: String,
    pub port: u16,
    pub is_listening: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionState {
    Running,
    Sleeping,
    Idle,
    DiskSleep,
    Stopped,
    Zombie,
    Dead,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManagedProcessStatus {
    Running,
    Paused,
    Stopped,
}

impl ManagedProcessStatus {
    pub fn label(self) -> &'static str {
        match self {
            ManagedProcessStatus::Running => "Rodando",
            ManagedProcessStatus::Paused => "Pausado",
            ManagedProcessStatus::Stopped => "Parado",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProcessRecord {
    pub process_identifier: u32,
    pub parent_process_identifier: Option<u32>,
    pub process_name: String,
    pub executable_path: String,
    pub command_arguments: Vec<String>,
    pub working_directory: String,
    pub kind: ProcessKind,
    pub cpu_percent: f32,
    pub memory_bytes: u64,
    pub thread_count: Option<u32>,
    pub open_file_count: Option<u32>,
    pub connection_count: Option<u32>,
    pub start_time_unix_seconds: u64,
    pub execution_state: ExecutionState,
    pub project_nickname: Option<String>,
    pub project_nickname_source: Option<String>,
    pub ports: Vec<PortBinding>,
    pub user_name: String,
}

impl ProcessRecord {
    pub fn command_line(&self) -> String {
        self.command_arguments.join(" ")
    }

    pub fn primary_port(&self) -> Option<u16> {
        self.ports
            .iter()
            .filter(|binding| binding.is_listening)
            .map(|binding| binding.port)
            .min()
            .or_else(|| self.ports.first().map(|binding| binding.port))
    }

    pub fn has_listening_port(&self) -> bool {
        self.ports.iter().any(|binding| binding.is_listening)
    }

    pub fn listening_ports(&self) -> Vec<u16> {
        let mut ports: Vec<u16> = self
            .ports
            .iter()
            .filter(|binding| binding.is_listening)
            .map(|binding| binding.port)
            .collect();
        ports.sort_unstable();
        ports.dedup();
        ports
    }
}

#[derive(Clone, Debug)]
pub struct ProcessListItem {
    pub entry_key: u64,
    pub record: ProcessRecord,
    pub managed_status: ManagedProcessStatus,
    pub custom_nickname: Option<String>,
}
