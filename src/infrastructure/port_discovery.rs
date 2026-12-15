use std::collections::{HashMap, HashSet};

use crate::core::process_record::{ExecutionState, PortBinding, ProtocolKind};

#[derive(Clone, Debug, Default)]
pub struct ProcessPlatformExtras {
    pub thread_count: Option<u32>,
    pub open_file_count: Option<u32>,
    pub connection_count: Option<u32>,
    pub user_name: String,
    pub execution_state_override: Option<ExecutionState>,
}

#[derive(Clone, Debug, Default)]
pub struct PlatformDiscovery {
    pub ports_by_process: HashMap<u32, Vec<PortBinding>>,
    pub extras_by_process: HashMap<u32, ProcessPlatformExtras>,
}

#[derive(Clone, Debug)]
pub struct RawSocket {
    pub protocol: ProtocolKind,
    pub address: String,
    pub port: u16,
    pub inode: u64,
    pub is_listening: bool,
    pub is_established_connection: bool,
}

fn decode_ipv4_address(hex_address: &str) -> String {
    if hex_address.len() < 8 {
        return hex_address.to_string();
    }
    let mut octets = [0u8; 4];
    for (index, octet) in octets.iter_mut().enumerate() {
        let start = index * 2;
        *octet = u8::from_str_radix(&hex_address[start..start + 2], 16).unwrap_or(0);
    }
    octets.reverse();
    format!("{}.{}.{}.{}", octets[0], octets[1], octets[2], octets[3])
}

fn decode_ipv6_address(hex_address: &str) -> String {
    if hex_address.len() != 32 {
        return hex_address.to_string();
    }
    let mut segments = [0u16; 8];
    for word_index in 0..4 {
        let word_hex = &hex_address[word_index * 8..word_index * 8 + 8];
        let mut reversed_bytes = [0u8; 4];
        for (byte_index, reversed_byte) in reversed_bytes.iter_mut().enumerate() {
            let start = byte_index * 2;
            *reversed_byte = u8::from_str_radix(&word_hex[start..start + 2], 16).unwrap_or(0);
        }
        reversed_bytes.reverse();
        let word_value = u16::from_be_bytes([reversed_bytes[0], reversed_bytes[1]]);
        let second_value = u16::from_be_bytes([reversed_bytes[2], reversed_bytes[3]]);
        segments[word_index * 2] = word_value;
        segments[word_index * 2 + 1] = second_value;
    }
    std::net::Ipv6Addr::new(
        segments[0],
        segments[1],
        segments[2],
        segments[3],
        segments[4],
        segments[5],
        segments[6],
        segments[7],
    )
    .to_string()
}

pub fn parse_proc_net_sockets(
    content: &str,
    protocol: ProtocolKind,
    is_ipv6: bool,
) -> Vec<RawSocket> {
    let mut sockets = Vec::new();
    for line in content.lines().skip(1) {
        let columns: Vec<&str> = line.split_whitespace().collect();
        if columns.len() < 10 {
            continue;
        }
        let local_address_column = columns[1];
        let Some((hex_address, hex_port)) = local_address_column.split_once(':') else {
            continue;
        };
        let Ok(port) = u16::from_str_radix(hex_port, 16) else {
            continue;
        };
        let state = columns[3];
        let inode: u64 = columns[9].parse().unwrap_or(0);
        let address = if is_ipv6 {
            decode_ipv6_address(hex_address)
        } else {
            decode_ipv4_address(hex_address)
        };
        let is_listening = match protocol {
            ProtocolKind::Tcp => state == "0A",
            ProtocolKind::Udp => state == "07",
        };
        sockets.push(RawSocket {
            protocol,
            address,
            port,
            inode,
            is_listening,
            is_established_connection: state == "01",
        });
    }
    sockets
}

pub fn parse_passwd_user_name(passwd_content: &str, user_identifier: u32) -> String {
    let wanted = user_identifier.to_string();
    for line in passwd_content.lines() {
        let fields: Vec<&str> = line.split(':').collect();
        if fields.len() >= 3 && fields[2] == wanted {
            return fields
                .first()
                .map(|value| value.to_string())
                .unwrap_or_default();
        }
    }
    wanted
}

pub fn parse_proc_status_extras(
    status_content: &str,
    stat_content: &str,
) -> (Option<u32>, Option<u32>) {
    let mut thread_count: Option<u32> = None;
    let mut first_user_identifier: Option<u32> = None;
    for line in status_content.lines() {
        if let Some(value) = line.strip_prefix("Threads:") {
            thread_count = value.trim().parse::<u32>().ok();
        }
        if let Some(value) = line.strip_prefix("Uid:") {
            first_user_identifier = value
                .split_whitespace()
                .next()
                .and_then(|token| token.parse::<u32>().ok());
        }
    }
    let _ = stat_content;
    (thread_count, first_user_identifier)
}

pub fn parse_proc_stat_execution_state(stat_content: &str) -> ExecutionState {
    let Some(closing_paren_index) = stat_content.rfind(')') else {
        return ExecutionState::Unknown;
    };
    let remainder = &stat_content[closing_paren_index + 1..];
    match remainder.split_whitespace().next() {
        Some("R") => ExecutionState::Running,
        Some("S") => ExecutionState::Sleeping,
        Some("D") => ExecutionState::DiskSleep,
        Some("T") | Some("t") => ExecutionState::Stopped,
        Some("Z") => ExecutionState::Zombie,
        Some("X") | Some("x") => ExecutionState::Dead,
        Some("I") => ExecutionState::Idle,
        _ => ExecutionState::Unknown,
    }
}

#[cfg(target_os = "linux")]
fn read_socket_tables() -> Vec<RawSocket> {
    let tables: [(&str, ProtocolKind, bool); 4] = [
        ("/proc/net/tcp", ProtocolKind::Tcp, false),
        ("/proc/net/tcp6", ProtocolKind::Tcp, true),
        ("/proc/net/udp", ProtocolKind::Udp, false),
        ("/proc/net/udp6", ProtocolKind::Udp, true),
    ];
    let mut sockets = Vec::new();
    for (path, protocol, is_ipv6) in tables {
        if let Ok(content) = std::fs::read_to_string(path) {
            sockets.extend(parse_proc_net_sockets(&content, protocol, is_ipv6));
        }
    }
    sockets
}

#[cfg(target_os = "linux")]
fn discover_on_linux() -> PlatformDiscovery {
    let raw_sockets = read_socket_tables();
    let wanted_inodes: HashSet<u64> = raw_sockets
        .iter()
        .filter(|socket| socket.inode != 0)
        .map(|socket| socket.inode)
        .collect();

    let mut inode_owner: HashMap<u64, u32> = HashMap::new();
    let mut open_file_counts: HashMap<u32, u32> = HashMap::new();
    let mut extras_by_process: HashMap<u32, ProcessPlatformExtras> = HashMap::new();
    let passwd_content = std::fs::read_to_string("/etc/passwd").unwrap_or_default();

    let Ok(proc_entries) = std::fs::read_dir("/proc") else {
        return PlatformDiscovery::default();
    };
    for proc_entry in proc_entries.flatten() {
        let process_name = proc_entry.file_name();
        let Some(process_name_text) = process_name.to_str() else {
            continue;
        };
        let Ok(process_identifier) = process_name_text.parse::<u32>() else {
            continue;
        };
        let fd_directory = proc_entry.path().join("fd");
        let mut open_file_count: u32 = 0;
        if let Ok(fd_entries) = std::fs::read_dir(&fd_directory) {
            for fd_entry in fd_entries.flatten() {
                open_file_count = open_file_count.saturating_add(1);
                if wanted_inodes.is_empty() {
                    continue;
                }
                if let Ok(link_target) = std::fs::read_link(fd_entry.path()) {
                    let link_text = link_target.to_string_lossy();
                    if let Some(inode_text) = link_text
                        .strip_prefix("socket:[")
                        .and_then(|value| value.strip_suffix(']'))
                    {
                        if let Ok(inode) = inode_text.parse::<u64>() {
                            if wanted_inodes.contains(&inode) {
                                inode_owner.insert(inode, process_identifier);
                            }
                        }
                    }
                }
            }
        }
        open_file_counts.insert(process_identifier, open_file_count);

        let status_content =
            std::fs::read_to_string(proc_entry.path().join("status")).unwrap_or_default();
        let stat_content =
            std::fs::read_to_string(proc_entry.path().join("stat")).unwrap_or_default();
        let (thread_count, user_identifier) =
            parse_proc_status_extras(&status_content, &stat_content);
        let user_name = match user_identifier {
            Some(user_identifier) => parse_passwd_user_name(&passwd_content, user_identifier),
            None => String::new(),
        };
        extras_by_process.insert(
            process_identifier,
            ProcessPlatformExtras {
                thread_count,
                open_file_count: Some(open_file_count),
                connection_count: Some(0),
                user_name,
                execution_state_override: Some(parse_proc_stat_execution_state(&stat_content)),
            },
        );
    }

    let mut ports_by_process: HashMap<u32, Vec<PortBinding>> = HashMap::new();
    for socket in &raw_sockets {
        if socket.inode == 0 {
            continue;
        }
        let Some(owner_identifier) = inode_owner.get(&socket.inode) else {
            continue;
        };
        if socket.is_established_connection {
            if let Some(extras) = extras_by_process.get_mut(owner_identifier) {
                extras.connection_count =
                    Some(extras.connection_count.unwrap_or(0).saturating_add(1));
            }
            continue;
        }
        if socket.is_listening {
            ports_by_process
                .entry(*owner_identifier)
                .or_default()
                .push(PortBinding {
                    protocol: socket.protocol,
                    address: socket.address.clone(),
                    port: socket.port,
                    is_listening: true,
                });
        }
    }
    for bindings in ports_by_process.values_mut() {
        bindings.sort_by(|left, right| {
            left.port
                .cmp(&right.port)
                .then_with(|| left.protocol.label().cmp(right.protocol.label()))
                .then_with(|| left.address.cmp(&right.address))
        });
        bindings.dedup();
    }

    PlatformDiscovery {
        ports_by_process,
        extras_by_process,
    }
}

#[allow(dead_code)] // parser testado usado apenas no macOS
pub fn parse_lsof_field_output(
    content: &str,
    protocol: ProtocolKind,
) -> HashMap<u32, Vec<PortBinding>> {
    let mut ports_by_process: HashMap<u32, Vec<PortBinding>> = HashMap::new();
    let mut current_process_identifier: Option<u32> = None;
    for line in content.lines() {
        if let Some(pid_text) = line.strip_prefix('p') {
            current_process_identifier = pid_text.trim().parse::<u32>().ok();
            continue;
        }
        if let Some(network_text) = line.strip_prefix('n') {
            let Some(process_identifier) = current_process_identifier else {
                continue;
            };
            let network_text = network_text.trim();
            let Some((address, port_text)) = network_text.rsplit_once(':') else {
                continue;
            };
            let Ok(port) = port_text.trim().parse::<u16>() else {
                continue;
            };
            ports_by_process
                .entry(process_identifier)
                .or_default()
                .push(PortBinding {
                    protocol,
                    address: address
                        .trim_matches(|character| character == '[' || character == ']')
                        .to_string(),
                    port,
                    is_listening: true,
                });
        }
    }
    ports_by_process
}

#[cfg(target_os = "macos")]
fn discover_on_macos() -> PlatformDiscovery {
    let mut ports_by_process: HashMap<u32, Vec<PortBinding>> = HashMap::new();
    let commands: [(&[&str], ProtocolKind); 2] = [
        (
            &["-iTCP", "-sTCP:LISTEN", "-P", "-n", "-F", "pn"],
            ProtocolKind::Tcp,
        ),
        (&["-iUDP", "-P", "-n", "-F", "pn"], ProtocolKind::Udp),
    ];
    for (arguments, protocol) in commands {
        if let Ok(output) = std::process::Command::new("lsof").args(arguments).output() {
            let text = String::from_utf8_lossy(&output.stdout);
            for (process_identifier, bindings) in parse_lsof_field_output(&text, protocol) {
                ports_by_process
                    .entry(process_identifier)
                    .or_default()
                    .extend(bindings);
            }
        }
    }
    PlatformDiscovery {
        ports_by_process,
        extras_by_process: HashMap::new(),
    }
}

#[allow(dead_code)] // parser testado usado apenas no Windows
pub fn parse_netstat_output(
    content: &str,
    protocol: ProtocolKind,
) -> HashMap<u32, Vec<PortBinding>> {
    let mut ports_by_process: HashMap<u32, Vec<PortBinding>> = HashMap::new();
    for line in content.lines() {
        let columns: Vec<&str> = line.split_whitespace().collect();
        if columns.len() < 4 {
            continue;
        }
        let line_protocol = columns.first().copied().unwrap_or_default();
        if !line_protocol.eq_ignore_ascii_case(protocol.label()) {
            continue;
        }
        let local_address = columns[1];
        let is_listening = match protocol {
            ProtocolKind::Tcp => columns
                .iter()
                .any(|column| column.eq_ignore_ascii_case("LISTENING")),
            ProtocolKind::Udp => true,
        };
        if !is_listening {
            continue;
        }
        let Some((address, port_text)) = local_address.rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port_text.parse::<u16>() else {
            continue;
        };
        let Some(last_column) = columns.last() else {
            continue;
        };
        let Ok(process_identifier) = last_column.parse::<u32>() else {
            continue;
        };
        ports_by_process
            .entry(process_identifier)
            .or_default()
            .push(PortBinding {
                protocol,
                address: address.to_string(),
                port,
                is_listening: true,
            });
    }
    ports_by_process
}

#[cfg(target_os = "windows")]
fn discover_on_windows() -> PlatformDiscovery {
    let mut ports_by_process: HashMap<u32, Vec<PortBinding>> = HashMap::new();
    let commands: [(&[&str], ProtocolKind); 2] = [
        (&["-ano", "-p", "TCP"], ProtocolKind::Tcp),
        (&["-ano", "-p", "UDP"], ProtocolKind::Udp),
    ];
    for (arguments, protocol) in commands {
        if let Ok(output) = std::process::Command::new("netstat")
            .args(arguments)
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for (process_identifier, bindings) in parse_netstat_output(&text, protocol) {
                ports_by_process
                    .entry(process_identifier)
                    .or_default()
                    .extend(bindings);
            }
        }
    }
    PlatformDiscovery {
        ports_by_process,
        extras_by_process: HashMap::new(),
    }
}

pub fn discover_process_ports_and_extras() -> PlatformDiscovery {
    #[cfg(target_os = "linux")]
    {
        return discover_on_linux();
    }
    #[cfg(target_os = "macos")]
    {
        return discover_on_macos();
    }
    #[cfg(target_os = "windows")]
    {
        return discover_on_windows();
    }
    #[allow(unreachable_code)]
    PlatformDiscovery::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_net_tcp_listening_socket() {
        let content = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 12345 1 0000000000000000 100 0 0 10 0\n";
        let sockets = parse_proc_net_sockets(content, ProtocolKind::Tcp, false);
        assert_eq!(sockets.len(), 1);
        let socket = &sockets[0];
        assert_eq!(socket.port, 8080);
        assert_eq!(socket.address, "127.0.0.1");
        assert!(socket.is_listening);
        assert_eq!(socket.inode, 12345);
    }

    #[test]
    fn parses_lsof_field_output() {
        let content = "p1234\nn*:3000\np5678\nn127.0.0.1:5000\n";
        let parsed = parse_lsof_field_output(content, ProtocolKind::Tcp);
        assert_eq!(parsed.get(&1234).map(|bindings| bindings.len()), Some(1));
        assert_eq!(parsed.get(&1234).unwrap_or(&Vec::new())[0].port, 3000);
        assert_eq!(parsed.get(&5678).unwrap_or(&Vec::new())[0].port, 5000);
    }

    #[test]
    fn parses_netstat_listening_line() {
        let content =
            "  TCP    0.0.0.0:8080           0.0.0.0:0              LISTENING       4321\n";
        let parsed = parse_netstat_output(content, ProtocolKind::Tcp);
        assert_eq!(parsed.get(&4321).unwrap_or(&Vec::new())[0].port, 8080);
    }

    #[test]
    fn parses_passwd_user_name() {
        let content =
            "root:x:0:0:root:/root:/bin/bash\nraillen:x:1000:1000::/home/raillen:/bin/bash\n";
        assert_eq!(parse_passwd_user_name(content, 1000), "raillen");
        assert_eq!(parse_passwd_user_name(content, 9999), "9999");
    }
}
