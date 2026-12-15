use std::collections::HashMap;

use serde::{Deserialize, Serialize};

const FIELD_SEPARATOR: char = '\u{1e}';

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InterfaceLanguage {
    #[default]
    #[serde(rename = "pt")]
    Portuguese,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "es")]
    Spanish,
    #[serde(rename = "ja")]
    Japanese,
}

#[derive(Clone, Debug)]
pub struct InterfaceCatalog {
    phrases: HashMap<String, String>,
    fallback: HashMap<String, String>,
}

impl InterfaceCatalog {
    pub fn for_language(language: InterfaceLanguage) -> Self {
        let fallback = parse_catalog(include_str!("../../locales/pt.ron"));
        let phrases = match language {
            InterfaceLanguage::Portuguese => fallback.clone(),
            InterfaceLanguage::English => parse_catalog(include_str!("../../locales/en.ron")),
            InterfaceLanguage::Spanish => parse_catalog(include_str!("../../locales/es.ron")),
            InterfaceLanguage::Japanese => parse_catalog(include_str!("../../locales/ja.ron")),
        };
        Self { phrases, fallback }
    }

    pub fn phrase<'a>(&'a self, key: &'a str) -> &'a str {
        self.phrases
            .get(key)
            .map(String::as_str)
            .or_else(|| self.fallback.get(key).map(String::as_str))
            .unwrap_or(key)
    }

    pub fn fill(&self, key: &str, fields: &[(&str, &str)]) -> String {
        let mut rendered = self.phrase(key).to_string();
        for (name, value) in fields {
            rendered = rendered.replace(&format!("{{{name}}}"), value);
        }
        rendered
    }

    pub fn present(&self, message: &str) -> String {
        let mut parts = message.split(FIELD_SEPARATOR);
        let Some(key) = parts.next() else {
            return message.to_string();
        };
        let fields: Vec<(String, String)> = parts
            .filter_map(|part| {
                let (name, value) = part.split_once('=')?;
                Some((name.to_string(), value.to_string()))
            })
            .collect();
        if fields.is_empty() {
            if self.phrase(key) != key && !message.contains(FIELD_SEPARATOR) {
                return self.phrase(key).to_string();
            }
            return message.to_string();
        }
        if self.phrase(key) == key {
            return message.to_string();
        }
        let references: Vec<(&str, &str)> = fields
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        self.fill(key, &references)
    }
}

pub fn coded(key: &str, fields: &[(&str, &str)]) -> String {
    let mut message = key.to_string();
    for (name, value) in fields {
        message.push(FIELD_SEPARATOR);
        message.push_str(name);
        message.push('=');
        message.push_str(&value.replace(FIELD_SEPARATOR, " "));
    }
    message
}

fn parse_catalog(source: &str) -> HashMap<String, String> {
    ron::from_str(source).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogs_share_the_same_non_empty_keys() {
        let portuguese = InterfaceCatalog::for_language(InterfaceLanguage::Portuguese);
        assert!(portuguese.phrases.len() > 40);
        for language in [
            InterfaceLanguage::Portuguese,
            InterfaceLanguage::English,
            InterfaceLanguage::Spanish,
            InterfaceLanguage::Japanese,
        ] {
            let catalog = InterfaceCatalog::for_language(language);
            assert_eq!(
                catalog
                    .phrases
                    .keys()
                    .collect::<std::collections::BTreeSet<_>>(),
                portuguese
                    .phrases
                    .keys()
                    .collect::<std::collections::BTreeSet<_>>()
            );
            for (key, value) in &catalog.phrases {
                assert!(!key.is_empty(), "{language:?} has an empty key");
                assert!(!value.is_empty(), "{language:?} {key} is empty");
            }
        }
    }

    #[test]
    fn fill_and_present_replace_named_fields() {
        let catalog = InterfaceCatalog::for_language(InterfaceLanguage::Portuguese);
        let message = coded("visible_count", &[("count", "3")]);
        assert_eq!(catalog.present(&message), "3 visíveis");
        assert_eq!(catalog.present("já traduzido"), "já traduzido");
    }
}
