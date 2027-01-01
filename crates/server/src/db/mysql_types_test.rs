//! 开发版与发布版都通过受限账号，在正式 DDL 的独立 MySQL 上核对相同的二进制协议。
use super::*;

/// 验证 MySQL 实际存取后的符号、二进制、变长文本和 NULL，不经中间文件或模拟行。
#[test]
fn mysql_binary_round_trip() -> Result<()> {
    let fixture = TestDatabase::new()?;
    let db = fixture.connect(&[7])?;
    let bytes = vec![0_u8, 255, 0x81, 0, 1];
    let name = String::from("师徒🧭");
    let tx = db.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TEMPORARY TABLE test_types (
        id BIGINT PRIMARY KEY, low_value BIGINT NOT NULL, high_value BIGINT NOT NULL,
        code TINYINT UNSIGNED NOT NULL, metric DOUBLE NOT NULL, note TEXT, raw_data BLOB,
        missing BIGINT, empty_data BLOB NOT NULL) ENGINE=InnoDB",
    )?;
    tx.execute(
        "INSERT INTO test_types VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![
            7,
            i64::MIN,
            i64::MAX as u64,
            u8::MAX,
            3.125_f32,
            name,
            bytes,
            None::<i64>,
            Vec::<u8>::new()
        ],
    )?;
    tx.query_row_for_update(
        "SELECT low_value,high_value,code,metric,note,raw_data,missing,empty_data FROM test_types WHERE id=?1",
        [7],
        |r| {
            assert_eq!(r.get::<_, i64>(0)?, i64::MIN);
            assert_eq!(r.get::<_, u64>(1)?, i64::MAX as u64);
            assert_eq!(r.get::<_, u8>(2)?, 255);
            assert_eq!(r.get::<_, f64>(3)?, 3.125);
            assert_eq!(r.get::<_, String>(4)?, name);
            assert_eq!(r.get::<_, Vec<u8>>(5)?, bytes);
            assert_eq!(r.get::<_, Option<i64>>(6)?, None);
            assert_eq!(r.get::<_, Option<Vec<u8>>>(7)?, Some(Vec::new()));
            assert!(r.get::<_, u64>(0).is_err());
            assert!(r.get::<_, i32>(1).is_err());
            assert!(r.get::<_, i8>(2).is_err());
            assert!(r.get::<_, String>(5).is_err());
            assert!(r.get::<_, i64>(6).is_err());
            assert!(r.get::<_, Option<u32>>(8).is_err());
            Ok(())
        },
    )?;
    tx.execute_batch("DROP TEMPORARY TABLE test_types")?;
    tx.commit()
}

/// 相同参数顺序应用于主频道、跨频道及房间连接，查询无行与窄化错误必须可区分。
#[test]
fn mysql_channel_and_room() -> Result<()> {
    let fixture = TestDatabase::new()?;
    let db = fixture.connect(&[7])?;
    for writer in [&db, &db.channel(), &db.for_room()] {
        let tx = writer.unchecked_transaction()?;
        assert_eq!(tx.execute(
            "UPDATE characters SET used_fatigue=?2-?1, cumulative_fatigue=?1 WHERE character_id=?3",
            params![u32::MAX, 1_u32, 7],
        )?, 1);
        assert_eq!(
            tx.query_row(
                "SELECT used_fatigue,cumulative_fatigue FROM characters WHERE character_id=?1",
                [7],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, u32>(1)?))
            )?,
            (1 - i64::from(u32::MAX), u32::MAX)
        );
        let read = "SELECT used_fatigue FROM characters WHERE character_id=?1";
        assert!(
            tx.query_row(read, [7], |r| r.get::<_, u32>(0))
                .optional()
                .is_err()
        );
        assert_eq!(
            tx.query_row(read, [8], |r| r.get::<_, u32>(0)).optional()?,
            None
        );
        assert!(
            tx.execute("UPDATE characters SET used_fatigue=?1", [u64::MAX])
                .is_err()
        );
        tx.rollback()?;
        assert_eq!(db.query_row(read, [7], |r| r.get::<_, u32>(0))?, 0);
    }
    Ok(())
}
