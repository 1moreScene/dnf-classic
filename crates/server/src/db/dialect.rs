//! 服务端固定 SQL 的 MySQL 参数与冲突处理。只编译代码中的语句，不解析用户数据。
use super::*;
use regex::{Captures, Regex};
use std::sync::{Arc, LazyLock};

#[derive(Clone)]
pub(super) struct Plan {
    pub sql: Arc<String>,
    indexes: Arc<[usize]>,
    pub upsert: bool,
}

static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\?([0-9]+)").unwrap());

impl Plan {
    /// 同一编号允许重复和乱序引用，例如原实例复查和条件扣款。
    pub fn compile(source: &str) -> Result<Self> {
        let source = source.trim();
        // MySQL 更新已有行时 affected_rows 可能为 2，上层按一次登记或更新计数。
        let upsert = source.contains("ON DUPLICATE KEY UPDATE ");
        let mut indexes = Vec::new();
        let sql = NUMBER
            .replace_all(source, |m: &Captures<'_>| {
                indexes.push(m[1].parse::<usize>().unwrap() - 1);
                "?"
            })
            .into_owned();
        Ok(Self {
            sql: Arc::new(sql),
            indexes: indexes.into(),
            upsert,
        })
    }

    /// 保留文本、数值和 BLOB 原值，只改变传给二进制协议的顺序。
    pub fn args(&self, values: Vec<Value>) -> Result<mysql::Params> {
        let mut args = Vec::with_capacity(self.indexes.len());
        for &n in self.indexes.iter() {
            args.push(match values.get(n).context("缺少 SQL 参数")? {
                // 余额和进度使用有符号 BIGINT，避免 SQL 减法因混入 UNSIGNED 而下溢。
                Value::UInt(v) => Value::Int(i64::try_from(*v)?),
                Value::Float(v) => Value::Double(f64::from(*v)),
                value => value.clone(),
            });
        }
        Ok(mysql::Params::from(args))
    }
}

#[cfg(test)]
#[path = "dialect_test.rs"]
mod tests;
