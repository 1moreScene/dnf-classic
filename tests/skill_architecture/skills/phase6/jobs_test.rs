//! 同一份输入分别交给冻结版与当前版的战斗和宽屏驱动。
use super::*;

/// 每个场景重新建角。普攻不动用技能资源，主动技能必须真正施放。
fn replay(source: &str, check: fn(&Case, &[Value]) -> Result<()>) -> Result<()> {
    let mut context = ContextData::new()?;
    let mut executed = 0;
    for c in serde_json::from_str::<Vec<Case>>(source)? {
        let Some(trace) = context.capture(&c).with_context(|| c.name.clone())? else {
            continue;
        };
        if let Some(dir) = output() {
            fs::create_dir_all(&dir)?;
            fs::write(
                dir.join(format!("{}.json", c.name)),
                serde_json::to_vec(&trace)?,
            )?;
        }
        validate(&c, &trace).with_context(|| c.name.clone())?;
        check(&c, &trace).with_context(|| c.name.clone())?;
        executed += 1;
    }
    ensure!(executed > 0);
    Ok(())
}

/// 对照同版职业入口的原始状态号和显式参数，核对发动、受击及提前打断。
#[test]
fn launch_replay() -> Result<()> {
    replay(include_str!("launch/input.json"), |c, rows| {
        if c.basic {
            ensure!(rows.iter().any(|r| r["state"] == "NormalAttack"));
            ensure!(rows.iter().all(|r| r["mp"] == rows[0]["mp"]));
            return Ok(());
        }
        let (state, args): (i32, &[i32]) = match c.job {
            1 => (30, &[]),
            2 | 5 => (20, &[4]),
            3 => (23, &[12]),
            4 => (20, &[]),
            _ => anyhow::bail!("未登记的浮空职业"),
        };
        let start = rows
            .iter()
            .find(|r| r["mp"] != rows[0]["mp"])
            .context("未扣费")?;
        ensure!(start["mp"].as_i64() < rows[0]["mp"].as_i64());
        if matches!(c.stage, Stage::Action | Stage::Room) {
            ensure!(start["input"]["pending"] == json!([state, args, 1, false]));
            ensure!(start["input"]["after"] == "None");
            let mut uses = rows
                .iter()
                .flat_map(|r| r["messages"].as_array().unwrap())
                .filter(|m| m[0] == USE_SKILL);
            ensure!(uses.next().context("缺使用通知")?[1][4] == c.skill.id());
            ensure!(uses.next().is_none());
        }
        if c.events.is_empty() {
            ensure!(rows.iter().any(|r| r["boxes"] != json!([])));
        } else {
            let (t, e) = c.events[0];
            let exit = rows.iter().find(|r| r["ms"] == t).context("未采样中断")?;
            ensure!(
                exit["state"]
                    == if e == Event::Stop {
                        "Standing"
                    } else {
                        "NormalAttack"
                    }
            );
            ensure!(exit["melee"]["layers"] == json!([]));
        }
        Ok(())
    })
}

/// 通过项目根目录读取固定输入，允许两个隔离构建逐项定位失败用例。
fn batch(name: &str) -> Result<()> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/skill_architecture/skills/phase6")
        .join(name)
        .join("input.json");
    let cases: Vec<Case> = serde_json::from_slice(&fs::read(path)?)?;
    let mut context = ContextData::new()?;
    let mut failed = Vec::new();
    let mut n = 0;
    for c in cases {
        let result = (|| -> Result<()> {
            let Some(trace) = context.capture(&c)? else {
                return Ok(());
            };
            n += 1;
            if let Some(dir) = output() {
                fs::create_dir_all(&dir)?;
                fs::write(
                    dir.join(format!("{}.json", c.name)),
                    serde_json::to_vec(&trace)?,
                )?;
            }
            // 嗜魂之手的试探未捕获目标。原接收分支没有出手音，必须确实进入试探并保持静音。
            if c.job == 0 && c.skill.id() == 31 && c.stage == Stage::Screen {
                ensure!(
                    trace
                        .iter()
                        .any(|r| r["state"] == "JobSpecific(26)"
                            && r["pixels"] != trace[0]["pixels"])
                );
                ensure!(
                    trace
                        .iter()
                        .flat_map(|r| r["audio"].as_array().unwrap())
                        .all(|a| a.get("Play").is_none())
                );
            } else {
                validate(&c, &trace)?;
            }
            ensure!(
                trace
                    .iter()
                    .any(|r| r["mp"].as_i64() < trace[0]["mp"].as_i64()),
                "未消耗 MP"
            );
            if c.stage == Stage::Action {
                let uses: Vec<_> = trace
                    .iter()
                    .flat_map(|r| r["messages"].as_array().unwrap())
                    .filter(|m| m[0] == USE_SKILL)
                    .collect();
                // 蓄念炮达到阈值后另扣 78，中途站立只消耗起手 12。
                let ids: Vec<_> = uses.iter().map(|m| m[1][4].as_i64().unwrap()).collect();
                let mut expected = vec![i64::from(c.skill.id())];
                if c.job == 1
                    && c.skill.id() == 12
                    && c.learned.contains(&[78, 1])
                    && c.events.is_empty()
                {
                    expected.push(78);
                }
                ensure!(ids == expected, "发动编号或次数错误 {ids:?}");
                ensure!(
                    trace
                        .iter()
                        .any(|r| r["input"]["pending"].is_array() && r["input"]["after"] == "None")
                );
            }
            if let Some(&(t, Event::Stop)) = c.events.first() {
                ensure!(
                    trace
                        .iter()
                        .any(|r| r["ms"] == t && r["state"] == "Standing"),
                    "未中断"
                );
            }
            Ok(())
        })();
        if let Err(e) = result {
            failed.push(format!("{} {e:#}", c.name));
        }
    }
    ensure!(n > 0 && failed.is_empty(), "{failed:?}");
    Ok(())
}

/// 单段拳法和折颈。
#[test]
fn strikes_replay() -> Result<()> {
    batch("strikes")
}
/// 连段、蓄力和松键分支。
#[test]
fn combo_replay() -> Result<()> {
    batch("combo")
}
/// 状态十四、附加状态与中断。
#[test]
fn buff_replay() -> Result<()> {
    batch("buff")
}
/// 创建和已出手物件。
#[test]
fn objects_replay() -> Result<()> {
    batch("objects")
}
/// 空抓和召唤。
#[test]
fn grab_replay() -> Result<()> {
    batch("grab")
}
