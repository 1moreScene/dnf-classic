//! change_weapon 接收已生效的装备资料。对于主动换装被禁止的阶段，只模拟先前请求的回执到达。
use super::GunnerState;
use crate::{
    action::Key,
    character::{
        StateRequest,
        runtime_resources::ActionOutput,
        state::{CharacterState, JumpMode, JumpPhase},
    },
    collision::CollisionBox,
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use anyhow::{Context, Result};
use dnf_protocol::peer::{PassiveObjectPacket, SkillEffectPacket, passive_network};
use dnf_pvf::{Archive, character::Document};

/// 从运行中使用的 PVF 取两职业各自的 CHR、技能、枪械及物件。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )
}

/// 所有用例从左轮开始。仅观察方关闭控制权，实际物件身份和技能表由正式入口建立。
fn player(
    a: &Archive,
    job: u8,
    growth: u8,
    skills: &[[u8; 2]],
    remote: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [300., 300., 0.], 0, 0, 60, growth)?;
    let owner = [0x111, 10000];
    p.runtime.network_identity = Some(owner);
    p.skill_environment.network_identity = Some(owner);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.objects.install_scene(owner, remote, [].into());
    p.install_skills(a, skills)?;
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 通过快捷栏和本地状态通知推进角色，按需向测试中的观察方另送创建报文。
fn frame(p: &mut PlayerCharacter, now: i32, skill: Option<i32>) -> Result<()> {
    let mut keys = BindingInputContext::default();
    if let Some(id) = skill {
        p.runtime.skill_input.entries[0] = Some(id);
        keys.primary
            .set_key(p.skill_environment.bindings.shortcuts[0], true);
    }
    let held = p
        .skill_environment
        .bindings
        .sample(&mut keys, &mut p.runtime, true);
    p.update(now, &held, None)?;
    p.apply_local_notifications()
}

/// 跳跃高度和起始动作由夹具提供，后续换枪、枪口和攻击交实际角色逻辑处理。
fn enter(p: &mut PlayerCharacter, state: CharacterState, args: &[i32]) -> Result<()> {
    p.receive_state(&StateRequest {
        state,
        arguments: args.to_vec(),
        priority: 1,
        sent: true,
    })
}

/// 同一主体帧重复推进，已经播放的标签也只能交付一次。
fn sounds(p: &PlayerCharacter, tag: &str) -> usize {
    p.runtime
        .resources
        .outputs
        .iter()
        .filter(|s| matches!(s, ActionOutput::SoundResource(t) if t == tag))
        .count()
}

/// 进入施法、增益或滑铲后切换枪型。71C620 的准备期仍须维持 150 毫秒，不能丢失滑行和浮空铲。
#[test]
fn gunner_switch_cast_and_slide() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        let (_, chr) = Document::for_job(&a, job)?;
        let mut p = player(&a, job, 0, &[[30, 1], [33, 1], [37, 1]], false)?;
        for (i, id) in [30, 33, 37].into_iter().enumerate() {
            let start = 1 + i as i32 * 1500;
            frame(&mut p, start, Some(id))?;
            assert_eq!(
                p.runtime.action.state,
                if id == 30 {
                    CharacterState::Casting
                } else {
                    CharacterState::Buff
                }
            );
            assert!(p.can_change_equipment(9));
            p.change_weapon(&a, &chr, i + 1)?;
            for t in (start + 10..start + 1500).step_by(10) {
                frame(&mut p, t, None)?;
            }
            assert!(p.runtime.common_skills.active(id));
        }
        let stock = if job == 2 { 20 } else { 21 };
        let [jump, slide] = p
            .effects
            .gunner_layers
            .context("缺少空中射击与浮空铲附层")?;
        assert_eq!(p.loaded_bullets(), Some([30, stock]));
        enter(&mut p, CharacterState::Running, &[])?;
        enter(&mut p, CharacterState::DashAttack, &[])?;
        let start = p.runtime.resources.now_ms;
        frame(&mut p, start + 149, None)?;
        assert!(p.can_change_equipment(9));
        p.change_weapon(&a, &chr, 4)?;
        assert!(!p.effects.animations[slide].attached);
        frame(&mut p, start + 150, None)?;
        assert!(p.effects.animations[slide].attached);
        assert_eq!(p.runtime.resources.motions.attack.lift_up, 350);
        for t in (start + 160..=start + 1800).step_by(10) {
            frame(&mut p, t, None)?;
        }
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(!p.effects.animations[slide].attached);

        // 状态 7 只回放在途回执。枪型改变后使用当前跳射上限及反冲力，已经开始的一发仅计一次。
        p.runtime.physics.axes[2].position = 160.;
        enter(&mut p, CharacterState::JumpAttack, &[])?;
        enter(&mut p, CharacterState::JumpAttack, &[])?;
        assert_eq!(p.runtime.action.jump_attack_limit, 14);
        assert!(p.effects.animations[jump].attached);
        assert!(!p.can_change_equipment(9));
        p.change_weapon(&a, &chr, 3)?;
        frame(&mut p, start + 1980, None)?;
        assert_eq!(p.runtime.action.jump_attack_count, 1);
        assert_eq!(p.runtime.action.jump_attack_limit, 3);
        assert_eq!(p.runtime.physics.axes[2].velocity, 220.);
        assert_eq!(p.loaded_bullets(), Some([30, stock - 1]));
        assert_eq!(p.objects.instances.len(), 1);
        let shot = &p.objects.instances[0];
        assert_eq!(shot.definition.index, 22012);
        assert!(shot.silver_bullet() && shot.motion_emitters.is_empty());
        p.runtime.physics.axes[2].position = 0.;
        enter(
            &mut p,
            CharacterState::Jump,
            &JumpPhase::Landing.arguments(JumpMode::Normal, 0),
        )?;
        assert_eq!(sounds(&p, "BOWGUN_DRAW3"), 1);
        assert_eq!(sounds(&p, "GUN_IN"), 1);
        assert_eq!(sounds(&p, "BOWGUN_IN"), 0);
        enter(&mut p, CharacterState::Standing, &[])?;
        assert!(!p.effects.animations[jump].attached);
    }
    Ok(())
}

/// 装填手雷、召唤追击者、散弹枪、G-1 分属状态 32、29、31、10，切枪不得重新起算或重复生成。
#[test]
fn gunner_switch_grenade_robot_cross_corona() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        let (_, chr) = Document::for_job(&a, job)?;
        for (skill, growth, state) in [
            (56, 0, CharacterState::for_job(GunnerState::ReloadGrenade)),
            (27, 0, CharacterState::for_job(GunnerState::Robot)),
            (48, 4, CharacterState::for_job(GunnerState::CrossShoot)),
            (79, 3, CharacterState::Casting),
        ] {
            let skills = [[skill, if skill == 79 { 7 } else { 1 }]];
            let mut p = player(&a, job, growth, &skills, false)?;
            frame(&mut p, 1, Some(i32::from(skill)))?;
            assert_eq!(p.runtime.action.state, state, "{job}/{skill}");
            assert!(p.can_change_equipment(9), "{job}/{skill}");
            let paid = p.usage.mp.value;
            p.install_skills_with_equipment(&a, &skills, &[])?;
            p.change_weapon(&a, &chr, 3)?;
            assert_eq!(p.usage.mp.value, paid);
            // 散弹枪在收招前已可能回收，按生命周期内的实际对象身份计数。
            let mut seen = std::collections::BTreeSet::new();
            for t in (11..=2201).step_by(10) {
                frame(&mut p, t, None)?;
                seen.extend(
                    p.objects
                        .instances
                        .iter()
                        .map(|o| (o.definition.index, o.id)),
                );
                if t == 601 && skill == 27 {
                    let robot = p
                        .gunner_actions.ordnance
                        .as_ref()
                        .unwrap()
                        .pending
                        .take()
                        .context("RX-78 未召唤")?;
                    assert_eq!((robot.level, robot.lifetime), (5, 7000));
                }
            }
            assert_eq!(
                p.runtime.action.state,
                CharacterState::Standing,
                "{job}/{skill}"
            );
            let objects = |index| seen.iter().filter(|(n, _)| *n == index).count();
            match skill {
                56 => assert_eq!(
                    p.runtime.skill_effects.grenades[0].getRemainLoadNumber(),
                    if job == 2 { 5 } else { 6 }
                ),
                27 => assert!(p.gunner_actions.ordnance.as_ref().unwrap().pending.get().is_none()),
                48 => assert_eq!(objects(22253), 1),
                79 => {
                    assert_eq!(objects(22247), 1);
                    let gauge = p.gseries_gauge().context("G-1 未持续")?;
                    p.install_skills_with_equipment(&a, &skills, &[])?;
                    p.change_weapon(&a, &chr, 4)?;
                    let after = p.gseries_gauge().context("G-1 已被换枪清除")?;
                    assert_eq!(
                        (after.duration, after.elapsed),
                        (gauge.duration, gauge.elapsed)
                    );
                }
                _ => unreachable!(),
            }
        }
    }
    Ok(())
}

/// 连按 X 后，首发左轮出膛和末发拔枪之间收到手炮回执。末发准备、装填各再换一次枪。
#[test]
fn gunner_switch_normal_combo() -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = archive()?;
    for job in [2, 5] {
        let (_, chr) = Document::for_job(&a, job)?;
        let mut p = player(&a, job, 0, &[], false)?;
        let mut keys = BindingInputContext::default();
        let reload = if job == 2 {
            "R_GN_FINAL_SHOT"
        } else {
            "R_FG_FINALSHOT"
        };
        let mut shots = Vec::new();
        for now in (1..=3001).step_by(10) {
            let b = &mut p.skill_environment.bindings;
            keys.primary.set_key(
                b.keys[&(LogicalKey::Attack as i32)].key,
                now % 80 == 1 && shots.len() < 2,
            );
            let held = b.sample(&mut keys, &mut p.runtime, true);
            p.update(now, &held, None)?;
            p.apply_local_notifications()?;
            for o in &mut p.objects.instances {
                if let Some(packet) = o.take_creation(0x111) {
                    shots.push(packet.index);
                }
            }
            let kind = match p.getWeaponSubType() {
                0 if shots.len() == 1 => 3,
                3 if p.runtime.action.attack_index == 1 => 4,
                4 if sounds(&p, reload) == 1 => 2,
                _ => continue,
            };
            assert!(!p.can_change_equipment(9));
            p.change_weapon(&a, &chr, kind)?;
        }
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert_eq!(p.getWeaponSubType(), 2);
        assert_eq!(shots, [22001, 22013]);
        for tag in [
            "GUN_DRAW1",
            "GUN_GRAB",
            "BOWGUN_DRAW1",
            "BOWGUN_GRAB",
            reload,
            "GUN_IN",
        ] {
            assert_eq!(sounds(&p, tag), 1, "{job}/{tag}");
        }
        assert_eq!(sounds(&p, "BOWGUN_IN"), 0);
    }
    Ok(())
}

/// 状态 8 期间仅模拟较早的装备回执。拔枪前已扣费，发射使用新手弩，装填与收招不重复创建。
#[test]
fn gunner_switch_lift_and_headshot() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        let (_, chr) = Document::for_job(&a, job)?;
        for skill in [47, 5, 20, 11] {
            let mut p = player(&a, job, 1, &[[47, 5], [5, 3], [20, 1], [11, 1]], false)?;
            frame(&mut p, 1, Some(skill))?;
            assert_eq!(p.runtime.action.state, CharacterState::NormalAttack);
            assert!(!p.can_change_equipment(9));
            p.change_weapon(&a, &chr, 4)?;
            let mut shots = 0;
            for t in (11..=2001).step_by(10) {
                frame(&mut p, t, None)?;
                for o in &mut p.objects.instances {
                    if o.take_creation(0x111).is_none() {
                        continue;
                    }
                    shots += 1;
                    assert_eq!(o.definition.index, 22013);
                    if skill == 47 {
                        let lift = o
                            .attached
                            .iter()
                            .find(|l| l.path.ends_with("/liftshot.ani"))
                            .context("手弩浮空弹缺少附层")?;
                        assert_eq!(lift.offset, [-15, 0]);
                    } else if matches!(skill, 5 | 20) {
                        assert_eq!(o.attack.as_ref().unwrap().stuck, -1000.);
                    }
                }
            }
            assert_eq!(shots, 1, "{job}/{skill}");
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            assert_eq!(sounds(&p, "BOWGUN_DRAW1"), 1, "{job}/{skill}");
            assert_eq!(sounds(&p, "GUN_DRAW1"), 0, "{job}/{skill}");
            assert_eq!(sounds(&p, "BOWGUN_IN"), 1, "{job}/{skill}");
        }
    }
    Ok(())
}

/// 追射序号只在首段抽样。第一发实际出膛后才收到换装回执，第二发取新枪与同一序号，两端各消费两颗银弹。
#[test]
fn gunner_switch_advanced_shot_peer() -> Result<()> {
    let a = archive()?;
    let (_, chr) = Document::for_job(&a, 2)?;
    let skills = [[30, 1], [69, 1]];
    let mut host = player(&a, 2, 4, &skills, false)?;
    let mut peer = player(&a, 2, 4, &skills, true)?;
    for p in [&mut host, &mut peer] {
        // 固定追加概率以排除随机性，保留实际静态延时和 1A 序号编解码。
        p.runtime
            .skills
            .skills
            .get_mut(&69)
            .unwrap()
            .data
            .level_info[1][0] = 1000;
        let s = &p.runtime.skills.skills[&30];
        let args = [
            0,
            0,
            30,
            s.casting_time(&mut p.skill_environment),
            s.static_data(0, None),
            1,
            4,
            4,
            1000,
            1000,
        ];
        enter(p, CharacterState::Casting, &args)?;
        enter(p, CharacterState::Casting, &[1])?;
        enter(p, CharacterState::Standing, &[])?;
        assert_eq!(p.loaded_bullets(), Some([30, 20]));
        enter(p, CharacterState::NormalAttack, &[0, 0])?;
    }
    let msg = host.take_advanced_shots().context("未生成弹药主宰通知")?;
    let (_, numbers) = SkillEffectPacket::<0>::decode_shot_numbers(&msg.body)?;
    assert!(peer.receive_advanced_bullet(numbers));
    for p in [&mut host, &mut peer] {
        enter(p, CharacterState::NormalAttack, &[0, 0])?;
    }
    let mut fired = vec![];
    for t in (1..550).step_by(5) {
        frame(&mut host, t, None)?;
        frame(&mut peer, t, None)?;
        let Some(packet) = host
            .objects
            .instances
            .iter_mut()
            .find_map(|o| o.take_creation(passive_network(0)))
        else {
            continue;
        };
        let body = packet.encode_body()?;
        peer.receive_passive(PassiveObjectPacket::decode_body(&body)?)?;
        assert!(
            peer.receive_passive(PassiveObjectPacket::decode_body(&body)?)
                .is_err()
        );
        fired.push(t);
        if fired.len() == 1 {
            for p in [&mut host, &mut peer] {
                assert!(!p.can_change_equipment(9));
                p.change_weapon(&a, &chr, 4)?;
            }
            assert!(!peer.receive_advanced_bullet(numbers));
        }
    }
    assert_eq!(fired.len(), 2);
    let delay = host.runtime.skills.skills[&69].static_data(0, None) * 1000
        / host.runtime.resources.attributes.attack_speed;
    assert!((fired[1] - fired[0] - delay).abs() < 6);
    for p in [&host, &peer] {
        assert_eq!(p.loaded_bullets(), Some([30, 18]));
        let shots = p
            .objects
            .instances
            .iter()
            .map(|o| (o.definition.index, o.piercing_power))
            .collect::<Vec<_>>();
        assert_eq!(shots, [(22001, Some(25)), (22013, Some(15))]);
    }
    Ok(())
}

/// 试探状态 21 切至自动手枪，抓取生效后仅注入在途回执。两性各五发按当次枪械取模板，始终绑定原受体。
#[test]
fn gunner_switch_tread_and_spriggan() -> Result<()> {
    let a = archive()?;
    let target = [0x211, 7];
    for job in [2, 5] {
        let (_, chr) = Document::for_job(&a, job)?;
        let mut p = player(&a, job, 0, &[[6, 5]], false)?;
        frame(&mut p, 1, Some(6))?;
        assert_eq!(
            p.runtime.action.state.job::<GunnerState>(),
            Some(GunnerState::TryTread)
        );
        assert!(p.can_change_equipment(9));
        p.change_weapon(&a, &chr, 1)?;
        p.grab_contact(target, CollisionBox::from_bounds([1; 6]));
        p.apply_local_notifications()?;
        assert_eq!(
            p.runtime.action.state.job::<GunnerState>(),
            Some(GunnerState::TreadShoot)
        );
        assert!(!p.can_change_equipment(9));
        p.change_weapon(&a, &chr, 4)?;
        let mut fired = Vec::new();
        for now in (11..=5001).step_by(10) {
            frame(&mut p, now, None)?;
            for o in &mut p.objects.instances {
                if o.take_creation(passive_network(0)).is_none() {
                    continue;
                }
                assert!(o.take_native_contact_for(Key::Monster(target)).is_some());
                o.finish_native_contact_attempt()?;
                fired.push(o.definition.index);
            }
            if fired.len() == 1 && p.getWeaponSubType() == 4 {
                assert_eq!(p.grab_target(), Some(0x2110007));
                p.change_weapon(&a, &chr, 2)?;
            }
            // 男踏射在 13 帧进入收招，到回站立时才应读取收枪音效。
            if job == 2
                && fired.len() == 5
                && p.getWeaponSubType() == 2
                && p.runtime
                    .resources
                    .motions
                    .motion_snapshot()
                    .is_some_and(|m| m.frame >= 13)
            {
                p.change_weapon(&a, &chr, 4)?;
            }
        }
        assert_eq!(fired, [22013, 22007, 22007, 22007, 22007]);
        assert_eq!(sounds(&p, "BOWGUN_DRAW1"), 1);
        assert_eq!(sounds(&p, "GUN_DRAW1"), 0);
        assert_eq!(sounds(&p, "BOWGUN_IN"), usize::from(job == 2));
        assert_eq!(sounds(&p, "GUN_IN"), usize::from(job == 5));
        assert!(p.grab_target().is_none());
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 两性技能逐一对照，反击必须在受击中发动。BBQ 和 C4 以未碰到受体收招，狙击等准星自然超时。
/// 保留操作、动作次序、支付与装填，不要求不同枪型的伤害、特效或离场后冷却相同。
#[test]
fn gunner_switch_other_ground_skills() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        let (_, chr) = Document::for_job(&a, job)?;
        let groups: [(u8, &[u8]); 5] = [
            (0, &[3, 4, 7, 14]),
            (1, &[10, 26, 60]),
            (2, &[62]),
            (3, &[28, 29, 43, 46, 50, 59, 63, 83]),
            (4, &[1, 2, 31, 38, 57, 58, 76, 77, 78]),
        ];
        let awakening: &[(u8, &[u8])] = if job == 2 {
            &[(3, &[67]), (4, &[70])]
        } else {
            &[(4, &[98])]
        };
        for &(growth, ids) in groups.iter().chain(awakening) {
            for &id in ids {
                let mut learned = vec![[id, 1]];
                if id == 14 {
                    // 70D8C0 的 BBQ 膝撞读取技能四。
                    learned.push([4, 5]);
                }
                // 两次使用相同的原始技能和快捷栏。副本收到详情时才重新安装技能资料和武器。
                let run = |change: bool| -> Result<_> {
                    let mut p = player(&a, job, growth, &learned, false)?;
                    p.skill_environment
                        .inventory
                        .observe(&dnf_protocol::inventory::Item {
                            slot: 169,
                            id: 3037,
                            additional: 10,
                            ..Default::default()
                        });
                    if id == 26 {
                        enter(&mut p, CharacterState::Knockback, &[4, 100, 0, 2, 0])?;
                    }
                    frame(&mut p, 1, Some(i32::from(id)))?;
                    if id == 26 {
                        assert_eq!(
                            p.runtime.action.state.job::<GunnerState>(),
                            Some(GunnerState::CounterShoot)
                        );
                    }
                    let start = p.runtime.action.state;
                    assert_ne!(start, CharacterState::Standing, "{job}/{id} 未起手");
                    let mut states = vec![start];
                    for now in (11..=20001).step_by(10) {
                        frame(&mut p, now, None)?;
                        if now == 31 && change {
                            assert_ne!(
                                p.runtime.action.state,
                                CharacterState::Standing,
                                "{job}/{id}"
                            );
                            assert!(p.can_change_equipment(9), "{job}/{id}");
                            let before = (
                                p.runtime.action.state,
                                p.runtime.resources.state_started_ms,
                                p.usage.mp.value,
                            );
                            p.install_skills_with_equipment(&a, &learned, &[])?;
                            p.change_weapon(&a, &chr, 4)?;
                            assert_eq!(
                                (
                                    p.runtime.action.state,
                                    p.runtime.resources.state_started_ms,
                                    p.usage.mp.value
                                ),
                                before,
                                "{job}/{id}"
                            );
                        }
                        let state = p.runtime.action.state;
                        if states.last() != Some(&state) {
                            states.push(state);
                        }
                        if state == CharacterState::Standing {
                            assert_eq!(
                                p.getWeaponSubType(),
                                if change { 4 } else { 0 },
                                "{job}/{id}"
                            );
                            return Ok((
                                states,
                                p.usage.mp.value,
                                p.loaded_bullets(),
                                p.runtime.common_skills.active(i32::from(id)),
                                p.runtime.skill_effects.grenades.map(|load| load.getRemainLoadNumber()),
                                p.gunner_actions.ordnance
                                    .as_ref()
                                    .is_some_and(|o| o.pending.get().is_some()),
                            ));
                        }
                    }
                    anyhow::bail!("{job}/{id} 未收招 {states:?}")
                };
                assert_eq!(
                    run(false).with_context(|| format!("{job}/{id} 对照"))?,
                    run(true).with_context(|| format!("{job}/{id} 换装"))?,
                    "{job}/{id}"
                );
            }
        }
    }
    Ok(())
}

/// 命中打开浮空劫击或音速劫击后，接续段 38 必须保留原攻击和腾空阶段。
#[test]
fn gunner_switch_air_raid() -> Result<()> {
    use crate::combat::character_hit::HitCharacter as _;
    use crate::combat::hit_receive::HitCallback;
    for job in [2, 5] {
        let a = archive()?;
        let (_, doc) = Document::for_job(&a, job)?;
        let skills = [[3, 5], [35, 1]];
        let mut p = player(&a, job, 1, &skills, false)?;
        frame(&mut p, 1, Some(3))?;
        frame(&mut p, 2, None)?;
        p.hit_notification(HitCallback::Attacker, false)?;
        frame(&mut p, 3, Some(35))?;
        assert_eq!(
            p.runtime.action.state.job::<GunnerState>(),
            Some(GunnerState::AirRaid)
        );
        assert!(p.can_change_equipment(9));
        let damage = p.runtime.resources.motions.attack.damage;
        p.install_skills_with_equipment(&a, &skills, &[])?;
        p.change_weapon(&a, &doc, 4)?;
        assert_eq!(p.runtime.resources.motions.attack.damage, damage);
        for t in 4..2001 {
            frame(&mut p, t, None)?;
            if p.runtime.action.state == CharacterState::Jump {
                break;
            }
        }
        assert_eq!(p.runtime.action.state, CharacterState::Jump);
    }
    Ok(())
}

/// 以 79 启动机体，再实际发动改装。检查角色和已经召唤出的管理物件没有因切枪丢失。
#[test]
fn gunner_switch_gseries() -> Result<()> {
    let a = archive()?;
    for (job, skill) in [(2, 80), (2, 81), (5, 80), (5, 81), (5, 96)] {
        let (_, doc) = Document::for_job(&a, job)?;
        let mut skills = vec![[79, 7], [80, 5], [81, 1]];
        if skill == 96 {
            skills.extend([[95, 1], [96, 1]]);
        }
        let mut p = player(&a, job, 3, &skills, false)?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 10,
                ..Default::default()
            });
        for t in (1..1801).step_by(10) {
            frame(&mut p, t, (t == 1).then_some(79))?;
        }
        assert!(p.gseries_gauge().is_some());
        frame(&mut p, 1801, Some(skill))?;
        let state = p.runtime.action.state;
        assert_ne!(state, CharacterState::Standing, "{job}/{skill}");
        assert!(p.can_change_equipment(9));
        let mp = p.usage.mp.value;
        p.install_skills_with_equipment(&a, &skills, &[])?;
        p.change_weapon(&a, &doc, 4)?;
        assert_eq!((p.runtime.action.state, p.usage.mp.value), (state, mp));
        let mut appeared = false;
        for now in (1811..=25001).step_by(10) {
            frame(&mut p, now, None)?;
            appeared |= if skill == 96 {
                p.objects
                    .instances
                    .iter()
                    .any(|o| o.definition.index == 22269)
            } else {
                p.gseries_gauge()
                    .is_some_and(|g| g.icon == 16 + 2 * (skill - 79))
            };
            if appeared && p.runtime.action.state == CharacterState::Standing {
                break;
            }
        }
        assert!(appeared, "{job}/{skill}");
        assert_eq!(
            p.runtime.action.state,
            CharacterState::Standing,
            "{job}/{skill}"
        );
    }
    Ok(())
}
