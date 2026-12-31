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
fn mysql_prepare() -> Result<()> {
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[])?;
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
