use arcpi_contract::{AppError, AppErrorCode, AppResult, SessionId, SpaceId};
use rusqlite::{params, OptionalExtension};

use crate::models::{LayoutStateRecord, ThemeMode};
use crate::services::{db_err, now_unix_ms, AppCore, MAX_SPLIT_PANES};

const THEME_SETTING_KEY: &str = "theme";

impl AppCore {
    pub fn get_layout(&self) -> AppResult<LayoutStateRecord> {
        let row = self
            .conn
            .query_row(
                "SELECT active_space_id, sidebar_collapsed, panes_json, split_ratios_json, maximized_pane_id, updated_at
                 FROM layout_state
                 WHERE id = 'main'",
                [],
                |row| {
                    let active_space: Option<String> = row.get(0)?;
                    let collapsed: i64 = row.get(1)?;
                    let panes_json: String = row.get(2)?;
                    let ratios_json: String = row.get(3)?;
                    let max_pane: Option<String> = row.get(4)?;
                    let updated_at: i64 = row.get(5)?;
                    let panes: Vec<SessionId> = serde_json::from_str(&panes_json).unwrap_or_default();
                    let split_ratios: Vec<f32> =
                        serde_json::from_str(&ratios_json).unwrap_or_default();
                    Ok(LayoutStateRecord {
                        active_space_id: active_space.map(SpaceId::from_raw),
                        sidebar_collapsed: collapsed != 0,
                        panes,
                        split_ratios,
                        maximized_pane_id: max_pane.map(SessionId::from_raw),
                        updated_at,
                    })
                },
            )
            .optional()
            .map_err(|e| db_err("读取 layout_state 失败", e))?;

        Ok(row.unwrap_or_default())
    }

    pub fn save_layout(&mut self, layout: &LayoutStateRecord) -> AppResult<()> {
        if layout.panes.len() > MAX_SPLIT_PANES {
            return Err(AppError::new(
                AppErrorCode::SplitLimitExceeded,
                format!("最多支持 {MAX_SPLIT_PANES} 栏并排"),
            ));
        }

        let panes_json =
            serde_json::to_string(&layout.panes).map_err(|e| db_err("序列化 panes 失败", e))?;
        let ratios_json = serde_json::to_string(&layout.split_ratios)
            .map_err(|e| db_err("序列化 split_ratios 失败", e))?;

        self.conn
            .execute(
                "INSERT INTO layout_state (id, active_space_id, sidebar_collapsed, panes_json, split_ratios_json, maximized_pane_id, updated_at)
                 VALUES ('main', ?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(id) DO UPDATE SET
                     active_space_id = excluded.active_space_id,
                     sidebar_collapsed = excluded.sidebar_collapsed,
                     panes_json = excluded.panes_json,
                     split_ratios_json = excluded.split_ratios_json,
                     maximized_pane_id = excluded.maximized_pane_id,
                     updated_at = excluded.updated_at",
                params![
                    layout.active_space_id.as_ref().map(SpaceId::as_str),
                    i64::from(layout.sidebar_collapsed),
                    panes_json,
                    ratios_json,
                    layout.maximized_pane_id.as_ref().map(SessionId::as_str),
                    now_unix_ms(),
                ],
            )
            .map_err(|e| db_err("保存 layout_state 失败", e))?;
        Ok(())
    }

    pub fn get_theme(&self) -> AppResult<ThemeMode> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value_json FROM app_settings WHERE key = ?1",
                params![THEME_SETTING_KEY],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| db_err("读取主题设置失败", e))?;

        match raw {
            Some(json) => Ok(serde_json::from_str::<ThemeMode>(&json).unwrap_or(ThemeMode::Dark)),
            None => Ok(ThemeMode::Dark),
        }
    }

    pub fn set_theme(&mut self, theme: ThemeMode) -> AppResult<()> {
        let json = serde_json::to_string(&theme).map_err(|e| db_err("序列化主题设置失败", e))?;
        self.conn
            .execute(
                "INSERT INTO app_settings (key, value_json, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET
                     value_json = excluded.value_json,
                     updated_at = excluded.updated_at",
                params![THEME_SETTING_KEY, json, now_unix_ms()],
            )
            .map_err(|e| db_err("保存主题设置失败", e))?;
        Ok(())
    }

    /// 读取任意 UI 设置项 JSON（`app_settings` 键值表，供设置/布局偏好持久化）。
    pub fn get_setting(&self, key: &str) -> AppResult<Option<String>> {
        self.conn
            .query_row(
                "SELECT value_json FROM app_settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| db_err("读取设置项失败", e))
    }

    /// 写入任意 UI 设置项 JSON（覆盖更新）。
    pub fn set_setting(&mut self, key: &str, value_json: &str) -> AppResult<()> {
        self.conn
            .execute(
                "INSERT INTO app_settings (key, value_json, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET
                     value_json = excluded.value_json,
                     updated_at = excluded.updated_at",
                params![key, value_json, now_unix_ms()],
            )
            .map_err(|e| db_err("保存设置项失败", e))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ac_07_02_layout_rejects_more_than_4_panes() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let five = (0..5)
            .map(|i| SessionId::from_raw(format!("s-{i}")))
            .collect();
        let err = core
            .save_layout(&LayoutStateRecord {
                panes: five,
                ..Default::default()
            })
            .expect_err("5 panes must fail");
        assert_eq!(err.code, AppErrorCode::SplitLimitExceeded);
        assert!(core.get_layout().expect("get layout").panes.is_empty());

        let four: Vec<SessionId> = (0..4)
            .map(|i| SessionId::from_raw(format!("s-{i}")))
            .collect();
        core.save_layout(&LayoutStateRecord {
            panes: four.clone(),
            split_ratios: vec![0.25, 0.25, 0.25, 0.25],
            sidebar_collapsed: true,
            ..Default::default()
        })
        .expect("4 panes succeed");

        let saved = core.get_layout().expect("re-read layout");
        assert_eq!(saved.panes, four);
        assert!(saved.sidebar_collapsed);
    }

    #[test]
    fn ac_08_03_theme_setting_persists() {
        let mut core = AppCore::open_in_memory().expect("open core");
        assert_eq!(core.get_theme().expect("default"), ThemeMode::Dark);
        core.set_theme(ThemeMode::Light).expect("set light");
        assert_eq!(core.get_theme().expect("re-read"), ThemeMode::Light);
    }

    #[test]
    fn theme_extended_palettes_persist_and_serialize() {
        let mut core = AppCore::open_in_memory().expect("open core");
        for (mode, raw) in [
            (ThemeMode::Jade, "jade"),
            (ThemeMode::Paper, "paper"),
            (ThemeMode::Mist, "mist"),
        ] {
            core.set_theme(mode).expect("set theme");
            assert_eq!(core.get_theme().expect("re-read"), mode);
            assert_eq!(mode.as_str(), raw);
            let json = serde_json::to_string(&mode).expect("serialize");
            assert_eq!(json, format!("\"{raw}\""));
        }
    }

    #[test]
    fn ac_08_03_theme_gray_setting_persists() {
        let mut core = AppCore::open_in_memory().expect("open core");
        core.set_theme(ThemeMode::Gray).expect("set gray");
        assert_eq!(core.get_theme().expect("re-read"), ThemeMode::Gray);
        assert_eq!(ThemeMode::Gray.as_str(), "gray");
    }

    #[test]
    fn generic_setting_kv_roundtrips_and_overwrites() {
        let mut core = AppCore::open_in_memory().expect("open core");
        assert!(core.get_setting("ui_state").expect("missing").is_none());
        core.set_setting("ui_state", r#"{"a":1}"#).expect("set 1");
        assert_eq!(
            core.get_setting("ui_state").expect("get 1").as_deref(),
            Some(r#"{"a":1}"#)
        );
        core.set_setting("ui_state", r#"{"a":2}"#).expect("set 2");
        assert_eq!(
            core.get_setting("ui_state").expect("get 2").as_deref(),
            Some(r#"{"a":2}"#)
        );
        // 主题键与通用键互不干扰
        core.set_theme(ThemeMode::Light).expect("theme");
        assert_eq!(
            core.get_setting("ui_state")
                .expect("get ui_state")
                .as_deref(),
            Some(r#"{"a":2}"#)
        );
    }
}
