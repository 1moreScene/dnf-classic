//! 服务端固定 SQL 的 MySQL 参数与冲突处理。只编译代码中的语句，不解析用户数据。
use super::*;
use regex::{Captures, Regex};
use std::sync::{Arc, LazyLock};

#[derive(Clone)]
pub(super) struct Plan {
    pub sql: Arc<String>,
    indexes: Arc<[usize]>,
    pub duplicate_ok: bool,
    pub upsert: bool,
}

static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\?([0-9]+)").unwrap());
static CONFLICT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s+ON CONFLICT\([a-z_,]+\)\s+DO UPDATE SET ").unwrap());
static EXCLUDED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bexcluded\.([a-z_]+)").unwrap());
static SCALAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(min|max)\(([^(),]+),").unwrap());
static KEYS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bkeys\b").unwrap());

impl Plan {
    /// 同一编号允许重复和乱序引用，例如原实例复查和条件扣款。
    pub fn compile(source: &str) -> Result<Self> {
        let mut sql=source.trim()
            .replace("unixepoch(seceded_at,'unixepoch','+1 month')",
                "UNIX_TIMESTAMP(DATE_ADD(DATE_ADD(FROM_UNIXTIME(seceded_at), INTERVAL (1-DAYOFMONTH(FROM_UNIXTIME(seceded_at))) DAY), INTERVAL 1 MONTH)) + (DAYOFMONTH(FROM_UNIXTIME(seceded_at))-1)*86400")
            .replace("unixepoch()","UNIX_TIMESTAMP()")
            .replace("last_insert_rowid()","LAST_INSERT_ID()")
            .replace("temp.gm_upgrade","gm_upgrade")
            .replace("INSERT OR REPLACE","REPLACE");
        let mut duplicate_ok = sql.starts_with("INSERT OR IGNORE ");
        if duplicate_ok {
            sql = sql.replacen("INSERT OR IGNORE ", "INSERT ", 1);
        }
        if sql.ends_with("DO NOTHING") {
            sql.truncate(sql.find("ON CONFLICT").context("缺少冲突目标")?);
            duplicate_ok = true;
        }
        let upsert = CONFLICT.is_match(&sql);
        if upsert {
            sql = CONFLICT
                .replace(&sql, " ON DUPLICATE KEY UPDATE ")
                .into_owned();
            ensure!(
                !sql.split_once(" ON DUPLICATE KEY UPDATE ")
                    .unwrap()
                    .1
                    .contains("WHERE"),
                "条件更新需要显式处理写入结果"
            );
            sql = EXCLUDED.replace_all(&sql, "VALUES($1)").into_owned();
        }
        sql = SCALAR
            .replace_all(&sql, |m: &Captures<'_>| {
                let name = if m[1].eq_ignore_ascii_case("min") {
                    "LEAST"
                } else {
                    "GREATEST"
                };
                format!("{name}({},", &m[2])
            })
            .into_owned();
        sql = KEYS.replace_all(&sql, "\x60keys\x60").into_owned();
        let mut indexes = Vec::new();
        sql = NUMBER
            .replace_all(&sql, |m: &Captures<'_>| {
                indexes.push(m[1].parse::<usize>().unwrap() - 1);
                "?"
            })
            .into_owned();
        ensure!(
            !sql.contains("RETURNING ") && !sql.contains("ON CONFLICT"),
            "未转换的 SQL"
        );
        Ok(Self {
            sql: Arc::new(sql),
            indexes: indexes.into(),
            duplicate_ok,
            upsert,
        })
    }

    /// 保留文本、数值和 BLOB 原值，只改变传给二进制协议的顺序。
    pub fn args(&self, values: Vec<Value>) -> Result<mysql::Params> {
        let mut args = Vec::with_capacity(self.indexes.len());
        for &n in self.indexes.iter() {
            args.push(match values.get(n).context("缺少 SQL 参数")? {
                Value::Null => mysql::Value::NULL,
                Value::Integer(v) => (*v).into(),
                Value::Real(v) => (*v).into(),
                Value::Blob(v) => v.clone().into(),
                Value::Text(v) => v.as_bytes().into(),
            });
        }
        Ok(mysql::Params::from(args))
    }
}

#[cfg(test)]
#[path = "dialect_test.rs"]
mod tests;
