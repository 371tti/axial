#[derive(serde::Serialize, Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct KeyboardConfig {
    pub layout: String,
    pub variant: String,
    pub model: String,
    pub options: String,
    pub repeat_delay_ms: i32,
    pub repeat_rate: i32,
}

impl Default for KeyboardConfig {
    fn default() -> Self {
        Self {
            layout: "jp".into(),
            variant: String::new(),
            model: "jp106".into(),
            options: String::new(),
            repeat_delay_ms: 600,
            repeat_rate: 25,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Decorations {
    #[default]
    None,
    Client,
}
