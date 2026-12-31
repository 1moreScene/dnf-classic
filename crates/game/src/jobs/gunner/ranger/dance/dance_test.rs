//! 真实 CHR、SKL、PTL 和 05、15h 回放，覆盖枪舞与乱射的相同入口和不同攻击。
use super::*;
use crate::{
    character::input::LogicalKey, input::BindingInputContext, jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::passive_network;

const OWNER: [u16; 2] = [0x111, 10000];

/// 读取项目归档并让角色按本职 LST 加载技能。
fn archive() -> Result<Archive> {
    crate::test_archive()
}

/// 构造真实枪手、子类、时装层依赖及无色小晶块堆。
fn actor(a: &Archive, job: u8, kind: usize, level: u8, peer: bool) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [300., 300., 0.], kind, 0, 60, 1)?;
    p.runtime.network_identity = Some(OWNER);
    p.skill_environment.network_identity = p.runtime.network_identity;
    p.runtime.controlling = !peer;
    p.objects.install_scene(OWNER, peer, [].into());
    p.install_skills(a, &[[9, level], [11, 5]])?;
    p.runtime.skill_input.entries[0] = Some(ID);
    p.skill_environment
        .inventory
        .observe(&dnf_protocol::inventory::Item {
            slot: 169,
            id: 3037,
            additional: 5,
            ..Default::default()
        });
    p.runtime.damage.clock = || 0;
    p.particles.set_effect_rate(2);
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 快捷栏与指令键经相同键盘采样和技能允许表处理。
fn sample(p: &mut PlayerCharacter, t: i32, shortcut: bool, keys: &[LogicalKey]) -> Result<()> {
    let mut input = BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    input.primary.set_key(b.shortcuts[0], shortcut);
    for key in keys {
        input.primary.set_key(b.keys[&(*key as i32)].key, true);
    }
    let held = p
        .skill_environment
        .bindings
        .sample(&mut input, &mut p.runtime, true);
    p.update(t, &held, None)
}

/// 发送 19h 并让本机走接收入口，随后提交本帧的状态请求。
fn step(p: &mut PlayerCharacter, t: i32, shortcut: bool, keys: &[LogicalKey]) -> Result<()> {
    sample(p, t, shortcut, keys)?;
    p.apply_local_notifications()
}

/// 按原 05 载荷接收，参数仍由职业验证后才能变更主体。
fn request(args: Vec<i32>) -> StateRequest {
    StateRequest {
        state: CharacterState::for_job(GunnerState::RandomShoot),
        arguments: args,
        priority: 1,
        sent: true,
    }
}

/// 以固定版本的机器码常量表为独立参照，比较左右两侧八个枪口的真实世界坐标与插入顺序。
fn compare_flashes(p: &mut PlayerCharacter, job: u8, right: bool) -> Result<()> {
    let table: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/at_ranger_dance.json"
    )))?;
    let sample = &table[job.to_string()];
    let dance = p.gunner_actions.random_shoot.as_ref().unwrap();
    let [x, y, z] = p.runtime.position();
    for pose in 0..4 {
        assert_eq!(
            dance.motion.first[pose],
            sample["first"][pose].as_i64().unwrap() as i32
        );
        assert_eq!(
            dance.motion.last[pose],
            sample["last"][pose].as_i64().unwrap() as i32
        );
        let first = p.objects.effects.len();
        dance.flashes(&p.runtime, &mut p.objects, pose)?;
        assert_eq!(p.objects.effects.len(), first + 2);
        for (n, graphic) in p.objects.effects[first..].iter().enumerate() {
            let item = &sample["fire"][pose * 2 + n];
            let [dx, dy, dz]: [i32; 3] = serde_json::from_value(item["offset"].clone())?;
            assert_eq!(
                graphic.position,
                [x + if right { dx } else { -dx }, y + dy, z + dz]
            );
            assert_eq!(graphic.right, right ^ item["reverse"].as_bool().unwrap());
            assert_eq!(
                graphic.reference.unwrap().before,
                item["before"].as_bool().unwrap()
            );
            assert_eq!(
                graphic.animation.rotation.to_bits(),
                item["angle_bits"].as_u64().unwrap() as u32
            );
        }
        p.objects.effects.truncate(first);
    }
    Ok(())
}

/// 起手、连按、末发和回收全程推进，区分女枪两帧直接攻击与男枪纯射击。
#[test]
fn at_ranger_dance_weapons() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        for kind in 0..5 {
            let mut p = actor(&a, job, kind, 1, false)?;
            let right = kind % 2 == 0;
            p.runtime.resources.facing = if right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            if kind < 2 {
                compare_flashes(&mut p, job, right)?;
            }
            let initial_mp = p.usage.mp.value;
            step(&mut p, 1, true, &[])?;
            assert_eq!(
                p.runtime.action.state.job::<GunnerState>(),
                Some(GunnerState::RandomShoot),
                "{job} {kind}"
            );
            assert!(p.usage.mp.value < initial_mp);
            assert_eq!(
                p.skill_environment.inventory.take_request().unwrap()[0].amount,
                1
            );
            let motion = &p.runtime.resources.motions;
            assert_eq!(!motion.current_attack_boxes().is_empty(), job == 5);
            assert_ne!(motion.frame_damage_type(), 0);
            let slots = p.gunner_actions.random_shoot.as_ref().unwrap().slots.clone();
            assert_eq!(
                p.effects.animations[slots.clone()]
                    .iter()
                    .filter(|e| e.attached)
                    .count(),
                if job == 5 { 4 } else { 2 }
            );
            let mut ids = BTreeSet::new();
            let mut flashed = false;
            let mut start_rate = None;
            let mut max_rate = 0;
            let mut peak = 0;
            let repeat = kind % 2 != 0;
            for t in (11..6000).step_by(10) {
                // 角色已站立时 X 会变成另一发普攻。最后一颗范围弹独自退场时不再按键。
                let tapping = repeat && p.gunner_actions.random_shoot.as_ref().unwrap().active();
                let keys = if tapping && t % 80 == 11 {
                    &[LogicalKey::Attack][..]
                } else {
                    &[]
                };
                step(&mut p, t, tapping && t % 80 == 51, keys)?;
                if let Some(timer) = p.gunner_actions.random_shoot.as_ref().unwrap().timer.as_ref() {
                    let rate = p.runtime.movement.animation_rate;
                    start_rate.get_or_insert(rate);
                    max_rate = max_rate.max(rate);
                    peak = peak.max(timer.getEventMaxCount());
                }
                for obj in &mut p.objects.instances {
                    if !ids.insert(obj.id) {
                        continue;
                    }
                    assert_eq!(obj.definition.index, 22001 + 3 * kind as u32);
                    assert_eq!(
                        obj.piercing_power,
                        Some(1000),
                        "job {job}, gun {kind}, t={t}, path={}",
                        obj.animation_path()
                    );
                    assert!(obj.animation_path().ends_with(if job == 5 {
                        "/atrandomshoot.ani"
                    } else {
                        "/randomshoot.ani"
                    }));
                    assert_eq!(obj.motion.velocity, [0.; 3]);
                    assert_eq!(obj.attack_boxes().len(), 1);
                    assert!(obj.isMyControlObject());
                    assert!(obj.history.objects.is_empty());
                    obj.resolve_piercing(0, || 9999)?;
                    assert!(!obj.dead);
                    assert!(obj.take_creation(passive_network(1)).is_some());
                    assert!(obj.take_creation(passive_network(1)).is_none());
                }
                flashed |= p
                    .objects
                    .effects
                    .iter()
                    .filter(|g| g.path.ends_with("randomshootfire.ani"))
                    .count()
                    >= 2;
                if p.runtime.action.state == CharacterState::Standing
                    && p.objects.instances.is_empty()
                    && p.objects.effects.is_empty()
                {
                    break;
                }
            }
            assert_eq!(
                p.runtime.action.state,
                CharacterState::Standing,
                "job {job}, kind {kind}"
            );
            assert!(p.objects.instances.is_empty() && p.objects.effects.is_empty());
            assert!(flashed && !p.gunner_actions.random_shoot.as_ref().unwrap().active());
            assert!(p.effects.animations[slots].iter().all(|e| !e.attached));
            assert_eq!(p.runtime.resources.motions.frame_damage_type(), 0);
            assert_eq!(ids.len(), peak as usize, "{job} {kind}");
            assert_eq!(max_rate > start_rate.unwrap(), repeat);
            assert_eq!(peak, if repeat { 20 } else { 12 });
            assert!(p.skill_environment.inventory.take_request().is_none());
        }
    }
    Ok(())
}

/// 改变等级、PvP 表和测试 SKL 列，核对装入角色与物件的攻击信息和发射次数。
#[test]
fn at_ranger_dance_columns() -> Result<()> {
    let a = archive()?;
    for (level, pvp, mutate) in [(1, false, false), (5, false, true), (1, true, false)] {
        let mut p = actor(&a, 5, 0, level, false)?;
        if pvp {
            let table = std::sync::Arc::new(
                dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
                    .pvp_equalization()?,
            );
            p.install_pvp_skills(&a, &table, &[])?;
        }
        if mutate {
            p.particles.set_effect_rate(0);
        }
        let s = p.runtime.skills.skills.get_mut(&ID).unwrap();
        if mutate {
            s.data.static_data[..7].copy_from_slice(&[25, 1, 210, 76, 8, 10, 37]);
            for (i, v) in [97, 4, 9, 185, 177, 43, 3888, 50].into_iter().enumerate() {
                s.data.level_info[i][level as usize - 1] = v;
            }
        }
        let direct = s.attack_percent(3, Some(&mut p.skill_environment.modifier));
        let shot = s.attack_percent(0, Some(&mut p.skill_environment.modifier));
        let statuses =
            [4, 5, 6, 7].map(|i| s.level_data(i, s.level, Some(&mut p.skill_environment.modifier)));
        let human = s.static_data(3, Some(&mut p.skill_environment.modifier));
        p.receive_state(&request(vec![2, 0, 100]))?;
        let slots = p.gunner_actions.random_shoot.as_ref().unwrap().slots.clone();
        if mutate {
            assert_eq!(
                p.effects.animations[slots.clone()]
                    .iter()
                    .filter(|l| l.attached)
                    .count(),
                2
            );
            p.particles.set_effect_rate(2);
        }
        let attack = &p.runtime.resources.motions.attack;
        assert_eq!(attack.damage_bonus, direct - 100);
        let bleed = attack
            .active_status
            .iter()
            .find(|v| v.status == ActiveStatus::Bleeding as i32)
            .unwrap();
        assert_eq!(bleed.probability, statuses[0] as f32 * 0.1);
        assert_eq!(
            (bleed.level, bleed.duration, &bleed.parameters),
            (statuses[1], statuses[2], &vec![statuses[3]])
        );
        let lift = attack.lift_up;
        step(&mut p, 1, false, &[])?;
        let obj = p.objects.instances.first().context("missing area bullet")?;
        let hit = obj.attack.as_ref().unwrap();
        assert_eq!(hit.damage_bonus, shot - 100);
        assert_eq!(hit.human_damage_rate, human as f32);
        assert_eq!(hit.lift_up, lift / 2);
        if mutate {
            let [x, y, z] = obj.position();
            assert!((296..304).contains(&x) && (295..305).contains(&y) && (0..37).contains(&z));
            let t = p.gunner_actions.random_shoot.as_ref().unwrap().timer.as_ref().unwrap();
            assert_eq!((t.getEventMaxCount(), t.count()), (4, 1));
            step(&mut p, 35, false, &[])?;
            assert_eq!(
                p.gunner_actions.random_shoot
                    .as_ref()
                    .unwrap()
                    .timer
                    .as_ref()
                    .unwrap()
                    .count(),
                2
            );
        }
        p.runtime.resources.motions.hit_history.objects.insert(15);
        p.runtime
            .resources
            .motions
            .hit_history
            .repeat_times
            .insert(15, 1);
        p.receive_state(&request(vec![1, 100, 10000]))?;
        if mutate {
            assert_eq!(
                p.effects.animations[slots]
                    .iter()
                    .filter(|l| l.attached)
                    .count(),
                2
            );
        }
        let hist = &p.runtime.resources.motions.hit_history;
        assert!(hist.objects.is_empty() && hist.repeat_times.is_empty());
        assert_eq!(
            p.gunner_actions.random_shoot
                .as_ref()
                .unwrap()
                .timer
                .as_ref()
                .unwrap()
                .getEventMaxCount(),
            if mutate { 9 } else { 20 }
        );
    }
    Ok(())
}

/// 通过正式收包入口检查两种性别的地图边缘发射，超出原始 S4 允许范围、重复身份均拒绝。
#[test]
fn gunner_area_emission_map_edge() -> Result<()> {
    use dnf_protocol::peer::ObjectMessage;
    let a = archive()?;
    let path = "map/lorien/s2.map";
    let map = crate::world::CNRDMap::load(&a, path, &dnf_pvf::town::Map::parse(&a.read(path)?)?)?;
    for job in [2, 5] {
        let mut host = actor(&a, job, 0, 1, false)?;
        let mut peer = actor(&a, job, 0, 1, true)?;
        for p in [&mut host, &mut peer] {
            p.receive_state(&request(vec![1, 0, 100]))?;
            step(p, 11, false, &[])?;
        }
        let half_width = peer.runtime.skills.skills[&ID].static_data(4, None) / 2;
        assert!(half_width > 0);
        let mut shot = host.objects.instances.last_mut().context("missing area bullet")?
            .take_creation(passive_network(1)).context("missing area emission")?;
        shot.motion.position = [-half_width - 1, 100, 0];
        assert!(!peer.receive_object(ObjectMessage::Create(shot.clone()), 1, &map, &mut None)?);
        shot.motion.position[0] += 1;
        assert!(peer.receive_object(ObjectMessage::Create(shot.clone()), 1, &map, &mut None)?);
        assert_eq!(peer.objects.instances.last().unwrap().position(), shot.motion.position);
        assert!(!peer.receive_object(ObjectMessage::Create(shot), 1, &map, &mut None)?);
    }
    Ok(())
}

/// 同一创建通知只允许使用者的观察席安装一次，按真正发射时的枪型换模板。
#[test]
fn at_ranger_dance_peer() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 5, 0, 1, false)?;
    let mut observer = actor(&a, 5, 0, 1, true)?;
    let (_, chr) = dnf_pvf::character::Document::for_job(&a, 5)?;
    assert!(observer.receive_state(&request(vec![4, 0, 100])).is_err());
    assert!(observer.receive_state(&request(vec![1, 0])).is_err());
    let mut created = vec![];
    for (time, pose, offset, freq) in [(11, 1, 0, 100), (31, 3, 250, 1000)] {
        for actor in [&mut p, &mut observer] {
            if time == 31 {
                actor.change_weapon(&a, &chr, 4)?;
            }
            actor.receive_state(&request(vec![pose, offset, freq]))?;
            step(actor, time, false, &[])?;
        }
        assert!(
            observer
                .objects
                .instances
                .iter()
                .all(|o| !o.isMyControlObject())
        );
        let obj = p
            .objects
            .instances
            .last_mut()
            .context("missing area bullet")?;
        let packet = obj
            .take_creation(passive_network(1))
            .context("missing area emission")?;
        let mut bad = packet.clone();
        bad.owner[1] += 1;
        assert!(observer.receive_passive(bad).is_err());
        observer.receive_passive(packet.clone())?;
        assert!(observer.receive_passive(packet.clone()).is_err());
        let other = observer.objects.instances.last().unwrap();
        assert!(!other.isMyControlObject());
        assert_eq!(other.position(), obj.position());
        assert_eq!(other.network_identity(), Some(packet.identity));
        assert_eq!(other.animation_path(), obj.animation_path());
        assert_eq!(
            other.attack.as_ref().unwrap().damage_bonus,
            obj.attack.as_ref().unwrap().damage_bonus
        );
        created.push(obj.definition.index);
    }
    assert_eq!(created, [22001, 22013]);
    observer.leave_room_objects(32)?;
    observer.place_in_scene(0, 32, [300, 300])?;
    assert!(!observer.gunner_actions.random_shoot.as_ref().unwrap().active());
    assert!(observer.objects.instances.is_empty());
    Ok(())
}

/// 快捷键起手后只按 X，首次换姿势的 05 就应带上起手阶段的连按频率。
#[test]
fn gunner_first_pose_attack_rate() -> Result<()> {
    let a = archive()?;
    for job in [2, 5] {
        let mut p = actor(&a, job, 1, 1, false)?;
        step(&mut p, 1, true, &[])?;
        let rate = p.runtime.movement.animation_rate;
        let mut presses = 0;
        let mut changed = false;
        for dt in (8..1000).step_by(8) {
            let down = (dt - 8) % 120 < 40;
            let keys = if down { &[LogicalKey::Attack][..] } else { &[] };
            sample(&mut p, dt + 1, false, keys)?;
            let edge = (dt - 8) % 120 == 0;
            assert_eq!(p.runtime.checker.commands[p.runtime.bindings.attack].matched(), edge);
            presses += i32::from(edge);
            if let Some(q) = p.runtime.pending_request() {
                assert_eq!(q.state, CharacterState::for_job(GunnerState::RandomShoot));
                assert_eq!(q.arguments[2], presses * 1_000_000 / dt);
                p.apply_local_notifications()?;
                assert!(p.runtime.movement.animation_rate > rate);
                assert_eq!(p.usage.counted_skill_uses, 1);
                eprintln!("job={job} first pose={dt}ms presses={presses} rate={rate}→{}",
                    p.runtime.movement.animation_rate);
                changed = true;
                break;
            }
            p.apply_local_notifications()?;
        }
        assert!(changed);
    }
    Ok(())
}

/// 方向加 X 真指令启动，C 主动退场。受击与换房也不得再发弹或遗留霸体附层。
#[test]
fn at_ranger_dance_input() -> Result<()> {
    let a = archive()?;
    for event in [0, 1, 2, 3] {
        let mut p = actor(&a, 5, 0, 1, false)?;
        if event == 0 {
            use LogicalKey::*;
            for (t, keys) in [
                (1, &[Right][..]),
                (11, &[]),
                (21, &[Left]),
                (31, &[]),
                (41, &[Right]),
                (51, &[Right, Attack]),
            ] {
                sample(&mut p, t, false, keys)?;
                if t == 51 {
                    assert!(p.runtime.skills.skills[&ID].command_advantage);
                }
                p.apply_local_notifications()?;
            }
            // 945C75 完成优惠冷却后清除一次性标记。
            assert!(!p.runtime.skills.skills[&ID].command_advantage);
            assert!(p.runtime.skills.skills[&ID].isInCoolTime(51));
        } else {
            step(&mut p, 1, true, &[])?;
        }
        assert!(p.gunner_actions.random_shoot.as_ref().unwrap().active());
        step(&mut p, 61, false, &[])?;
        assert!(matches!(
            p.skill_shortcut(ID).0,
            crate::character::skill_use::SkillShortcut::InputOnly
        ));
        if event == 3 {
            let before = p.runtime.resources.motions.motion_snapshot().unwrap().frame;
            p.runtime.pause_for_hit(120)?;
            step(&mut p, 161, false, &[])?;
            assert_eq!(
                before,
                p.runtime.resources.motions.motion_snapshot().unwrap().frame
            );
            assert_eq!(
                p.gunner_actions.random_shoot
                    .as_ref()
                    .unwrap()
                    .timer
                    .as_ref()
                    .unwrap()
                    .count(),
                1
            );
        }
        match event {
            0 => step(&mut p, 71, false, &[LogicalKey::Jump])?,
            1 => p.receive_state(&StateRequest {
                state: CharacterState::Damage,
                arguments: vec![4, 2, 0, 0, 0],
                priority: 0,
                sent: true,
            })?,
            2 => p.leave_room_objects(71)?,
            _ => {
                p.runtime.hp.dead = true;
                p.runtime.hp.value = 0;
                p.receive_state(&StateRequest {
                    state: CharacterState::Dead,
                    arguments: vec![0],
                    priority: 3,
                    sent: false,
                })?;
            }
        }
        let d = p.gunner_actions.random_shoot.as_ref().unwrap();
        assert!(!d.active());
        assert!(
            p.effects.animations[d.slots.clone()]
                .iter()
                .all(|l| !l.attached)
        );
        assert!(
            p.runtime
                .resources
                .outputs
                .iter()
                .any(|o| matches!(o, ActionOutput::StopSoundGroup(18)))
        );
    }
    Ok(())
}

/// 使用与第六阶段相同的角色、时钟和正式收发入口回放双客户端实录。
mod captures {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/skill_architecture/jobs/random_shoot_capture_test.rs"
    ));
}
