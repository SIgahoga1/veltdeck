use crate::config::DeckConfig;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ButtonStat {
    pub clicks: u64,
    pub last_used_unix: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UsageStats {
    pub buttons: HashMap<String, ButtonStat>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageSuggestion {
    pub button_id: String,
    pub label: String,
    pub page_name: String,
    pub clicks: u64,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OptimizationReport {
    pub total_clicks: u64,
    pub promote_to_main: Vec<UsageSuggestion>,
    pub archive_to_folder: Vec<UsageSuggestion>,
}

pub struct UsageAnalytics {
    path: PathBuf,
    stats: Mutex<UsageStats>,
}

impl UsageAnalytics {
    pub fn load_near(config_path: &Path) -> Self {
        let path = config_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("usage_stats.json");
        let stats = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<UsageStats>(&s).ok())
            .unwrap_or_default();
        Self {
            path,
            stats: Mutex::new(stats),
        }
    }

    pub fn record_click(&self, button_id: &str) {
        let now = Utc::now().timestamp();
        let snapshot = {
            let mut guard = self.stats.lock().unwrap();
            let entry = guard.buttons.entry(button_id.to_string()).or_default();
            entry.clicks += 1;
            entry.last_used_unix = now;
            guard.clone()
        };
        if let Ok(json) = serde_json::to_string_pretty(&snapshot) {
            let _ = std::fs::write(&self.path, json);
        }
    }

    pub fn analyze(&self, cfg: &DeckConfig) -> OptimizationReport {
        let stats = self.stats.lock().unwrap().clone();
        let total_clicks: u64 = stats.buttons.values().map(|s| s.clicks).sum();
        let now = Utc::now().timestamp();
        let fourteen_days = 14 * 86400;

        let mut promote_to_main = Vec::new();
        let mut archive_to_folder = Vec::new();

        for (page_idx, page) in cfg.pages.iter().enumerate() {
            for btn in &page.buttons {
                let st = stats.buttons.get(&btn.id);
                let clicks = st.map(|s| s.clicks).unwrap_or(0);
                let last_used = st.map(|s| s.last_used_unix).unwrap_or(0);

                if page_idx > 0 && clicks >= 5 {
                    promote_to_main.push(UsageSuggestion {
                        button_id: btn.id.clone(),
                        label: btn.label.clone(),
                        page_name: page.name.clone(),
                        clicks,
                        reason: format!("Нажато {clicks} раз — удобно поднять на 1-й экран"),
                    });
                } else if page_idx == 0
                    && total_clicks >= 12
                    && (clicks == 0 || (last_used > 0 && now - last_used > fourteen_days))
                {
                    archive_to_folder.push(UsageSuggestion {
                        button_id: btn.id.clone(),
                        label: btn.label.clone(),
                        page_name: page.name.clone(),
                        clicks,
                        reason: if clicks == 0 {
                            "Ни разу не нажималась — можно убрать в папку".into()
                        } else {
                            "Не нажималась более 14 дней — можно убрать в папку".into()
                        },
                    });
                }
            }
        }

        promote_to_main.sort_by(|a, b| b.clicks.cmp(&a.clicks));
        promote_to_main.truncate(4);
        archive_to_folder.truncate(5);

        OptimizationReport {
            total_clicks,
            promote_to_main,
            archive_to_folder,
        }
    }
}
