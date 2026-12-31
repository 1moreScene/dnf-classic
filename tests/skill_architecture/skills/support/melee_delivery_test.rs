//! 控制席发出的使用与状态通知只交给对应观察席，观察席不重新执行输入、扣费或站立请求。
use super::*;

/// 7945B3、6F2708、70E911。直接从本职业的未加成 SKL 取预期列，核对安装到主体的攻击副本。
fn check_attack(c: &Case, p: &PlayerCharacter) -> Result<()> {
    let r = &p.runtime;
    let skill = &r.skills.skills[&c.skill.id()];
    let info = &r.resources.motions.attack;
    let column = |i| skill.level_data(i, skill.level, None);
    let attached = p.effects.animations.iter().filter(|e| e.attached).count();
    ensure!(attached == if c.skill == Skill::HardAttack { 2 } else { 1 });
    let (percent, fixed) = match c.skill {
        Skill::HardAttack => {
            ensure!(
                p.effects
                    .animations
                    .iter()
                    .filter(|e| e.attached)
                    .all(|e| e.scale == skill.static_data(0, None) as f32 * 0.01
                        && e.offset == [40, 0])
            );
            (column(0), column(1))
        }
        Skill::SingleKick => {
            ensure!(info.push_aside == column(0) && info.lift_up == column(1));
            // 6F261A 观察席不根据本机方向补写前踢横向初速。
            ensure!(r.physics.axes[0].velocity == 0.);
            (column(2), column(3))
        }
        Skill::FastKnee => {
            let stun = &info.active_status[0];
            ensure!(stun.probability == column(2) as f32 * 0.1);
            ensure!(stun.level == column(3) && stun.duration == column(4));
            ensure!(info.hit_scale == column(5) as f32 * 0.01);
            (column(6), column(0))
        }
        _ => anyhow::bail!("错误的地面动作"),
    };
    ensure!(info.damage_bonus == percent - 100 && info.damage == (fixed * 100 / percent) as f32);
    Ok(())
}

/// 将同一次快捷键施放的实际消息按顺序喂给独立观察角色，分别拒绝错误身份与多余参数。
#[test]
fn melee_delivery() -> Result<()> {
    let (a, maps) = super::super::antberr_archive();
    let (room, _, _) = super::super::placement_with_maps(a, maps, 3, 0, 60)?;
    let map = &room.collision;
    for src in [
        include_str!("../swordman/common/hard_attack/input.json"),
        include_str!("../fighter/common/single_kick/input.json"),
        include_str!("../gunner/common/fast_knee/input.json"),
        include_str!("../at_gunner/common/fast_knee/input.json"),
    ] {
        let cases: Vec<Case> = serde_json::from_str(src)?;
        let c = cases
            .iter()
            .find(|c| {
                c.stage == Stage::Action
                    && c.events.is_empty()
                    && c.keys.iter().all(|(key, _, _)| key == "KeyA")
            })
            .context("缺少快捷栏输入")?;
        let pos = [450, 300, 0];
        let mut host = c.player(a, pos, false)?;
        let mut observer = c.player(a, pos, true)?;
        let mut keys = BindingInputContext::default();
        let mut uses = 0;
        let mut entries = 0;
        let mut exits = 0;
        let mut motion = None;
        for t in (0..=c.end).step_by(c.step) {
            let mut messages = vec![];
            tick(c, &mut host, t, &mut keys, None, &mut messages)?;
            observer.update(t, &Default::default(), None)?;
            ensure!(observer.runtime.queue.pending.is_none());
            for msg in messages
                .iter()
                .filter(|m| matches!(m.opcode, SET_STATE | USE_SKILL | SET_MP))
            {
                let packet = ObjectMessage::decode(msg, [0; 2], OWNER, |_| None)?
                    .context("无法解析角色通知")?;
                let mut attack = false;
                match &packet {
                    ObjectMessage::UseSkill(use_skill) => {
                        ensure!(
                            i32::from(use_skill.skill) == c.skill.id() && use_skill.level == c.rank
                        );
                        ensure!(use_skill.remaining_mp == host.usage.mp.value);
                        uses += 1;
                    }
                    ObjectMessage::State(p)
                        if CharacterState::from_native(p.state.into())
                            == CharacterState::Standing =>
                    {
                        ensure!(entries == 1);
                        exits += 1;
                    }
                    ObjectMessage::State(p) => {
                        ensure!(uses == 1 && entries == 0);
                        let mut wrong = p.clone();
                        wrong.object_id += 1;
                        ensure!(!observer.receive_object(
                            ObjectMessage::State(wrong),
                            CONTROL_SEAT,
                            map,
                            &mut motion
                        )?);
                        let mut malformed = p.clone();
                        malformed.arguments.push(0);
                        ensure!(
                            observer
                                .receive_object(
                                    ObjectMessage::State(malformed),
                                    CONTROL_SEAT,
                                    map,
                                    &mut motion
                                )
                                .is_err()
                        );
                        ensure!(observer.runtime.action.state == CharacterState::Standing);
                        entries += 1;
                        attack = true;
                    }
                    _ => {}
                }
                ensure!(observer.receive_object(packet, CONTROL_SEAT, map, &mut motion)?);
                if attack {
                    check_attack(c, &observer).with_context(|| c.name.clone())?;
                    ensure!(
                        observer.runtime.resources.motions.current_path()
                            == host.runtime.resources.motions.current_path()
                    );
                    ensure!(observer.usage.mp.value == host.usage.mp.value);
                }
            }
            ensure!(observer.runtime.action.state == host.runtime.action.state);
        }
        ensure!((uses, entries, exits) == (1, 1, 1));
        ensure!(observer.effects.animations.iter().all(|e| !e.attached));
    }
    Ok(())
}
