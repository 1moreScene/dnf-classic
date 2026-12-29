//! Rust 频道测试使用与 Python 相同的隔离 MySQL 库，不接受外部存档配置。
use super::*;
use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
};

pub(crate) struct TestDatabase {
    child: Child,
    pub path: PathBuf,
}

impl TestDatabase {
    /// 让夹具持有建库、授权和清理的完整生命周期，只向 Rust 交付受限配置的路径。
    pub fn new() -> Result<Self> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let venv = root.join(if cfg!(windows) {
            ".venv/Scripts/python.exe"
        } else {
            ".venv/bin/python"
        });
        let python = std::env::var_os("DNF_TEST_PYTHON")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                if venv.is_file() {
                    venv
                } else {
                    "python3".into()
                }
            });
        let child = Command::new(python)
            .arg(root.join("tests/mysql_database.py"))
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("启动 MySQL 测试夹具")?;
        let mut fixture = Self {
            child,
            path: PathBuf::new(),
        };
        let mut line = String::new();
        BufReader::new(fixture.child.stdout.take().unwrap()).read_line(&mut line)?;
        fixture.path = line.trim_end().into();
        ensure!(
            fixture.path.is_file(),
            "未取得隔离 MySQL 配置，请检查项目 3308 实例"
        );
        Ok(fixture)
    }

    /// 按正式外键顺序创建指定编号的角色，测试自己决定需要哪些进度行。
    pub fn connect(&self, ids: &[i64]) -> Result<Connection> {
        let db = Connection::mysql(&self.path)?;
        if !ids.is_empty() {
            db.execute(
                "INSERT INTO accounts(account_id,account_name,password) VALUES(1,'test','')",
                [],
            )?;
            for (slot, id) in ids.iter().enumerate() {
                db.execute(
                    "INSERT INTO characters(character_id,account_id,slot_index,name,job) VALUES(?1,1,?2,?3,0)",
                    params![id, slot, format!("角色{id}")],
                )?;
            }
        }
        Ok(db)
    }
}

impl Drop for TestDatabase {
    /// 先关闭管道，再等 Python 完成撤权和删库，失败时不能让测试误报通过。
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let status = self.child.wait();
        if !std::thread::panicking() {
            assert!(status.is_ok_and(|v| v.success()), "MySQL 夹具未正常结束");
        }
    }
}
