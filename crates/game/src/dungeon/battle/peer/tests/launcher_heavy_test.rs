//! 通过原始输入、15 和真实怪物的 13 触发附着与爆炸，接收端没有本地发射时钟。
use super::*;
use crate::{
    character::{
        StateRequest, input::LogicalKey, movement::MovementDirection, state::CharacterState,
    },
    input::BindingInputContext,
};
use dnf_protocol::peer::{
    CHANGE_SKILL_EFFECT, CREATE_PASSIVE_OBJECT, DESTROY_OBJECT, DestroyObjectPacket, HIT,
    HitPacket, ObjectMessage, PassiveObjectPacket, SET_MASTER, SET_STATE, SetStatePacket,
    SkillEffectPacket, StationaryObjectPacket,
};

/// 源和怪物分属两席。对首次攻击及子物件的每个 13 都再送一次，统计同一怪物实际伤害报告。
fn play(skill: u8, seat: u8) -> Result<()> {
    play_job(skill, seat, 2, 2)
}

/// 女漫游使用偷学的 40，22203 直击后每个 22262 都要按同一个目标核对两端伤害。
#[test]
fn at_ranger_steyr_monster() -> Result<()> {
    play_job(40, 0, 5, 1)?;
    play_job(40, 1, 5, 1)
}

/// 怪物、控制权及帧推进共用，职业决定装载的技能数据和子物件。
fn play_job(skill: u8, seat: u8, job: u8, growth: u8) -> Result<()> {
    let (a, maps) = antberr_archive();
    let (room, mut source, party) = placement_with_maps(a, maps, 3, 0, 1)?;
    let mut target = Battle::load(a, maps, &room, false, 0)?;
    let (caster, victim) = if seat == 0 { (11, 22) } else { (22, 11) };
    source.install_control(caster, Some(party.clone()), 0);
    target.install_control(victim, Some(party), 0);
    for scene in [&mut source, &mut target] {
        let m = &mut scene.monsters[0];
        m.next_think = 10000;
        m.hp = 1000000;
        m.set_master(Some(victim), 0);
    }
    let monster = source.monsters[0].identity();
    let [x, y, _] = source.monsters[0].position();
    let right = x >= 450;
    let point = [(x + if right { -218 } else { 218 }) as f32, y as f32, 0.];
    let make = |control: bool| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(a, job, point, 3, 0, 60, growth)?;
        p.runtime.network_identity = Some([0x111, caster]);
        p.skill_environment.network_identity = p.runtime.network_identity;
        p.runtime.controlling = control;
        p.objects
            .install_scene([0x111, caster], !control, [].into());
        p.install_skills(a, &[[skill, 3]])?;
        p.runtime.skill_input.entries[0] = Some(i32::from(skill));
        p.update(0, &Default::default(), None)?;
        p.runtime.damage.clock = || 0;
        p.runtime.resources.facing = if right {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        Ok(p)
    };
    let (mut p, mut peer) = (make(true)?, make(false)?);
    let mut receiver = PlayerCharacter::load_job(a, 0, point, 0, 0, 60, 0)?;
    receiver.runtime.network_identity = Some([0x111, victim]);
    let mut keys = BindingInputContext::default();
    let mut ids = std::collections::BTreeMap::new();
    let mut attacks = Vec::new();
    let (main, child) = if skill == 40 {
        (22203, if job == 5 { 22262 } else { 22218 })
    } else {
        (22238, 22239)
    };
    let blasts = if skill == 40 {
        p.runtime.skills.skills[&40].static_data(6, None) as usize
    } else {
        1
    };
    assert!(blasts > 0);
    let expected: Vec<_> = std::iter::once(main).chain(std::iter::repeat_n(child, blasts)).collect();
    for now in (1..=5001).step_by(10) {
        let b = &p.skill_environment.bindings;
        keys.primary
            .set_key(b.shortcuts[0], now == 1 || skill == 73 && now < 2200);
        keys.primary
            .set_key(b.keys[&(LogicalKey::Down as i32)].key, skill == 73);
        let held = p
            .skill_environment
            .bindings
            .sample(&mut keys, &mut p.runtime, true);
        p.update(now, &held, None)?;
        peer.update(now, &Default::default(), None)?;
        let mut wire = vec![];
        p.apply_notifications(Some(&mut wire))?;
        p.objects.publish_creations(seat, &mut wire)?;
        for m in wire.drain(..) {
            match m.opcode {
                SET_STATE => {
                    let s = SetStatePacket::decode_body(&m.body)?;
                    assert_eq!(s.network_id, 0x111);
                    peer.receive_state(&StateRequest {
                        state: CharacterState::from_native(s.state.into()),
                        arguments: s.arguments,
                        priority: 0,
                        sent: true,
                    })?;
                }
                CHANGE_SKILL_EFFECT => assert!(
                    peer.receive_cannon_release(SkillEffectPacket::<4>::decode_body(&m.body)?)
                ),
                CREATE_PASSIVE_OBJECT if ids.is_empty() && skill == 40 => {
                    let shot = PassiveObjectPacket::<dnf_protocol::peer::ParticleMovement>::decode_particle(&m.body)?;
                    assert_eq!(shot.index, main);
                    ids.insert(shot.identity, main);
                    assert!(peer.receive_steyr_projectile(shot, seat)?);
                }
                CREATE_PASSIVE_OBJECT if ids.is_empty() => {
                    let shot = PassiveObjectPacket::decode_body(&m.body)?;
                    assert_eq!(shot.index, main);
                    ids.insert(shot.identity, main);
                    peer.receive_passive(shot)?;
                }
                CREATE_PASSIVE_OBJECT if skill == 40 => {
                    let blast = StationaryObjectPacket::<36>::decode_body(&m.body)?;
                    assert_eq!(blast.index, child);
                    ids.insert(blast.identity, child);
                    assert!(peer.receive_steyr_explosion(blast, seat, now)?);
                }
                CREATE_PASSIVE_OBJECT => {
                    let blast = StationaryObjectPacket::<4>::decode_body(&m.body)?;
                    assert_eq!(blast.index, child);
                    ids.insert(blast.identity, child);
                    assert!(peer.receive_cannon_explosion(blast, seat, now)?);
                }
                _ => {}
            }
        }
        if ids.is_empty() {
            continue;
        }
        p.runtime.attributes.stuck_on_attack = -1000.;
        source.update(&mut p, &room.collision, now, &[&receiver])?;
        source.collect_peer([0x111, caster], [0; 2], now, &mut wire)?;
        p.objects.publish_removals(&mut wire)?;
        for m in wire {
            match m.opcode {
                SET_MASTER if m.kind == 2 => {
                    // 501BB0 满两秒后由房主重选，长按加农炮可能在命中前产生 06。
                    let Some(ObjectMessage::SetMaster { object, actor }) =
                        ObjectMessage::decode(&m, [0; 2], [0x111, caster], |_| None)?
                    else {
                        anyhow::bail!("控制权消息缺少目标")
                    };
                    if object == monster {
                        assert!(target.receive_master(caster, object, actor));
                        assert!(!target.receive_master(caster, object, actor));
                    }
                }
                HIT => {
                    let hit = HitPacket::decode_body(&m.body)?;
                    if hit.target != monster {
                        continue;
                    }
                    let Some(&index) = ids.get(&hit.attacker) else {
                        continue;
                    };
                    assert!(!hit.stuck);
                    assert_eq!(source.monsters[0].master(), target.monsters[0].master());
                    assert!(target.receive_hit(&mut peer, hit.clone())?);
                    assert!(!target.receive_hit(&mut peer, hit)?);
                    attacks.push(index);
                }
                DESTROY_OBJECT => {
                    let id = DestroyObjectPacket::decode_body(&m.body)?.0;
                    if ids.contains_key(&id) {
                        peer.objects.receive_destroy(id)?;
                    }
                }
                _ => {}
            }
        }
        if attacks.iter().filter(|&&id| id == child).count() == blasts {
            break;
        }
    }
    assert!(
        attacks.contains(&child),
        "skill={skill} seat={seat} monster={x},{y} ids={ids:?} hits={attacks:?}"
    );
    if skill == 40 {
        assert_eq!(attacks, expected);
    }
    // 按 06 后的实际归属核对两席。仅控制席发出伤害报告，另一席等待生命值同步。
    let (controller, mirror) = if source.monsters[0].master() == Some(caster) {
        (&mut source, &mut target)
    } else {
        (&mut target, &mut source)
    };
    assert_eq!(mirror.monsters[0].hp, 1000000);
    assert!(mirror.monsters[0].take_damage_reports().is_empty());
    assert!(controller.monsters[0].hp < 1000000);
    // 满蓄的 CannonBallFullCharge.atk 只提交接触 13，没有 weapon damage apply。
    // CannonBallExplosion.atk 才结算，反坦克炮的直击和每次引爆各有一份伤害。
    let reports = controller.monsters[0].take_damage_reports();
    let sources = reports.iter().map(|r| ids[&r.attacker]).collect::<Vec<_>>();
    if skill == 73 {
        assert_eq!(sources, [child]);
    } else {
        assert_eq!(sources, expected);
    }
    assert!(reports.iter().all(|r| r.target == monster && r.applied > 0));
    assert_eq!(reports.iter().map(|r| r.applied).sum::<i32>(), 1000000 - controller.monsters[0].hp);
    Ok(())
}

/// 22203 命中才能产生 22218，指定受体沿用首个 13 的身份。
#[test]
fn gunner_launcher_steyr_monster() -> Result<()> {
    play(40, 0)?;
    play(40, 1)
}

/// 22238 满蓄后只允许一个 22239。下射在受体或地面上触发。
#[test]
fn gunner_launcher_cannon_monster() -> Result<()> {
    play(73, 0)?;
    play(73, 1)
}
