use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProcessKind {
    Node,
    Npm,
    Pnpm,
    Yarn,
    Bun,
    Deno,
    Npx,
    Python,
    Go,
    Docker,
    Nginx,
    Apache,
    Caddy,
    Java,
    Php,
    Ruby,
    Dotnet,
    RustServer,
    Database,
    NextApplication,
    ViteApplication,
    Other,
}

impl ProcessKind {
    pub fn label(self) -> &'static str {
        match self {
            ProcessKind::Node => "Node.js",
            ProcessKind::Npm => "npm",
            ProcessKind::Pnpm => "pnpm",
            ProcessKind::Yarn => "Yarn",
            ProcessKind::Bun => "Bun",
            ProcessKind::Deno => "Deno",
            ProcessKind::Npx => "npx",
            ProcessKind::Python => "Python",
            ProcessKind::Go => "Go",
            ProcessKind::Docker => "Docker",
            ProcessKind::Nginx => "Nginx",
            ProcessKind::Apache => "Apache",
            ProcessKind::Caddy => "Caddy",
            ProcessKind::Java => "Java",
            ProcessKind::Php => "PHP",
            ProcessKind::Ruby => "Ruby",
            ProcessKind::Dotnet => ".NET",
            ProcessKind::RustServer => "Rust",
            ProcessKind::Database => "Banco de dados",
            ProcessKind::NextApplication => "Next.js",
            ProcessKind::ViteApplication => "Vite",
            ProcessKind::Other => "Outro",
        }
    }

    pub fn is_web_process(self) -> bool {
        self != ProcessKind::Other
    }
}

fn executable_stem(executable_path: &str, process_name: &str) -> String {
    let candidate: String = if executable_path.is_empty() {
        process_name.to_string()
    } else {
        Path::new(executable_path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| executable_path.to_string())
    };
    let stem = candidate.strip_suffix(".exe").unwrap_or(candidate.as_str());
    stem.to_lowercase()
}

const DATABASE_EXECUTABLES: &[&str] = &[
    "postgres",
    "mysqld",
    "mariadbd",
    "redis-server",
    "mongod",
    "clickhouse-server",
];

pub fn classify_process_kind(
    process_name: &str,
    executable_path: &str,
    command_arguments: &[String],
) -> ProcessKind {
    let executable = executable_stem(executable_path, process_name);
    let lower_name = process_name.to_lowercase();
    let command_line = command_arguments.join(" ").to_lowercase();
    let executable_path_lower = executable_path.to_lowercase();

    if executable.contains("docker") || command_line.contains("docker-proxy") {
        return ProcessKind::Docker;
    }
    if executable == "nginx" || lower_name == "nginx" {
        return ProcessKind::Nginx;
    }
    if executable == "httpd" || executable == "apache2" || lower_name == "apache2" {
        return ProcessKind::Apache;
    }
    if executable == "caddy" {
        return ProcessKind::Caddy;
    }
    if DATABASE_EXECUTABLES
        .iter()
        .any(|database| executable.contains(database))
    {
        return ProcessKind::Database;
    }
    if command_line.contains("next-server")
        || command_line.contains("next dev")
        || command_line.contains("next start")
    {
        return ProcessKind::NextApplication;
    }
    if command_line.contains("vite")
        && (executable.contains("node")
            || executable.contains("vite")
            || command_line.contains("node_modules/.bin/vite")
            || command_line.contains(".bin/vite"))
    {
        return ProcessKind::ViteApplication;
    }
    if executable_path_lower.contains("/target/debug/")
        || executable_path_lower.contains("/target/release/")
        || (executable == "cargo" && command_line.contains("cargo run"))
    {
        return ProcessKind::RustServer;
    }
    match executable.as_str() {
        "deno" => ProcessKind::Deno,
        "bun" => ProcessKind::Bun,
        "npx" => ProcessKind::Npx,
        "npm" => ProcessKind::Npm,
        "pnpm" => ProcessKind::Pnpm,
        "yarn" => ProcessKind::Yarn,
        "node" => ProcessKind::Node,
        "python" | "python3" | "uvicorn" | "gunicorn" | "flask" => ProcessKind::Python,
        "go" => ProcessKind::Go,
        "java" => ProcessKind::Java,
        "php" => ProcessKind::Php,
        "ruby" => ProcessKind::Ruby,
        "dotnet" => ProcessKind::Dotnet,
        _ => {
            if command_line.contains("uvicorn")
                || command_line.contains("flask")
                || lower_name.contains("python")
            {
                ProcessKind::Python
            } else if lower_name.contains("node") {
                ProcessKind::Node
            } else {
                ProcessKind::Other
            }
        }
    }
}

pub fn script_detail_from_command_arguments(command_arguments: &[String]) -> Option<String> {
    for argument in command_arguments.iter().skip(1) {
        let lowered = argument.to_lowercase();
        if lowered.ends_with(".js")
            || lowered.ends_with(".ts")
            || lowered.ends_with(".mjs")
            || lowered.ends_with(".py")
            || lowered.ends_with(".rb")
            || lowered.ends_with(".php")
        {
            if let Some(file_name) = Path::new(argument).file_name() {
                return Some(file_name.to_string_lossy().into_owned());
            }
            return Some(argument.clone());
        }
    }
    None
}

pub fn framework_detail_from_command_arguments(
    command_arguments: &[String],
) -> Option<&'static str> {
    let command_line = command_arguments.join(" ").to_lowercase();
    let frameworks: &[(&str, &str)] = &[
        ("flask", "Flask"),
        ("uvicorn", "Uvicorn"),
        ("fastapi", "FastAPI"),
        ("django", "Django"),
        ("runserver", "Django"),
        ("gunicorn", "Gunicorn"),
        ("http.server", "HTTP Server"),
        ("rails server", "Rails"),
        ("puma", "Puma"),
        ("artisan serve", "Laravel"),
        ("spring-boot", "Spring Boot"),
    ];
    for (needle, label) in frameworks {
        if command_line.contains(needle) {
            return Some(label);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn classifies_node_npm_python_deno_and_bun() {
        assert_eq!(
            classify_process_kind("node", "/usr/bin/node", &arguments(&["node", "server.js"])),
            ProcessKind::Node
        );
        assert_eq!(
            classify_process_kind(
                "python3",
                "/usr/bin/python3",
                &arguments(&["python3", "app.py"])
            ),
            ProcessKind::Python
        );
        assert_eq!(
            classify_process_kind(
                "deno",
                "/usr/bin/deno",
                &arguments(&["deno", "run", "serve.ts"])
            ),
            ProcessKind::Deno
        );
        assert_eq!(
            classify_process_kind(
                "bun",
                "/usr/local/bin/bun",
                &arguments(&["bun", "run", "dev"])
            ),
            ProcessKind::Bun
        );
        assert_eq!(
            classify_process_kind("npm", "/usr/bin/npm", &arguments(&["npm", "run", "dev"])),
            ProcessKind::Npm
        );
    }

    #[test]
    fn classifies_next_vite_and_flask_from_command_line() {
        assert_eq!(
            classify_process_kind(
                "node",
                "/usr/bin/node",
                &arguments(&["node", "/app/node_modules/.bin/next", "dev"])
            ),
            ProcessKind::NextApplication
        );
        assert_eq!(
            classify_process_kind(
                "node",
                "/usr/bin/node",
                &arguments(&["node", "/app/node_modules/vite/bin/vite.js"])
            ),
            ProcessKind::ViteApplication
        );
        assert_eq!(
            classify_process_kind(
                "python3",
                "/usr/bin/python3",
                &arguments(&["python3", "-m", "flask", "run"])
            ),
            ProcessKind::Python
        );
    }
}
