use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedNickname {
    pub name: String,
    pub source: String,
}

pub fn nickname_key(working_directory: &str, command_line: &str) -> String {
    if working_directory.is_empty() {
        format!("cmd:{command_line}")
    } else {
        format!("cwd:{working_directory}")
    }
}

pub fn normalize_manifest_name(raw_name: &str) -> Option<String> {
    let trimmed = raw_name.trim().trim_matches('"').trim_matches('\'');
    if trimmed.is_empty() {
        return None;
    }
    let unscoped = trimmed.rsplit('/').next().unwrap_or(trimmed);
    let cleaned = unscoped.trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_string())
    }
}

pub fn parse_package_json_name(content: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(content).ok()?;
    let raw_name = value.get("name")?.as_str()?;
    normalize_manifest_name(raw_name)
}

pub fn parse_composer_name(content: &str) -> Option<String> {
    parse_package_json_name(content)
}

fn parse_name_in_toml_section(content: &str, wanted_section: &str) -> Option<String> {
    let mut inside_wanted_section = false;
    for line in content.lines() {
        let trimmed_line = line.trim();
        if trimmed_line.starts_with('[') && trimmed_line.ends_with(']') {
            let section_name = trimmed_line
                .trim_matches(|character| character == '[' || character == ']' || character == '"');
            inside_wanted_section = section_name == wanted_section;
            continue;
        }
        if inside_wanted_section {
            if let Some((key, value)) = trimmed_line.split_once('=') {
                if key.trim() == "name" {
                    return normalize_manifest_name(value.trim());
                }
            }
        }
    }
    None
}

pub fn parse_cargo_package_name(content: &str) -> Option<String> {
    parse_name_in_toml_section(content, "package")
}

pub fn parse_pyproject_project_name(content: &str) -> Option<String> {
    parse_name_in_toml_section(content, "project")
}

pub fn parse_go_module_name(content: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed_line = line.trim();
        if let Some(module_path) = trimmed_line.strip_prefix("module ") {
            return normalize_manifest_name(module_path.trim());
        }
    }
    None
}

pub fn parse_git_remote_nickname(config_content: &str) -> Option<String> {
    for line in config_content.lines() {
        let trimmed_line = line.trim();
        if let Some(url) = trimmed_line.strip_prefix("url =") {
            let url_text = url.trim();
            let last_segment = url_text.rsplit(['/', ':']).next().unwrap_or(url_text);
            let without_suffix = last_segment.strip_suffix(".git").unwrap_or(last_segment);
            if !without_suffix.is_empty() {
                return Some(without_suffix.to_string());
            }
        }
    }
    None
}

const GENERIC_FOLDER_NAMES: &[&str] = &[
    "",
    ".",
    "home",
    "root",
    "tmp",
    "temp",
    "app",
    "dist",
    "build",
    "src",
    "target",
    "node_modules",
    "desktop",
    "documents",
    "documentos",
    "downloads",
    "projetos",
    "projects",
    "projetcs",
    "dev",
    "code",
    "codigo",
    "workspace",
    "workspaces",
];

pub fn is_generic_nickname_candidate(name: &str) -> bool {
    GENERIC_FOLDER_NAMES
        .iter()
        .any(|generic| generic.eq_ignore_ascii_case(name))
}

pub fn nickname_from_working_directory_name(
    working_directory: &str,
    home_directory: &str,
) -> Option<DetectedNickname> {
    if working_directory.is_empty() || working_directory == "/" {
        return None;
    }
    if !home_directory.is_empty() && working_directory == home_directory {
        return None;
    }
    let folder_name = Path::new(working_directory)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())?;
    if is_generic_nickname_candidate(&folder_name) {
        return None;
    }
    Some(DetectedNickname {
        name: folder_name,
        source: "folder".to_string(),
    })
}

const GENERIC_SCRIPT_NAMES: &[&str] = &[
    "main", "index", "server", "app", "run", "start", "dev", "serve", "cli",
];

pub fn nickname_from_script_name(script_file_name: &str) -> Option<DetectedNickname> {
    let stem = Path::new(script_file_name)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())?;
    if stem.is_empty()
        || GENERIC_SCRIPT_NAMES
            .iter()
            .any(|generic| generic.eq_ignore_ascii_case(&stem))
    {
        return None;
    }
    Some(DetectedNickname {
        name: stem,
        source: "script".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_manifest_names() {
        assert_eq!(
            parse_package_json_name(r#"{"name": "@voce/retrocraft", "version": "1.0.0"}"#)
                .as_deref(),
            Some("retrocraft")
        );
        assert_eq!(
            parse_cargo_package_name("[package]\nname = \"mega-robotz\"\nversion = \"0.1.0\"\n")
                .as_deref(),
            Some("mega-robotz")
        );
        assert_eq!(
            parse_pyproject_project_name("[project]\nname = \"boteco-bones\"\n").as_deref(),
            Some("boteco-bones")
        );
        assert_eq!(
            parse_go_module_name("module github.com/voce/charcraft-hub\n\ngo 1.22\n").as_deref(),
            Some("charcraft-hub")
        );
        assert_eq!(
            parse_git_remote_nickname(
                "[remote \"origin\"]\n\turl = git@github.com:voce/polycraft.git\n"
            )
            .as_deref(),
            Some("polycraft")
        );
    }

    #[test]
    fn folder_and_script_nicknames_skip_generic_names() {
        assert_eq!(
            nickname_from_working_directory_name(
                "/home/raillen/projects/retrocraft",
                "/home/raillen"
            )
            .map(|detected| detected.name),
            Some("retrocraft".to_string())
        );
        assert_eq!(
            nickname_from_working_directory_name("/home/raillen", "/home/raillen"),
            None
        );
        assert_eq!(
            nickname_from_working_directory_name("/home/raillen/projects", "/home/raillen"),
            None
        );
        assert_eq!(nickname_from_script_name("server.js"), None);
        assert_eq!(
            nickname_from_script_name("retrocraft.py").map(|detected| detected.name),
            Some("retrocraft".to_string())
        );
    }
}
