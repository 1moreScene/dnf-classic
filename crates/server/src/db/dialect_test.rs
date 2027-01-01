use super::*;
/// 检查重复占位符、两参数极值及聚合函数不会相互干扰。
#[test]
fn bindings() -> Result<()> {
    let p = Plan::compile("SELECT MAX(level),LEAST(?2,?1),?2 FROM characters")?;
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
                // 批量夹具用分号分隔多条固定语句，二进制 PREPARE 每次只接受一条。
                for sql in cap[1].split(';').map(str::trim) {
                    if !sql.is_empty() && !sql.contains('{') {
                        queries.insert(sql.to_owned());
                    }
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
    // collect 遍历所有源码，包括发布版不链接的 chat_gm.rs。只在本测试连接补足所需的临时表。
    db.execute_batch(GM_UPGRADE_TABLE)?;
    let s = &db.server;
    let mut queries = std::collections::BTreeSet::new();
    collect(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &Regex::new(r#"(?i)"\s*((?:SELECT|DELETE|INSERT|REPLACE|UPDATE|WITH)\s[^"]+)""#)?,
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

/// MySQL 二进制参数保留空值、负数、原始字节和重复编号，拒绝越过有符号范围的输入。
#[test]
fn mysql_arguments() -> Result<()> {
    let plan = Plan::compile("SELECT ?2,?1,?3,?4,?5,?6,?2")?;
    let blob = vec![0, 255, 0];
    let args = plan.args(params![None::<u32>, blob, true, 7u64, -9i16, 1.5f32])?;
    assert_eq!(
        args,
        mysql::Params::Positional(vec![
            Value::Bytes(blob.clone()),
            Value::NULL,
            Value::Int(1),
            Value::Int(7),
            Value::Int(-9),
            Value::Double(1.5),
            Value::Bytes(blob),
        ])
    );
    assert!(Plan::compile("SELECT ?1")?.args([u64::MAX].bind()).is_err());
    Ok(())
}

/// 可重复登记只允许吞掉重复键，外键、范围和字段约束失败仍须回滚。
#[test]
fn mysql_duplicate_only() -> Result<()> {
    let fixture = crate::db::TestDatabase::new()?;
    let db = fixture.connect(&[7])?;
    let tx = db.unchecked_transaction()?;
    let insert = "INSERT INTO account_currency(account_id,cera) VALUES(?1,?2)";
    assert_eq!(tx.insert_if_absent(insert, [1, 72])?, 1);
    assert_eq!(tx.insert_if_absent(insert, [1, 30])?, 0);
    // SQL 文本完全相同的严格写入必须报错，缓存不能让前一条语句的重复键策略泄漏。
    assert!(tx.execute(insert, [1, 45]).is_err());
    assert_eq!(tx.insert_if_absent(insert, [1, 46])?, 0);
    assert!(tx.insert_if_absent(insert, [2, 72]).is_err());
    let register = "INSERT INTO accounts(account_id,account_name,password,gm_enabled)
        VALUES(?1,?2,'',?3)";
    assert_eq!(tx.insert_if_absent(register, params![2, "test", 0])?, 0);
    assert!(tx.insert_if_absent(register, params![2, "超出范围", 2]).is_err());
    assert!(
        tx.insert_if_absent(register, params![2, "名".repeat(256), 0])
            .is_err()
    );
    assert_eq!(
        tx.query_row(
            "SELECT cera FROM account_currency WHERE account_id=?1",
            [1],
            |r| r.get::<_, i64>(0)
        )?,
        72
    );
    tx.rollback()?;
    assert!(!db.prepare("SELECT 1 FROM account_currency")?.exists([])?);
    Ok(())
}
