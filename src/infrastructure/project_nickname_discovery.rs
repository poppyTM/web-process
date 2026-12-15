use std::path::Path;

use crate::core::project_nickname::{
    nickname_from_working_directory_name, parse_cargo_package_name, parse_composer_name,
    parse_git_remote_nickname, parse_go_module_name, parse_package_json_name,
    parse_pyproject_project_name, DetectedNickname,
};

fn read_manifest_nickname(
    working_directory: &Path,
    file_name: &str,
    source: &str,
) -> Option<DetectedNickname> {
    let content = std::fs::read_to_string(working_directory.join(file_name)).ok()?;
    let parsed_name = match file_name {
        "package.json" => parse_package_json_name(&content),
        "Cargo.toml" => parse_cargo_package_name(&content),
        "pyproject.toml" => parse_pyproject_project_name(&content),
        "go.mod" => parse_go_module_name(&content),
        "composer.json" => parse_composer_name(&content),
        _ => None,
    }?;
    Some(DetectedNickname {
        name: parsed_name,
        source: source.to_string(),
    })
}

pub fn detect_project_nickname(working_directory: &str) -> Option<DetectedNickname> {
    if working_directory.is_empty() {
        return None;
    }
    let directory_path = Path::new(working_directory);
    let manifest_files: [(&str, &str); 5] = [
        ("package.json", "package.json"),
        ("Cargo.toml", "Cargo.toml"),
        ("pyproject.toml", "pyproject.toml"),
        ("go.mod", "go.mod"),
        ("composer.json", "composer.json"),
    ];
    for (file_name, source) in manifest_files {
        if let Some(detected) = read_manifest_nickname(directory_path, file_name, source) {
            return Some(detected);
        }
    }
    if let Ok(git_config_content) =
        std::fs::read_to_string(directory_path.join(".git").join("config"))
    {
        if let Some(git_nickname) = parse_git_remote_nickname(&git_config_content) {
            return Some(DetectedNickname {
                name: git_nickname,
                source: "git".to_string(),
            });
        }
    }
    let home_directory = std::env::var("HOME").unwrap_or_default();
    nickname_from_working_directory_name(working_directory, &home_directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_nickname_from_real_manifest_files() {
        let unique_suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let project_directory =
            std::env::temp_dir().join(format!("portocraft-test-{unique_suffix}"));
        std::fs::create_dir_all(&project_directory).expect("create temp project dir");
        std::fs::write(
            project_directory.join("package.json"),
            r#"{"name": "@raillen/retrocraft"}"#,
        )
        .expect("write package.json");
        let detected =
            detect_project_nickname(project_directory.to_str().expect("temp path is utf8"));
        std::fs::remove_dir_all(&project_directory).ok();
        assert_eq!(
            detected.map(|detected| (detected.name, detected.source)),
            Some(("retrocraft".to_string(), "package.json".to_string()))
        );
    }

    #[test]
    fn detects_nickname_from_folder_name_without_manifest() {
        let detected = detect_project_nickname("/tmp/opencode/mega-robotz-projeto-teste");
        assert_eq!(
            detected.map(|detected| detected.name),
            Some("mega-robotz-projeto-teste".to_string())
        );
    }
}
