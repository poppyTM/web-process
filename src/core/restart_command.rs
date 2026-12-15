use crate::core::interface_catalog::{coded, InterfaceCatalog};
use crate::core::process_record::ProcessRecord;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestartCommandSpec {
    pub program: String,
    pub arguments: Vec<String>,
    pub environment_variables: Vec<(String, String)>,
    pub port_strategy_description: String,
}

fn parse_port_token(token: &str) -> Option<u16> {
    token.parse::<u16>().ok()
}

fn replace_port_in_listen_token(token: &str, old_ports: &[u16], new_port: u16) -> Option<String> {
    let trimmed = token.trim_matches(|character| character == '"' || character == '\'');
    let colon_index = trimmed.rfind(':')?;
    let possible_port = &trimmed[colon_index + 1..];
    let parsed_port = parse_port_token(possible_port)?;
    if old_ports.contains(&parsed_port) {
        return Some(format!("{}{new_port}", &trimmed[..=colon_index]));
    }
    None
}

fn transform_arguments(
    command_arguments: &[String],
    old_ports: &[u16],
    new_port: u16,
) -> (Vec<String>, Vec<String>) {
    let mut transformed_arguments: Vec<String> = Vec::with_capacity(command_arguments.len());
    let mut applied_strategies: Vec<String> = Vec::new();
    let mut index = 0;
    while index < command_arguments.len() {
        let token = &command_arguments[index];

        if let Some(port_value) = token.strip_prefix("--port=") {
            if let Some(parsed_port) = parse_port_token(port_value) {
                if old_ports.contains(&parsed_port) {
                    transformed_arguments.push(format!("--port={new_port}"));
                    applied_strategies.push(format!("--port={new_port}"));
                    index += 1;
                    continue;
                }
            }
        }
        if let Some(port_value) = token.strip_prefix("-port=") {
            if let Some(parsed_port) = parse_port_token(port_value) {
                if old_ports.contains(&parsed_port) {
                    transformed_arguments.push(format!("-port={new_port}"));
                    applied_strategies.push(format!("-port={new_port}"));
                    index += 1;
                    continue;
                }
            }
        }
        if token == "PORT" {
            transformed_arguments.push(token.clone());
            index += 1;
            continue;
        }
        if let Some(port_value) = token.strip_prefix("PORT=") {
            if let Some(parsed_port) = parse_port_token(port_value) {
                if old_ports.contains(&parsed_port) {
                    transformed_arguments.push(format!("PORT={new_port}"));
                    applied_strategies.push(format!("PORT={new_port}"));
                    index += 1;
                    continue;
                }
            }
        }

        let is_separate_port_flag = token == "--port" || token == "-port" || token == "-p";
        if is_separate_port_flag && index + 1 < command_arguments.len() {
            let next_token = &command_arguments[index + 1];
            if let Some(parsed_port) = parse_port_token(next_token) {
                if old_ports.contains(&parsed_port) {
                    transformed_arguments.push(token.clone());
                    transformed_arguments.push(new_port.to_string());
                    applied_strategies.push(format!("{token} {new_port}"));
                    index += 2;
                    continue;
                }
            }
        }

        if let Some(parsed_port) = parse_port_token(token) {
            if old_ports.contains(&parsed_port) && index > 0 {
                transformed_arguments.push(new_port.to_string());
                applied_strategies.push(new_port.to_string());
                index += 1;
                continue;
            }
        }

        if let Some(replaced_token) = replace_port_in_listen_token(token, old_ports, new_port) {
            if token.contains(':') && !token.starts_with("http") {
                transformed_arguments.push(replaced_token.clone());
                applied_strategies.push(replaced_token);
                index += 1;
                continue;
            }
        }

        transformed_arguments.push(token.clone());
        index += 1;
    }
    (transformed_arguments, applied_strategies)
}

pub fn build_restart_spec(
    record: &ProcessRecord,
    requested_new_port: Option<u16>,
    text: &InterfaceCatalog,
) -> RestartCommandSpec {
    let program = if !record.executable_path.is_empty() {
        record.executable_path.clone()
    } else {
        record
            .command_arguments
            .first()
            .cloned()
            .unwrap_or_else(|| record.process_name.clone())
    };
    let source_arguments: Vec<String> = if record.command_arguments.len() > 1 {
        record.command_arguments[1..].to_vec()
    } else {
        Vec::new()
    };
    let old_ports = record.listening_ports();
    let effective_new_port = requested_new_port.or_else(|| record.primary_port());

    let (arguments, applied_strategies) = match effective_new_port {
        Some(new_port) if requested_new_port.is_some() && !old_ports.contains(&new_port) => {
            transform_arguments(&source_arguments, &old_ports, new_port)
        }
        _ => (source_arguments.clone(), Vec::<String>::new()),
    };

    let mut environment_variables: Vec<(String, String)> = Vec::new();
    let mut strategy_parts: Vec<String> = Vec::new();
    if let Some(new_port) = effective_new_port {
        environment_variables.push(("PORT".to_string(), new_port.to_string()));
        if requested_new_port.is_some() {
            strategy_parts.push(text.fill("strategy_port_env", &[("port", &new_port.to_string())]));
        }
    }
    if !applied_strategies.is_empty() {
        strategy_parts
            .push(text.fill("strategy_args", &[("args", &applied_strategies.join(", "))]));
    }

    let port_strategy_description = if requested_new_port.is_some() {
        let port = effective_new_port.unwrap_or(0).to_string();
        if strategy_parts.is_empty() {
            text.fill("strategy_restart_port_env", &[("port", &port)])
        } else {
            text.fill(
                "strategy_restart_via",
                &[
                    ("port", &port),
                    ("via", &strategy_parts.join(text.phrase("strategy_joiner"))),
                ],
            )
        }
    } else if record.primary_port().is_some() {
        text.phrase("strategy_same_port").to_string()
    } else {
        text.phrase("strategy_no_port").to_string()
    };

    RestartCommandSpec {
        program,
        arguments,
        environment_variables,
        port_strategy_description,
    }
}

pub fn split_command_line(command_line: &str) -> Result<Vec<String>, String> {
    let mut arguments: Vec<String> = Vec::new();
    let mut current_argument = String::new();
    let mut inside_single_quotes = false;
    let mut inside_double_quotes = false;
    let mut has_current_argument = false;
    let mut characters = command_line.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\'' if !inside_double_quotes => {
                inside_single_quotes = !inside_single_quotes;
                has_current_argument = true;
            }
            '"' if !inside_single_quotes => {
                inside_double_quotes = !inside_double_quotes;
                has_current_argument = true;
            }
            '\\' if !inside_single_quotes => {
                if let Some(next_character) = characters.next() {
                    current_argument.push(next_character);
                    has_current_argument = true;
                }
            }
            character
                if character.is_whitespace() && !inside_single_quotes && !inside_double_quotes =>
            {
                if has_current_argument {
                    arguments.push(std::mem::take(&mut current_argument));
                    has_current_argument = false;
                }
            }
            character => {
                current_argument.push(character);
                has_current_argument = true;
            }
        }
    }
    if inside_single_quotes || inside_double_quotes {
        return Err(coded("unclosed_quotes", &[]));
    }
    if has_current_argument {
        arguments.push(current_argument);
    }
    if arguments.is_empty() {
        return Err(coded("empty_command", &[]));
    }
    Ok(arguments)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::interface_catalog::{InterfaceCatalog, InterfaceLanguage};
    use crate::core::process_kind::ProcessKind;
    use crate::core::process_record::{ExecutionState, PortBinding, ProtocolKind};

    fn text() -> InterfaceCatalog {
        InterfaceCatalog::for_language(InterfaceLanguage::Portuguese)
    }

    fn make_record(arguments: &[&str], port: u16) -> ProcessRecord {
        ProcessRecord {
            process_identifier: 42,
            parent_process_identifier: None,
            process_name: "node".to_string(),
            executable_path: "/usr/bin/node".to_string(),
            command_arguments: arguments.iter().map(|value| value.to_string()).collect(),
            working_directory: "/tmp/app".to_string(),
            kind: ProcessKind::Node,
            cpu_percent: 0.0,
            memory_bytes: 0,
            thread_count: None,
            open_file_count: None,
            connection_count: None,
            start_time_unix_seconds: 0,
            execution_state: ExecutionState::Running,
            project_nickname: None,
            project_nickname_source: None,
            ports: vec![PortBinding {
                protocol: ProtocolKind::Tcp,
                address: "0.0.0.0".to_string(),
                port,
                is_listening: true,
            }],
            user_name: "test".to_string(),
        }
    }

    #[test]
    fn replaces_equals_port_argument() {
        let record = make_record(&["node", "server.js", "--port=3000"], 3000);
        let specification = build_restart_spec(&record, Some(4000), &text());
        assert_eq!(
            specification.arguments,
            vec!["server.js".to_string(), "--port=4000".to_string()]
        );
        assert!(specification
            .environment_variables
            .contains(&("PORT".to_string(), "4000".to_string())));
    }

    #[test]
    fn replaces_related_numeric_argument_only_for_old_port() {
        let record = make_record(&["python3", "-m", "http.server", "8000"], 8000);
        let specification = build_restart_spec(&record, Some(9000), &text());
        assert_eq!(
            specification.arguments,
            vec![
                "-m".to_string(),
                "http.server".to_string(),
                "9000".to_string()
            ]
        );
    }

    #[test]
    fn keeps_other_numeric_arguments() {
        let record = make_record(&["node", "server.js", "--workers", "4"], 3000);
        let specification = build_restart_spec(&record, Some(4000), &text());
        assert_eq!(
            specification.arguments,
            vec![
                "server.js".to_string(),
                "--workers".to_string(),
                "4".to_string()
            ]
        );
    }

    #[test]
    fn splits_quoted_command_line() {
        let arguments =
            split_command_line("python3 -m flask --app \"my app.py\" run").unwrap_or_default();
        assert_eq!(
            arguments,
            vec![
                "python3".to_string(),
                "-m".to_string(),
                "flask".to_string(),
                "--app".to_string(),
                "my app.py".to_string(),
                "run".to_string()
            ]
        );
    }
}
