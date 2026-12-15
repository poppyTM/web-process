use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ColumnKind {
    Process,
    LocalPort,
    Protocol,
    Address,
    CpuUsage,
    MemoryUsage,
    ThreadCount,
    ConnectionCount,
    RunningTime,
    Status,
}

impl ColumnKind {
    pub fn all_columns() -> [ColumnKind; 10] {
        [
            ColumnKind::Process,
            ColumnKind::LocalPort,
            ColumnKind::Protocol,
            ColumnKind::Address,
            ColumnKind::CpuUsage,
            ColumnKind::MemoryUsage,
            ColumnKind::ThreadCount,
            ColumnKind::ConnectionCount,
            ColumnKind::RunningTime,
            ColumnKind::Status,
        ]
    }
}

pub fn default_visible_columns() -> Vec<ColumnKind> {
    ColumnKind::all_columns().to_vec()
}
