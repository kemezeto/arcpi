//! 远程访问持久化：主机静态身份与已配对设备（V002__remote.sql，ADR-019）。

use arcpi_contract::{AppError, AppErrorCode, AppResult};
use rusqlite::{params, OptionalExtension};

use crate::models::{PairedDeviceRecord, RemoteIdentityRecord};
use crate::services::{db_err, now_unix_ms, AppCore};

impl AppCore {
    /// 读取主机远程访问静态身份（尚未初始化时返回 `None`）。
    pub fn load_remote_identity(&self) -> AppResult<Option<RemoteIdentityRecord>> {
        self.conn
            .query_row(
                "SELECT public_key, private_key, created_at, updated_at
                 FROM remote_identity
                 WHERE id = 1",
                [],
                |row| {
                    Ok(RemoteIdentityRecord {
                        public_key: row.get(0)?,
                        private_key: row.get(1)?,
                        created_at: row.get(2)?,
                        updated_at: row.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(|err| db_err("读取远程访问主机身份失败", err))
    }

    /// 保存或覆盖主机远程访问静态身份（单行表 `id = 1`）。
    pub fn save_remote_identity(
        &mut self,
        public_key: &str,
        private_key: &str,
    ) -> AppResult<RemoteIdentityRecord> {
        let public_key = public_key.trim();
        let private_key = private_key.trim();
        if public_key.is_empty() || private_key.is_empty() {
            return Err(AppError::new(
                AppErrorCode::InputEmpty,
                "远程访问主机密钥不能为空",
            ));
        }
        let now = now_unix_ms();
        self.conn
            .execute(
                "INSERT INTO remote_identity (id, public_key, private_key, created_at, updated_at)
                 VALUES (1, ?1, ?2, ?3, ?3)
                 ON CONFLICT(id) DO UPDATE SET
                     public_key = excluded.public_key,
                     private_key = excluded.private_key,
                     updated_at = excluded.updated_at",
                params![public_key, private_key, now],
            )
            .map_err(|err| db_err("保存远程访问主机身份失败", err))?;
        self.load_remote_identity()?.ok_or_else(|| {
            AppError::new(
                AppErrorCode::DbWriteFailed,
                "读取已保存的远程访问主机身份失败",
            )
        })
    }

    /// 按添加时间列出已配对设备。
    pub fn list_paired_devices(&self) -> AppResult<Vec<PairedDeviceRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, public_key, added_at
                 FROM paired_devices
                 ORDER BY added_at ASC, id ASC",
            )
            .map_err(|err| db_err("准备查询已配对设备失败", err))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(PairedDeviceRecord {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    public_key: row.get(2)?,
                    added_at: row.get(3)?,
                })
            })
            .map_err(|err| db_err("执行查询已配对设备失败", err))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| db_err("映射已配对设备失败", err))
    }

    /// 用完整设备列表替换已配对设备表（单事务，供远程服务设备变更后同步落盘）。
    pub fn replace_paired_devices(&mut self, devices: &[PairedDeviceRecord]) -> AppResult<()> {
        let tx = self
            .conn
            .transaction()
            .map_err(|err| db_err("开启已配对设备同步事务失败", err))?;
        tx.execute("DELETE FROM paired_devices", [])
            .map_err(|err| db_err("清空已配对设备失败", err))?;
        for device in devices {
            let id = device.id.trim();
            let name = device.name.trim();
            let public_key = device.public_key.trim();
            if id.is_empty() || name.is_empty() || public_key.is_empty() {
                return Err(AppError::new(
                    AppErrorCode::InputEmpty,
                    "已配对设备字段不能为空",
                ));
            }
            tx.execute(
                "INSERT INTO paired_devices (id, name, public_key, added_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, name, public_key, device.added_at],
            )
            .map_err(|err| db_err("写入已配对设备失败", err))?;
        }
        tx.commit()
            .map_err(|err| db_err("提交已配对设备同步事务失败", err))?;
        Ok(())
    }

    /// 按设备 ID 删除已配对设备；不存在时返回 `false`。
    pub fn delete_paired_device(&mut self, id: &str) -> AppResult<bool> {
        let changed = self
            .conn
            .execute("DELETE FROM paired_devices WHERE id = ?1", params![id])
            .map_err(|err| db_err("删除已配对设备失败", err))?;
        Ok(changed > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ac_remote_identity_persists_and_overwrites() {
        let mut core = AppCore::open_in_memory().expect("open core");
        let migration_count: i64 = core
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM schema_migrations WHERE version = 'V002__remote'",
                [],
                |row| row.get(0),
            )
            .expect("query migrations");
        assert_eq!(migration_count, 1);
        assert!(core.load_remote_identity().expect("load empty").is_none());

        let saved = core
            .save_remote_identity("public-1", "private-1")
            .expect("save identity");
        assert_eq!(saved.public_key, "public-1");
        assert_eq!(saved.private_key, "private-1");
        let loaded = core
            .load_remote_identity()
            .expect("load identity")
            .expect("identity exists");
        assert_eq!(loaded.public_key, "public-1");
        assert_eq!(loaded.private_key, "private-1");
        assert_eq!(loaded.created_at, saved.created_at);

        let overwritten = core
            .save_remote_identity("public-2", "private-2")
            .expect("overwrite identity");
        assert_eq!(overwritten.public_key, "public-2");
        assert_eq!(overwritten.private_key, "private-2");
        assert_eq!(overwritten.created_at, saved.created_at);
        assert!(core.save_remote_identity(" ", "private").is_err());
        assert!(core.save_remote_identity("public", "").is_err());
    }

    #[test]
    fn ac_paired_devices_replace_list_and_delete() {
        let mut core = AppCore::open_in_memory().expect("open core");
        assert!(core.list_paired_devices().expect("empty list").is_empty());

        let first = PairedDeviceRecord {
            id: "dev-1".to_owned(),
            name: "Pixel 9".to_owned(),
            public_key: "pk-1".to_owned(),
            added_at: 100,
        };
        let second = PairedDeviceRecord {
            id: "dev-2".to_owned(),
            name: "Tablet".to_owned(),
            public_key: "pk-2".to_owned(),
            added_at: 200,
        };
        core.replace_paired_devices(&[first.clone(), second.clone()])
            .expect("replace devices");
        let listed = core.list_paired_devices().expect("list devices");
        assert_eq!(listed, vec![first.clone(), second.clone()]);

        core.replace_paired_devices(std::slice::from_ref(&second))
            .expect("replace with one device");
        let listed = core.list_paired_devices().expect("list devices");
        assert_eq!(listed, vec![second.clone()]);

        assert!(core.delete_paired_device("dev-2").expect("delete"));
        assert!(!core.delete_paired_device("dev-2").expect("delete missing"));
        assert!(core
            .list_paired_devices()
            .expect("list after delete")
            .is_empty());

        let invalid = PairedDeviceRecord {
            id: " ".to_owned(),
            name: "Bad".to_owned(),
            public_key: "pk".to_owned(),
            added_at: 1,
        };
        assert!(core.replace_paired_devices(&[first, invalid]).is_err());
        assert!(core
            .list_paired_devices()
            .expect("list after rollback")
            .is_empty());
    }
}
