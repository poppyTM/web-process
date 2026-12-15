use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::core::interface_catalog::InterfaceLanguage;
use crate::core::visible_columns::{default_visible_columns, ColumnKind};

pub const MINIMUM_REFRESH_INTERVAL_SECONDS: u64 = 1;
pub const MAXIMUM_REFRESH_INTERVAL_SECONDS: u64 = 30;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustomProcessNickname {
    pub key: String,
    pub nickname: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppConfiguration {
    pub visible_columns: Vec<ColumnKind>,
    pub show_only_web_processes: bool,
    pub show_stopped_processes: bool,
    pub show_processes_without_ports: bool,
    pub refresh_interval_seconds: u64,
    pub sort_column: ColumnKind,
    pub sort_is_ascending: bool,
    #[serde(default)]
    pub custom_process_nicknames: Vec<CustomProcessNickname>,
    #[serde(default)]
    pub language: InterfaceLanguage,
}

impl Default for AppConfiguration {
    fn default() -> Self {
        Self {
            visible_columns: default_visible_columns(),
            show_only_web_processes: false,
            show_stopped_processes: true,
            show_processes_without_ports: false,
            refresh_interval_seconds: 2,
            sort_column: ColumnKind::LocalPort,
            sort_is_ascending: true,
            custom_process_nicknames: Vec::new(),
            language: InterfaceLanguage::Portuguese,
        }
    }
}

#[derive(Debug)]
pub enum ConfigurationSaveError {
    CreateDirectory { path: String, detail: String },
    Serialize { detail: String },
    Write { path: String, detail: String },
}

impl AppConfiguration {
    pub fn sanitize(&mut self) {
        if self.visible_columns.is_empty() {
            self.visible_columns = default_visible_columns();
        }
        let mut ordered_visible_columns: Vec<ColumnKind> = ColumnKind::all_columns()
            .into_iter()
            .filter(|column| self.visible_columns.contains(column))
            .collect();
        if ordered_visible_columns.is_empty() {
            ordered_visible_columns = default_visible_columns();
        }
        self.visible_columns = ordered_visible_columns;
        self.refresh_interval_seconds = self.refresh_interval_seconds.clamp(
            MINIMUM_REFRESH_INTERVAL_SECONDS,
            MAXIMUM_REFRESH_INTERVAL_SECONDS,
        );
    }

    pub fn set_column_visible(&mut self, column: ColumnKind, is_visible: bool) {
        if is_visible {
            if !self.visible_columns.contains(&column) {
                self.visible_columns.push(column);
            }
        } else if self.visible_columns.len() > 1 {
            self.visible_columns.retain(|existing| *existing != column);
        }
        self.sanitize();
    }
}

pub fn configuration_directory() -> PathBuf {
    if let Some(xdg_config_home) = std::env::var_os("XDG_CONFIG_HOME") {
        if !xdg_config_home.is_empty() {
            return PathBuf::from(xdg_config_home).join("portocraft");
        }
    }
    if let Some(home_directory) = std::env::var_os("HOME") {
        if !home_directory.is_empty() {
            return PathBuf::from(home_directory)
                .join(".config")
                .join("portocraft");
        }
    }
    PathBuf::from(".portocraft")
}

pub fn cache_directory() -> PathBuf {
    if let Some(xdg_cache_home) = std::env::var_os("XDG_CACHE_HOME") {
        if !xdg_cache_home.is_empty() {
            return PathBuf::from(xdg_cache_home).join("portocraft");
        }
    }
    if let Some(home_directory) = std::env::var_os("HOME") {
        if !home_directory.is_empty() {
            return PathBuf::from(home_directory)
                .join(".cache")
                .join("portocraft");
        }
    }
    PathBuf::from(".portocraft/cache")
}

pub fn configuration_file_path() -> PathBuf {
    configuration_directory().join("config.ron")
}

pub fn load_configuration() -> AppConfiguration {
    let ron_path = configuration_file_path();
    let json_path = configuration_directory().join("config.json");
    load_configuration_from_paths(&ron_path, &json_path)
}

fn load_configuration_from_paths(ron_path: &Path, json_path: &Path) -> AppConfiguration {
    if ron_path.is_file() {
        let Ok(content) = std::fs::read_to_string(ron_path) else {
            return AppConfiguration::default();
        };
        return match ron::from_str::<AppConfiguration>(&content) {
            Ok(mut configuration) => {
                configuration.sanitize();
                configuration
            }
            Err(_) => AppConfiguration::default(),
        };
    }
    let Ok(content) = std::fs::read_to_string(json_path) else {
        return AppConfiguration::default();
    };
    match serde_json::from_str::<AppConfiguration>(&content) {
        Ok(mut configuration) => {
            configuration.sanitize();
            let _ = save_configuration_to(ron_path, &configuration);
            configuration
        }
        Err(_) => AppConfiguration::default(),
    }
}

pub fn save_configuration(configuration: &AppConfiguration) -> Result<(), ConfigurationSaveError> {
    let directory = configuration_directory();
    std::fs::create_dir_all(&directory).map_err(|error| {
        ConfigurationSaveError::CreateDirectory {
            path: directory.display().to_string(),
            detail: error.to_string(),
        }
    })?;
    save_configuration_to(&configuration_file_path(), configuration)
}

fn save_configuration_to(
    path: &Path,
    configuration: &AppConfiguration,
) -> Result<(), ConfigurationSaveError> {
    let content = ron::ser::to_string_pretty(configuration, ron::ser::PrettyConfig::default())
        .map_err(|error| ConfigurationSaveError::Serialize {
            detail: error.to_string(),
        })?;
    std::fs::write(path, content).map_err(|error| ConfigurationSaveError::Write {
        path: path.display().to_string(),
        detail: error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_clamps_refresh_interval_and_restores_columns() {
        let mut configuration = AppConfiguration {
            visible_columns: Vec::new(),
            refresh_interval_seconds: 999,
            ..AppConfiguration::default()
        };
        configuration.sanitize();
        assert_eq!(configuration.refresh_interval_seconds, 30);
        assert!(!configuration.visible_columns.is_empty());
    }

    #[test]
    fn hiding_all_columns_keeps_at_least_one() {
        let mut configuration = AppConfiguration::default();
        for column in ColumnKind::all_columns() {
            configuration.set_column_visible(column, false);
        }
        assert_eq!(configuration.visible_columns.len(), 1);
    }

    #[test]
    fn missing_language_stays_portuguese_and_json_migrates_to_ron() {
        let mut configuration = AppConfiguration {
            language: InterfaceLanguage::Japanese,
            ..AppConfiguration::default()
        };
        let directory =
            std::env::temp_dir().join(format!("portocraft-config-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("temp config dir");
        let json_path = directory.join("config.json");
        let ron_path = directory.join("config.ron");
        let legacy = r#"{
            "visible_columns": ["Process"],
            "show_only_web_processes": true,
            "show_stopped_processes": true,
            "show_processes_without_ports": false,
            "refresh_interval_seconds": 2,
            "sort_column": "LocalPort",
            "sort_is_ascending": true,
            "custom_process_nicknames": []
        }"#;
        std::fs::write(&json_path, legacy).expect("write legacy json");
        let loaded = load_configuration_from_paths(&ron_path, &json_path);
        assert_eq!(loaded.language, InterfaceLanguage::Portuguese);
        assert!(loaded.show_only_web_processes);
        assert!(ron_path.is_file());
        configuration.show_only_web_processes = false;
        save_configuration_to(&ron_path, &configuration).expect("save ron");
        let reloaded = load_configuration_from_paths(&ron_path, &json_path);
        assert_eq!(reloaded.language, InterfaceLanguage::Japanese);
        let _ = std::fs::remove_dir_all(&directory);
    }
}
