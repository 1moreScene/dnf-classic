//! 真实角色技能使用、源对象、收包与发射回收。
use super::*;
use crate::{input::BindingInputContext, jobs::player::PlayerCharacter};
mod female;
mod launcher;
mod launcher_cross;
mod at_launcher_roster;
mod at_launcher_grenade;

/// 逐项比较原 5D11C0 和 5D0F18 计算出的两种身高、朝向与受阻分支。
#[test]
fn gunner_heavy_aerial_position() -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Evidence {
        positions: Vec<[i32; 7]>,
    }
    let data: Evidence = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/gunner-heavy.json"
    ))?)?;
    assert_eq!(data.positions.len(), 120);
    for [height, right, close, age, x, y, z] in data.positions {
        let [dx, dy, dz] = aerial_offset(close != 0, age, height);
        assert_eq!(
            [if right != 0 { dx } else { -dx }, dy, dz],
            [x, y, z],
            "t={age} h={height} close={close}"
        );
    }
    Ok(())
}

/// 对照原 +4BC 接收到的 30 组动画速率。射击期与 BBQ 的拔枪不再附加攻速。
#[test]
fn gunner_heavy_draw_rates() -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Evidence {
        draw_rates: Vec<[i32; 5]>,
    }
    let data: Evidence = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/gunner-heavy.json"
    ))?)?;
    assert_eq!(data.draw_rates.len(), 30);
    for [id, phase, speed, duration, expected] in data.draw_rates {
        let actual = match (id, phase) {
            (GATLING, 0) => draw_rate(duration, 200, speed),
            (FLAME, 0) => draw_rate(duration, 400, speed),
            _ => 1000,
        };
        assert_eq!(actual, expected, "{id} {phase} {speed}");
    }
    Ok(())
}

/// 原 13 回调和 5D1114 的 72 组样本同时覆盖未绑定、失效、STUCK、双击和左右朝向。
#[test]
fn gunner_heavy_contact_offsets() -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Evidence {
        contact_offsets: Vec<[i32; 8]>,
    }
    let data: Evidence = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/pvf-script/evidence/gunner-heavy.json"
    ))?)?;
    assert_eq!(data.contact_offsets.len(), 72);
    for [right, active, flags, stuck, at, now, dx, dz] in data.contact_offsets {
        let hit = (active != 0 && flags != 0).then_some(at);
        let shift = impact_offset(hit, now);
        let x = if right == 0 { -shift } else { shift };
        assert_eq!([x, shift], [dx, dz], "STUCK={stuck} at={at} t={now}");
    }
    Ok(())
}

/// 男枪原有用例沿用相同职业参数。
fn player(a: &Archive) -> Result<PlayerCharacter> {
    player_for(a, 2)
}
/// 两个职业分别从其 CHR、SKL 装配，女枪使用转职前学习表。
fn player_for(a: &Archive, job: u8) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job, [300., 300., 0.], 0, 0, 60, u8::from(job == 2))?;
    p.runtime.network_identity = Some([0x111, 10000]);
    p.objects
        .install_scene([0x111, 10000], false, Arc::from([]));
    p.install_skills(a, &[[4, 5], [12, 5], [13, 5], [14, 5], [16, 1], [25, 1]])?;
    p.update(0, &Default::default(), None)?;
    p.particles.quality = 2;
    Ok(p)
}
/// 真实快捷栏按下和松开驱动命令检测，随后照常接收 19、05。
fn frame(p: &mut PlayerCharacter, t: i32, down: bool) -> Result<()> {
    directed_update(p, t, down, false)?;
    p.apply_local_notifications()
}

/// 保留角色绑定的真实上方向键，验证格林机枪的 1A 通知。
fn directed_update(p: &mut PlayerCharacter, t: i32, down: bool, up: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    let bindings = &p.skill_environment.bindings;
    keys.primary.set_key(bindings.keys[&0].key, up);
    keys.primary
        .set_key(p.skill_environment.bindings.shortcuts[0], down);
    let held = p
        .skill_environment
        .bindings
        .sample(&mut keys, &mut p.runtime, true);
    p.update(t, &held, None)
}
/// 接收方只靠 05 进入动作，不能在接到创建包前发出自己的静止火焰或运动对象。
fn peer_stage(p: &mut PlayerCharacter, skill: i32, phase: i32) -> Result<()> {
    p.receive_state(&StateRequest {
        state: state(),
        arguments: vec![skill, phase],
        priority: 0,
        sent: true,
    })?;
    Ok(())
}

/// 方向通知只在格林机枪生效。喷火器只接收来源正确的一份静止创建。
#[test]
fn gunner_heavy_peer_effects() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut peer = player(&a)?;
    peer.runtime.controlling = false;
    peer.objects
        .install_scene([0x111, 10000], true, Arc::from([]));
    let owner = peer.runtime.network_identity.unwrap();
    let direction = |d| SkillEffectPacket {
        identity: owner,
        skill: 12,
        data: [d],
    };
    assert!(!peer.receive_skill_effect(direction(2))?);
    peer_stage(&mut peer, GATLING, 0)?;
    assert!(!peer.receive_skill_effect(direction(0))?);
    assert!(peer.receive_skill_effect(direction(2))?);
    peer_stage(&mut peer, GATLING, 1)?;
    assert!(
        peer.effects
            .animations
            .iter()
            .any(|l| l.attached && l.path.ends_with("/uprapid2b.ani"))
    );
    assert!(peer.receive_skill_effect(direction(1))?);
    assert!(
        peer.effects
            .animations
            .iter()
            .any(|l| l.attached && l.path.ends_with("/frontrapid2b.ani"))
    );
    peer_stage(&mut peer, GATLING, 1)?;
    assert!(!peer.receive_skill_effect(direction(2))?);
    peer_stage(&mut peer, FLAME, 0)?;
    peer_stage(&mut peer, FLAME, 1)?;
    assert!(peer.objects.instances.is_empty());
    let right = peer.runtime.resources.facing == MovementDirection::Right;
    let make = |index| StationaryObjectPacket {
        owner: Some(owner),
        identity: [passive_network(2), index],
        index: 22201,
        parameter: 0,
        direction: right.into(),
        position: [if right { 461 } else { 139 }, 300, 78],
        data: [],
    };
    assert!(!peer.receive_gunner_stationary(make(7), 1)?);
    assert!(peer.receive_gunner_stationary(make(7), 2)?);
    assert!(!peer.receive_gunner_stationary(make(7), 2)?);
    assert!(!peer.receive_gunner_stationary(make(8), 2)?);
    let o = &peer.objects.instances[0];
    assert_eq!(o.network_identity(), Some([passive_network(2), 7]));
    assert_eq!(o.attack.as_ref().unwrap().damage_bonus, 39 - 100);
    assert_eq!(o.attached.len(), 1);
    Ok(())
}
/// 拔枪时输入方向，射击的第一帧按攻击完成原指令，不能漏掉这次连按或重复扣费。
#[test]
fn gunner_heavy_first_firing_command() -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for job in [2, 5] {
        let mut p = player_for(&a, job)?;
        let entries = &mut p.runtime.skill_input.entries;
        let pos = entries.iter().position(|s| *s == Some(GATLING)).unwrap();
        entries.swap(0, pos);
        frame(&mut p, 1, true)?;
        let mut device = BindingInputContext::default();
        let b = &p.skill_environment.bindings;
        let [down,right,attack] = [LogicalKey::Down, LogicalKey::Right, LogicalKey::Attack]
            .map(|k| b.keys[&(k as i32)].key);
        let mp = p.usage.mp.value;
        let mut fired = false;
        for now in (11..501).step_by(10) {
            device.primary.set_key(down, now == 11);
            device.primary.set_key(right, now == 31);
            device.primary.set_key(attack, fired);
            let held = p.skill_environment.bindings.sample(&mut device, &mut p.runtime, true);
            p.update(now, &held, None)?;
            if fired {
                let r = &p.runtime;
                let cmd = r.skills.skills[&GATLING].command_bindings.commands[0];
                assert!(r.checker.commands[cmd].matched(), "job={job} t={now}");
                assert_eq!(p.usage.mp.value, mp);
                break;
            }
            fired = p.runtime.pending_request().is_some_and(|q| q.arguments == [GATLING, 1]);
            p.apply_local_notifications()?;
        }
        assert!(fired);
    }
    Ok(())
}

/// 702A7B 同时开启攻击、跳跃与 12。只按一次 X 也应越过原来一秒的自动收招点。
#[test]
fn gunner_heavy_gatling_first_attack() -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for job in [2, 5] {
        let mut p = player_for(&a, job)?;
        let slots = &mut p.runtime.skill_input.entries;
        let pos = slots.iter().position(|s| *s == Some(GATLING)).unwrap();
        slots.swap(0, pos);
        frame(&mut p, 1, true)?;
        let mut device = BindingInputContext::default();
        let [attack, jump] = [LogicalKey::Attack, LogicalKey::Jump]
            .map(|k| p.skill_environment.bindings.keys[&(k as i32)].key);
        let mut start = None;
        let mut stopped = false;
        for now in (11..2000).step_by(10) {
            let age = start.map(|t| now - t);
            device.primary.set_key(attack, age == Some(10));
            device.primary.set_key(jump, age == Some(1010));
            let held = p.skill_environment.bindings.sample(&mut device, &mut p.runtime, true);
            p.update(now, &held, None)?;
            if let Some(age) = age {
                let r = &p.runtime;
                assert_eq!(r.action.first_state_argument, Some(GATLING));
                assert_eq!(r.checker.commands[r.bindings.attack].matched(), age == 10);
                assert_eq!(r.checker.commands[r.bindings.jump].matched(), age == 1010);
                assert_eq!(r.pending_request().is_some(), age == 1010, "job={job} age={age}");
                if age == 1010 {
                    stopped = true;
                    p.apply_local_notifications()?;
                    assert!(!p.runtime.checker.commands[p.runtime.bindings.attack].enabled);
                    break;
                }
            } else if p.runtime.pending_request().is_some_and(|q| q.arguments == [GATLING, 1]) {
                start = Some(now);
            } else {
                assert!(!p.runtime.skills.skills[&GATLING].enabled_for_state);
            }
            p.apply_local_notifications()?;
        }
        assert!(stopped);
        assert_eq!(p.usage.counted_skill_uses, 1);
    }
    Ok(())
}

/// 普通与方向分支共用经 PTL 取样的 15，不因换向或重新进入站立而立刻删除子弹。
#[test]
fn gunner_heavy_gatling() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut local = player(&a)?;
    let mut remote = player(&a)?;
    remote.runtime.controlling = false;
    remote
        .objects
        .install_scene([0x111, 10000], true, Arc::from([]));
    local.runtime.skill_input.entries[0] = Some(GATLING);
    let mp = local.usage.mp.value;
    frame(&mut local, 1, true)?;
    assert_eq!(local.runtime.action.state, state());
    assert!(local.usage.mp.value < mp);
    peer_stage(&mut remote, GATLING, 0)?;
    let mut shots = 0;
    let mut saw_shell = false;
    let mut remote_entered = false;
    for t in (11..3001).step_by(10) {
        frame(&mut local, t, t % 300 == 1)?;
        for o in &mut local.objects.instances {
            if let Some(packet) = o.take_creation(0x111) {
                if !remote_entered {
                    peer_stage(&mut remote, GATLING, 1)?;
                    remote_entered = true;
                }
                assert_eq!(packet.index, 22200);
                remote.receive_passive(packet)?;
                let peer = remote.objects.instances.last().unwrap();
                assert_eq!(peer.motion.spawn.rotation, o.motion.spawn.rotation);
                assert_eq!(peer.attack.as_ref().unwrap().damage_bonus, 29 - 100);
                assert_eq!(
                    peer.attack.as_ref().unwrap().damage,
                    o.attack.as_ref().unwrap().damage
                );
                shots += 1;
            }
        }
        local.objects.advance(t, local.runtime.position(), true)?;
        local.advance_particles(&a)?;
        saw_shell |= !local.particles.particles.is_empty();
    }
    assert_eq!(shots, 14);
    assert!(saw_shell);
    assert_eq!(local.runtime.action.state, CharacterState::Standing);
    local
        .objects
        .advance(6000, local.runtime.position(), true)?;
    local.particles.advance(&a, &mut local.objects, 6000)?;
    assert!(local.objects.instances.is_empty() && local.particles.particles.is_empty());
    assert!(
        !local
            .effects
            .animations
            .iter()
            .any(|e| e.attached && e.path.contains("gatling"))
    );
    Ok(())
}
/// 提前松键、自行到期和换动作打断都只能生成一个 22201，末段结束后没有常驻体或循环声音。
#[test]
fn gunner_heavy_flame() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for release in [500, 1600, 5000] {
        let mut p = player(&a)?;
        p.runtime.skill_input.entries[0] = Some(FLAME);
        let mut phases = BTreeSet::new();
        let mut active = 0;
        let mut created = BTreeSet::new();
        for t in (1..5201).step_by(10) {
            frame(&mut p, t, t <= release)?;
            if release == 1600 && t == 1201 {
                p.receive_state(&StateRequest {
                    state: CharacterState::Standing,
                    arguments: vec![],
                    priority: 1,
                    sent: true,
                })?;
            }
            p.objects.advance(t, p.runtime.position(), true)?;
            for o in &p.objects.instances {
                assert_eq!(o.definition.index, 22201);
                created.insert(o.id);
                phases.insert(o.animation_path().to_owned());
                if !o.attack_boxes().is_empty() {
                    active += 1;
                }
            }
        }
        assert_eq!(created.len(), 1);
        assert!(phases.iter().any(|p| p.ends_with("/fire_start.ani")));
        assert!(phases.iter().any(|p| p.ends_with("/fire_end.ani")));
        if release == 5000 {
            assert!(
                phases.iter().any(|p| p.ends_with("/fire_loop.ani")) && active > 0,
                "{phases:?} {active}"
            );
        }
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
        assert!(p.objects.instances.is_empty());
        assert_eq!(
            p.runtime
                .resources
                .outputs
                .iter()
                .filter(|e| matches!(e, ActionOutput::StopSoundGroup(19)))
                .count(),
            1
        );
    }
    Ok(())
}
/// 未命中时膝撞自行结束，命中后只有已确认的组合身份能消费每颗空中子弹。
#[test]
fn gunner_heavy_bbq() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for (confirm, close) in [(true, false), (true, true), (false, false)] {
        let mut p = player(&a)?;
        p.runtime.skill_input.entries[0] = Some(BBQ);
        frame(&mut p, 1, true)?;
        assert_eq!(
            p.runtime.action.state.job::<GunnerState>(),
            Some(GunnerState::AerialKnee)
        );
        let target = [0x211, 7];
        let k = crate::action::Key::Monster(target);
        if confirm {
            p.grab_contact(
                target,
                crate::collision::CollisionBox {
                    origin: [0.; 3],
                    size: [0.; 3],
                },
            );
            assert_eq!(
                p.runtime.pending_request().unwrap().arguments,
                [14, 0x211, 7]
            );
            p.apply_local_notifications()?;
            assert_eq!(p.grab_target(), Some(GetObjectId(target)));
            let at = p.runtime.resources.now_ms;
            let pos = p.grab_position(target, [0; 3], 85).unwrap();
            p.grab_impact(GetObjectId([0x211, 8]), at);
            assert_eq!(p.grab_position(target, [0; 3], 85), Some(pos));
            p.grab_impact(GetObjectId(target), at);
            let right = p.runtime.resources.facing == MovementDirection::Right;
            let x = pos[0] + if right { 3 } else { -3 };
            assert_eq!(
                p.grab_position(target, [0; 3], 85),
                Some([x, pos[1], pos[2] + 3])
            );
            if close {
                // 只有一列的地图，前方 214 必然超出边界。
                let map = crate::world::CNRDMap {
                    tiles: vec![vec![[0; 14]; 32]],
                    extended_tiles: vec![],
                    virtual_movable_area: vec![],
                    passive_objects: vec![],
                };
                p.check_grab_wall(
                    GetObjectId(target),
                    &map,
                    crate::world::CollisionFootprint {
                        position: [0; 3],
                        width: 18,
                        depth: 12,
                        team: 2,
                        bounded_by_map: true,
                    },
                    0,
                );
            }
        }
        let mut hits = 0;
        for t in (11..3501).step_by(10) {
            frame(&mut p, t, false)?;
            p.objects.advance(t, p.runtime.position(), true)?;
            for o in &mut p.objects.instances {
                assert_eq!(o.definition.index, 22217);
                if o.has_native_contact_for(k) {
                    assert!(!o.accepts_native_contact(crate::action::Key::Monster([0x211, 8])));
                    assert!(o.take_native_contact_for(k).is_some());
                    assert!(o.take_native_contact_for(k).is_none());
                    o.finish_native_contact_attempt()?;
                    hits += 1;
                }
            }
        }
        assert_eq!(hits, if confirm { 10 } else { 0 });
        assert_eq!(
            p.runtime
                .resources
                .outputs
                .iter()
                .filter(|s| matches!(s, ActionOutput::SoundResource(t) if t=="BBQ_STUCK"))
                .count(),
            usize::from(close)
        );
        assert!(p.objects.effects.is_empty());
        assert!(p.objects.instances.is_empty());
        assert_eq!(p.grab_target(), None);
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 穿戴五类真实 EQU，沿用角色的安装顺序，检查 CHR、LAY、攻速、技能等级和最终攻击副本。
#[test]
fn gunner_heavy_five_weapons() -> Result<()> {
    five_weapons(2)
}

/// 五件原件同时声明了 [gunner] 和 [at gunner]，须分别从当前职业的技能和穿戴表取得加成。
#[test]
fn gunner_heavy_female_five_weapons() -> Result<()> {
    five_weapons(5)
}

/// 检查各职业实际装备的攻击属性、动作时钟、命中与回收。
fn five_weapons(job: u8) -> Result<()> {
    use crate::character::{equipment::EquipmentRules, weapon::GunnerWeapon};
    use crate::combat::damage::AttackerDamageProperties;
    use dnf_protocol::player::EquippedItem;
    use dnf_pvf::{character::Document, equipment::Catalog};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let (_, doc) = Document::for_job(&a, job)?;
    let catalog = Catalog::load_runtime(&a)?;
    let rules = EquipmentRules::load(&a)?;
    let mut rates = BTreeSet::new();
    let mut full_rates = BTreeSet::new();
    let mut powers = BTreeSet::new();
    for (kind, weapon, levels) in [
        (GunnerWeapon::Revolver, 31032, [5, 5, 6]),
        (GunnerWeapon::AutomaticPistol, 31345, [6, 5, 5]),
        (GunnerWeapon::Rifle, 31935, [5, 6, 5]),
        (GunnerWeapon::HandCannon, 32232, [5, 6, 5]),
        (GunnerWeapon::Bowgun, 31631, [7, 5, 5]),
    ] {
        let worn = EquippedItem {
            slot: 9,
            id: weapon,
            durability: 1,
            look: weapon,
            additional: 0,
            attribute: 0,
            enchant: 0,
            enhance_type: 0,
            enhance_value: 0,
            avatar_sockets: vec![],
        };
        let mut p = player_for(&a, job)?;
        let mut gear = rules.collect(&a, &catalog, job, std::slice::from_ref(&worn))?;
        gear.install_modifiers(&mut p.skill_environment.modifier);
        p.install_skills_with_equipment(
            &a,
            &[[4, 5], [12, 5], [13, 5], [14, 5], [16, 1], [25, 1]],
            &gear.common.skills,
        )?;
        gear.refresh_mastery(&mut p)?;
        gear.apply(&mut p.runtime.attributes)?;
        p.change_weapon(&a, &doc, gear.weapon_index()?)?;
        gear.install_attacks(&mut p.runtime.resources);
        gear.install_motion_layers(&a, &catalog, &mut p.runtime.resources)?;
        EquipmentRules::install_worn_weapon_data(&catalog, &[worn], &mut p)?;
        p.refresh_attributes()?;
        assert_eq!(p.getWeaponSubType(), i32::from(kind));
        let speed = p.runtime.resources.attributes.jump_attack_speed;
        rates.insert(speed);
        full_rates.insert(p.runtime.resources.attributes.attack_speed);
        let source = AttackerDamageProperties::from_attack_source(&p.runtime, None)?;
        powers.insert(source.weapon_attack[0] as i32);
        let mut t = 1;
        for (id, level) in [GATLING, FLAME, BBQ].into_iter().zip(levels) {
            assert_eq!(p.runtime.skills.skills[&id].level, level, "{weapon} {id}");
            p.runtime.skill_input.entries[0] = Some(id);
            frame(&mut p, t, true)?;
            let (motion, body) = p.runtime.resources.motions.getCurrentAnimation().unwrap();
            if id == BBQ {
                assert_eq!(motion.index, 11);
                p.grab_contact(
                    [0x211, 7],
                    crate::collision::CollisionBox {
                        origin: [0.; 3],
                        size: [0.; 3],
                    },
                );
                p.apply_local_notifications()?;
            } else {
                assert_eq!(motion.index, 19);
                let duration = body.clip.duration_ms();
                let draw = if id == FLAME { 400 } else { 200 };
                assert_eq!(
                    p.runtime.movement.animation_rate,
                    draw_rate(duration, draw, speed)
                );
            }
            let mut seen = BTreeSet::new();
            let start = t;
            let mut draw_bbq = false;
            for dt in (10..=5000).step_by(10) {
                t = start + dt;
                frame(&mut p, t, id == FLAME || id == GATLING && dt % 300 == 0)?;
                let (motion, _) = p.runtime.resources.motions.getCurrentAnimation().unwrap();
                if id == BBQ && motion.index == 23 {
                    draw_bbq = true;
                    assert_eq!(p.runtime.movement.animation_rate, 1000);
                }
                p.objects.advance(t, p.runtime.position(), true)?;
                for o in &mut p.objects.instances {
                    let (index, power, percent, fixed) = match (id, level) {
                        (GATLING, 5) => (22200, 50, 29, 57),
                        (GATLING, 6) => (22200, 50, 30, 65),
                        (GATLING, 7) => (22200, 50, 32, 74),
                        (FLAME, 5) => (22201, 1000, 39, 114),
                        (FLAME, 6) => (22201, 1000, 40, 127),
                        (BBQ, 5) => (22217, 1000, 48, 143),
                        (BBQ, 6) => (22217, 1000, 51, 159),
                        _ => unreachable!(),
                    };
                    assert_eq!(o.definition.index, index);
                    assert_eq!(o.piercing_power, Some(power));
                    let atk = o.attack.as_ref().unwrap();
                    assert!(atk.weapon_damage_apply);
                    assert!(o.inherited_attack.is_some());
                    let projectile =
                        AttackerDamageProperties::from_attack_source(&p.runtime, Some(o))?;
                    assert_eq!(projectile.weapon_attack, source.weapon_attack);
                    assert_eq!(atk.damage_bonus, percent - 100);
                    assert_eq!(atk.damage, (fixed * 100 / percent) as f32);
                    seen.insert(o.id);
                    if o.has_native_contact_for(crate::action::Key::Monster([0x211, 7])) {
                        o.finish_native_contact_attempt()?;
                    }
                }
                if p.runtime.action.state == CharacterState::Standing
                    && p.objects.instances.is_empty()
                {
                    break;
                }
            }
            assert_eq!(draw_bbq, id == BBQ);
            assert_eq!(
                seen.len(),
                match id {
                    GATLING => 14,
                    FLAME => 1,
                    _ => 10,
                },
                "{weapon} {id}"
            );
            assert!(p.objects.instances.is_empty());
            assert_eq!(p.runtime.action.state, CharacterState::Standing);
            t += 10;
        }
    }
    // 70F423、70F45F 调 +4C8(3) 扣回武器自身攻速。只有 703070 等读取完整攻速。
    assert!(full_rates.len() > 1);
    assert_eq!(rates.len(), 1);
    assert!(powers.len() > 1);
    Ok(())
}
