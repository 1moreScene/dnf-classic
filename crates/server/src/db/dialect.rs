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
mod tests {
    use super::*;
    /// 检查重复占位符、两参数极值及聚合函数不会相互干扰。
    #[test]
    fn bindings() -> Result<()> {
        let p = Plan::compile("SELECT MAX(level),min(?2,?1),?2 FROM characters")?;
        assert_eq!(
            p.sql.as_str(),
            "SELECT MAX(level),LEAST(?,?),? FROM characters"
        );
        assert_eq!(&*p.indexes, &[1, 0, 1]);
        Ok(())
    }

    /// 遍历业务模块的静态语句，动态片段由对应的协议回归覆盖。
    fn collect(
        root: &Path,
        re: &Regex,
        queries: &mut std::collections::BTreeSet<String>,
    ) -> Result<()> {
        for item in std::fs::read_dir(root)? {
            let path = item?.path();
            if path.is_dir() {
                if !path.ends_with("db") {
                    collect(&path, re, queries)?;
                }
            } else if path.extension().is_some_and(|v| v == "rs")
                && !matches!(
                    path.file_name().and_then(|v| v.to_str()),
                    Some("tests.rs" | "loot_tests.rs" | "audit.rs" | "db.rs")
                )
            {
                let s = std::fs::read_to_string(path)?;
                for cap in re.captures_iter(&s) {
                    let sql = cap[1].trim();
                    if sql.contains('?')
                        && !sql.contains('{')
                        && !sql.contains("pragma_")
                        && !sql.contains("sqlite_sequence")
                    {
                        queries.insert(sql.to_owned());
                    }
                }
            }
        }
        Ok(())
    }

    /// 只让 MySQL 解析语句，不插入业务数据；使用 Python 夹具创建的隔离库。
    #[test]
    #[ignore = "需要 DNF_MYSQL_TEST_CONFIG 指向独立的 MySQL 回归库"]
    fn mysql_prepare() -> Result<()> {
        let path = std::env::var("DNF_MYSQL_TEST_CONFIG")?;
        let db = Connection::mysql(Path::new(&path))?;
        let Backend::Server(s) = &db.backend else {
            unreachable!()
        };
        let mut queries = std::collections::BTreeSet::new();
        collect(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &Regex::new(r#""\s*((?:SELECT|DELETE|INSERT|UPDATE|WITH)\s[^"]+)""#)?,
            &mut queries,
        )?;
        let mut errors = Vec::new();
        for sql in &queries {
            let p = Plan::compile(sql)?;
            if let Err(err) = s.run(false, |c| c.prep(p.sql.as_str())) {
                errors.push(format!("{} {err}", p.sql));
            }
        }
        println!("检查 {} 条 MySQL 语句", queries.len());
        ensure!(errors.is_empty(), "{}", errors.join("\n"));
        Ok(())
    }
}
