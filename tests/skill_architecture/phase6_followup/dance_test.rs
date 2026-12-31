// 四场采样复用双端逐帧回放。输入校验和探针日志沿用阶段六登记。
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/skill_architecture/jobs/random_shoot_replay_test.rs"
));
use std::path::PathBuf;

const SERIES: [&str; 4] = ["old-net", "old-repeat", "formal-1", "formal-2"];

/// 只读取此角色的可靠消息与对应网络域的注销。保留原序号、同批消息顺序及采集时刻。
fn case(a: &Archive, name: &str, seat: u8) -> Result<Case> {
    let path = PathBuf::from(std::env::var("PHASE6_CAPTURE")?)
        .join(name)
        .join("party/objects/session.json");
    load_case(
        a,
        name,
        seat,
        &serde_json::from_slice(&std::fs::read(path)?)?,
    )
}

/// 全部实录按发送采样时刻送入正式解码和远端入口。晚到注销须区分已经自然退场的身份。
#[test]
fn phase6_followup_dance_wire() -> Result<()> {
    let a = archive()?;
    let catalog = Catalog::load_runtime(&a)?;
    for series in SERIES {
        for seat in [0, 1] {
            let c = case(&a, series, seat)?;
            observe(&a, &catalog, &c)?;
        }
    }
    Ok(())
}

/// 全部八席都按实录的姿势输入对照。仍由正式代码判断是否需要提交、退出及构造累计时间参数。
#[test]
fn phase6_followup_dance_captured_poses() -> Result<()> {
    let a = archive()?;
    let catalog = Catalog::load_runtime(&a)?;
    for series in SERIES {
        for seat in [0, 1] {
            let c = case(&a, series, seat)?;
            let replay = control(&a, &catalog, &c, None)?;
            assert_eq!(replay.messages.len(), c.wire.len());
            assert!(replay.final_pose_at_limit.is_none());
        }
    }
    Ok(())
}

/// 固定毫秒读数为零，不约束任何姿势。事先指定连续种子并保留全部结果，验证男枪两种报文数可由同版产生。
#[test]
fn phase6_followup_dance_seed_range() -> Result<()> {
    let a = archive()?;
    let catalog = Catalog::load_runtime(&a)?;
    let c = case(&a, SERIES[0], 0)?;
    let mut counts = BTreeSet::new();
    for seed in 0..16 {
        let replay = control(&a, &catalog, &c, Some(seed))?;
        // 第六阶段男枪原记录中，固定种子 3 触发末发和姿势末帧同时到达。
        if seed == 3 {
            assert!(replay.final_pose_at_limit.is_some());
        }
        counts.insert(replay.states);
    }
    assert_eq!(counts, BTreeSet::from([6, 7]));
    Ok(())
}
