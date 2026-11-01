use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppSettings {
    pub language: String,
    pub minimize_to_tray: bool,
    pub confirm_risky_operations: bool,
    pub auto_restore_point: bool,
    pub log_retention_days: u32,
    pub animations: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: "en".to_owned(),
            minimize_to_tray: false,
            confirm_risky_operations: true,
            auto_restore_point: true,
            log_retention_days: 14,
            animations: true,
        }
    }
}

pub fn storage_dir() -> Result<PathBuf, String> {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .map(|path| path.join("AppData").join("Local"))
        })
        .ok_or("LOCALAPPDATA yolu bulunamadı")?;
    Ok(local
        .join("Barracuda Systems")
        .join("Windows Maintenance Toolkit"))
}

pub fn logs_dir() -> Result<PathBuf, String> {
    Ok(storage_dir()?.join("Logs"))
}

impl AppSettings {
    pub fn load() -> Self {
        storage_dir()
            .ok()
            .and_then(|dir| fs::read_to_string(dir.join("settings.json")).ok())
            .and_then(|content| serde_json::from_str(&content).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = storage_dir()?;
        fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        let content = serde_json::to_string_pretty(self).map_err(|error| error.to_string())?;
        fs::write(dir.join("settings.json"), content).map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::AppSettings;

    #[test]
    fn reads_existing_csharp_settings_format() {
        let original = r#"{"Language":"tr","MinimizeToTray":true,"ConfirmRiskyOperations":true,"AutoRestorePoint":false,"LogRetentionDays":30,"Animations":true}"#;
        let parsed: AppSettings = serde_json::from_str(original).unwrap();
        assert_eq!(parsed.language, "tr");
        assert!(parsed.minimize_to_tray);
        assert!(!parsed.auto_restore_point);
        assert_eq!(parsed.log_retention_days, 30);
    }
}
