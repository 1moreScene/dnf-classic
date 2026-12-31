//! 第二脊椎普通选招及控制端实际发包。接收席按线上顺序处理每个可靠消息。
use super::spine::{catalog, fixture};
use super::*;

/// 保留本轮的实际 05h、15h、16h 与销毁记录，避免把仅在本机换动作用作同步成功的依据。
#[derive(Default)]
struct Trace {
    states: Vec<(u8, Vec<i32>)>,
    created: Vec<u16>,
    summoned: Vec<u16>,
    removed: Vec<[u16; 2]>,
}

impl Trace {
    /// 经过 NUDP 编解码和重复投递。04h 用接收端上次记录解增量，15h 用真实发射者与状态验收。
    fn relay(
        &mut self,
        host: &mut Battle,
        peer: &mut Battle,
        room: &Room,
        a: &PlayerCharacter,
        b: &PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let map = &room.collision;
        let pvf = &catalog().0;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], now, &mut out)?;
        if out.is_empty() {
            return Ok(());
        }
        for msg in transfer(0, out)? {
            let accepted = match msg.opcode {
                MONSTER_TARGET => peer.receive_monster_target(
                    11,
                    MonsterTargetPacket::decode_body(&msg.body)?,
                    &[a, b],
                    now,
                ),
                MONSTER_AI_CONDITION => {
                    let rows = MonsterAICondition::decode_body(&msg.body)?;
                    peer.receive_monster_ai_condition(11, &rows);
                    // 06 重送基准时相同条件不会引发第二次变更，仍需确认每个实例的归属与两列。
                    rows.iter().all(|r| {
                        peer.monsters.iter().any(|m| {
                            m.identity() == r.object
                                && m.master() == Some(11)
                                && m.ai_condition() == Some([r.hp, r.allies])
                        })
                    })
                }
                MONSTER_ARMOR => {
                    peer.receive_monster_armor(11, MonsterArmorPacket::decode_body(&msg.body)?, now)
                }
                CREATE_PASSIVE_OBJECT => {
                    let header = PassiveObjectHeader::decode(&msg.body)?;
                    self.created.push(header.index);
                    match header.index {
                        30034 => {
                            let shot = PassiveObjectPacket::<ParticleMovement>::decode_particle(
                                &msg.body,
                            )?;
                            let ok = peer.receive_native_throw(11, &shot, map, now)?;
                            assert!(!peer.receive_native_throw(11, &shot, map, now)?);
                            ok
                        }
                        30035 => {
                            peer.receive_impact(
                                11,
                                &StationaryObjectPacket::<0>::decode_body(&msg.body)?,
                                now,
                            )? == Some(true)
                        }
                        48029 | 30036 => {
                            let p = StationaryObjectPacket::<0>::decode_body(&msg.body)?;
                            let ok = peer.receive_laser(11, &p, map, now)?;
                            assert!(!peer.receive_laser(11, &p, map, now)?);
                            ok
                        }
                        48024 => peer.receive_native_monster_circle(
                            pvf,
                            11,
                            &StationaryObjectPacket::<10>::decode_body(&msg.body)?,
                            now,
                        )?,
                        _ => panic!("未知物件 {}", header.index),
                    }
                }
                SUMMON_MONSTER => {
                    let p = SummonPacket::decode_body(&msg.body)?;
                    self.summoned.extend(p.monsters.iter().map(|v| v.index));
                    let ok = peer.receive_summon(pvf, map, a, p.clone(), now)?;
                    assert!(!peer.receive_summon(pvf, map, a, p, now)?);
                    ok
                }
                DESTROY_OBJECT => {
                    let id = DestroyObjectPacket::decode_body(&msg.body)?.0;
                    self.removed.push(id);
                    peer.remove_monster_circle(11, id)
                        || peer.receive_object(11, ObjectMessage::Destroy(id), map)?
                }
                _ => {
                    let p =
                        ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |key| peer.motion(key))?
                            .context("未处理的脊椎消息")?;
                    if let ObjectMessage::State(ref s) = p {
                        self.states.push((s.state, s.arguments.clone()));
                    }
                    peer.receive_object(11, p, map)?
                }
            };
            assert!(
                accepted,
                "{} t={now} opcode={:x} body={:?} 主控={:?} {:?} 观察={:?} {:?}",
                host.monsters[0].info.monster_index,
                msg.opcode,
                msg.body,
                host.monsters[0].state,
                host.monsters[0].position(),
                peer.monsters[0].state,
                peer.monsters[0].position()
            );
        }
        Ok(())
    }
}

/// 取原摆放、原生控制权和双席角色。保留原始索敌、好战度、权重、间隔和冷却。
fn pair(map: u16, row: u8) -> Result<(Room, Battle, Battle, PlayerCharacter, PlayerCharacter)> {
    let (pvf, mut room, _, party) = fixture(map, row, 37)?;
    room.monster_difficulty.dungeon_index = Some(26);
    let mut host = Battle::load(pvf, &catalog().1, &room, false, 0)?;
    let mut peer = Battle::load(pvf, &catalog().1, &room, false, 0)?;
    host.install_control(11, Some(party), 0);
    peer.install_control(22, Some(party), 0);
    let mut a = actor(pvf, 11, host.monsters[0].position())?;
    let mut b = actor(pvf, 22, host.monsters[0].position())?;
    for v in [&mut a, &mut b] {
        v.runtime.hit_enabled = false;
        v.runtime.attack_enabled = false;
        v.runtime.damage.random.borrow_mut().seed = 17;
    }
    Ok((room, host, peer, a, b))
}

/// 只调整目标的站位，控制者和观察者在同一个时刻看到相同的角色。
fn stand(m: &Monster, a: &mut PlayerCharacter, b: &mut PlayerCharacter, distance: i32, now: i32) {
    let [x, y, _] = m.position();
    for (v, d) in [(a, distance), (b, distance + 5)] {
        v.runtime.physics.axes[0].position = (x + if x > distance + 80 { -d } else { d }) as f32;
        v.runtime.physics.axes[1].position = y as f32;
        v.runtime.physics.axes[2].position = 0.;
        v.runtime.resources.now_ms = now;
    }
}

/// 4033 抛射和直射。4001 激光炮。逐帧同步直到两种已选攻击都实际发射。
#[test]
fn spine_natural_vehicles() -> Result<()> {
    for (map, row, id, slots) in [(4033, 0, 270, [0, 1]), (4001, 2, 273, [3, 4])] {
        let (room, mut host, mut peer, mut a, mut b) = pair(map, row)?;
        assert_eq!(host.monsters[0].info.monster_index, id);
        let mut trace = Trace::default();
        let mut fired = [false; 2];
        for now in (0..=120000).step_by(20) {
            stand(&host.monsters[0], &mut a, &mut b, 140, now);
            b.runtime.physics.axes[0].position = if a.runtime.physics.axes[0].position > 500. {
                100.
            } else {
                900.
            };
            b.runtime.physics.axes[1].position += 100.;
            host.update(&mut a, &room.collision, now, &[&b])?;
            let before = trace.created.len();
            trace.relay(&mut host, &mut peer, &room, &a, &b, now)?;
            peer.update(&mut b, &room.collision, now, &[&a])?;
            assert!(
                peer.summons.created.is_empty(),
                "t={now} 主控={:?} 接收={:?} 消息={:?}",
                host.monsters[0].master(),
                peer.monsters[0].master(),
                peer.summons.created
            );
            let m = &host.monsters[0];
            if trace.created[before..]
                .iter()
                .any(|v| matches!(v, 30034 | 30036))
            {
                let State::Attack(i) = m.state else {
                    panic!("发射时动作 {:?}", m.state)
                };
                let slot = m.data.skills[i].index;
                fired[slots.iter().position(|s| *s == slot).unwrap()] = true;
                assert_eq!(peer.monsters[0].state, m.state);
            }
            if fired == [true; 2] && !matches!(m.state, State::Attack(_)) {
                break;
            }
        }
        let m = &host.monsters[0];
        assert_eq!(
            fired,
            [true; 2],
            "{id} {:?} {:?} {:?} {:?} mode={} 主控={:?} 朝右={} 角色={:?} 好战={:?} ",
            trace.created,
            trace.states,
            m.position(),
            m.control.target,
            m.native_ai_mode.mode,
            m.master(),
            m.right,
            a.runtime.position(),
            m.condition_warlike
        );
        for slot in slots {
            assert!(trace.states.contains(&(8, vec![slot as i32])));
        }
        assert!(
            trace
                .created
                .contains(&if id == 270 { 30035 } else { 48029 })
        );
        assert!(!trace.removed.is_empty());
    }
    Ok(())
}

/// 4005 祭司和主教实际祈祷。两端在法阵结束后只登记一只精灵，并继续回放其选敌和首击。
#[test]
fn spine_natural_prayer_peers() -> Result<()> {
    for (row, index) in [(12, 602), (13, 603)] {
        let (room, mut host, mut peer, mut a, mut b) = pair(4005, row)?;
        let pvf = &catalog().0;
        let source = host.monsters[0].identity();
        let mut trace = Trace::default();
        let mut attacked = false;
        a.runtime.damage.random.borrow_mut().seed = 219;
        for now in (0..=120000).step_by(20) {
            if now == 10000 {
                host.monsters[0].hp = host.monsters[0].max_hp() / 2;
            }
            let m = host.monsters.get(1).unwrap_or(&host.monsters[0]);
            stand(
                m,
                &mut a,
                &mut b,
                if host.monsters.len() > 1 { 50 } else { 120 },
                now,
            );
            b.runtime.physics.axes[0].position = if a.runtime.physics.axes[0].position > 500. {
                100.
            } else {
                900.
            };
            b.runtime.physics.axes[1].position += 100.;
            host.update(&mut a, &room.collision, now, &[&b])?;
            host.resolve_zealots(pvf, &room.collision, &mut a, now)?;
            host.resolve_act_summons(pvf, &room.collision, &mut a, now)?;
            trace.relay(&mut host, &mut peer, &room, &a, &b, now)?;
            peer.update(&mut b, &room.collision, now, &[&a])?;
            peer.resolve_zealots(pvf, &room.collision, &mut b, now)?;
            peer.resolve_act_summons(pvf, &room.collision, &mut b, now)?;
            assert!(
                peer.summons.created.is_empty(),
                "t={now} 主控={:?} 接收={:?} 消息={:?}",
                host.monsters[0].master(),
                peer.monsters[0].master(),
                peer.summons.created
            );
            if let Some(m) = host.monsters.get(1) {
                let r = &peer.monsters[1];
                assert_eq!(r.identity(), m.identity());
                assert_eq!(r.source(), Some(source));
                assert_eq!((r.info.monster_index, r.info.monster_level), (index, 37));
                if let State::Attack(i) = m.state {
                    assert_eq!(m.data.skills[i].index, 0);
                    assert_eq!(r.state, m.state);
                    attacked = true;
                    break;
                }
            }
        }
        assert!(attacked, "{index} {:?} {:?}", trace.created, trace.summoned);
        assert!(trace.created.iter().all(|&v| v == 48024));
        assert!(trace.summoned.iter().all(|&v| v == index));
        assert_eq!(trace.summoned.len(), host.monsters.len() - 1);
        assert_eq!(peer.monsters.len(), host.monsters.len());
        assert_eq!(trace.removed.len(), trace.summoned.len());
        assert_eq!(host.monster_circles().len(), peer.monster_circles().len());
        assert_eq!(
            trace.created.len(),
            trace.summoned.len() + peer.monster_circles().len()
        );
    }
    Ok(())
}

/// 真实草人由观察席施放，另一席的地图精灵自行发现、吞食并恢复普通攻击，全程不动攻击计时器。
#[test]
fn spine_natural_decoy_resume() -> Result<()> {
    for (map, index) in [(4006, 602), (4004, 603)] {
        let (room, mut host, mut peer, mut a, _) = pair(map, 0)?;
        let pvf = &catalog().0;
        let (mut b, request, packet) = super::noirpera::ador_decoy::decoy(pvf, 22, 1)?;
        let mut remote = PlayerCharacter::load_job(pvf, 3, [500., 300., 0.], 4, 0, 60, 1)?;
        remote.install_skills(pvf, &[[3, 10]])?;
        remote.runtime.network_identity = Some([0x111, 22]);
        remote.runtime.controlling = false;
        remote
            .objects
            .install_scene([0x111, 22], true, Arc::from([]));
        remote.runtime.resources.now_ms = 10;
        remote.receive_state(&request)?;
        assert!(remote.receive_mage_stationary(packet.clone(), 1, 10)?);
        for battle in [&mut host, &mut peer] {
            let m = &mut battle.monsters[0];
            assert_eq!(m.info.monster_index, index);
            m.set_attack_position([520, 300, m.position()[2]]);
        }
        let mut trace = Trace::default();
        let mut eaten = false;
        let mut resumed = false;
        let mut sent = vec![];
        for now in (11..30000).step_by(20) {
            b.update(now, &Default::default(), Some(&room.collision))?;
            stand(&host.monsters[0], &mut a, &mut remote, 50, now);
            remote.runtime.physics.axes[1].position += 100.;
            b.runtime.physics.axes = remote.runtime.physics.axes;
            host.update(&mut a, &room.collision, now, &[&remote])?;
            host.apply_consumed_objects(std::iter::once(&mut remote))?;
            trace.relay(&mut host, &mut peer, &room, &a, &b, now)?;
            peer.update(&mut b, &room.collision, now, &[&a])?;
            b.objects.publish_removals(&mut sent)?;
            let m = &host.monsters[0];
            let r = &peer.monsters[0];
            if m.state == State::Spirit(18) && !eaten {
                assert_eq!(r.state, m.state);
                for v in [m, r] {
                    assert_eq!(v.changes.len(), 1);
                    assert_eq!(v.walking_velocity, [0.; 2]);
                }
                eaten = true;
            }
            if let State::Attack(i) = m.state {
                assert_eq!(m.data.skills[i].index, 0);
                assert_eq!(r.state, m.state);
                if eaten {
                    resumed = true;
                    break;
                }
            }
        }
        assert!(
            resumed,
            "{index} 已吞食={eaten} {:?} {:?}",
            trace.states,
            host.monsters[0].position()
        );
        assert_eq!(
            trace
                .states
                .iter()
                .filter(|(s, _)| matches!(s, 17 | 18))
                .map(|(s, _)| *s)
                .collect::<Vec<_>>(),
            [17, 18]
        );
        let ids = sent
            .iter()
            .filter(|m| m.opcode == DESTROY_OBJECT)
            .map(|m| DestroyObjectPacket::decode_body(&m.body).unwrap().0);
        assert_eq!(ids.filter(|id| *id == packet.identity).count(), 1);
        let mut echo = vec![];
        remote.objects.publish_removals(&mut echo)?;
        assert!(echo.is_empty());
    }
    Ok(())
}

/// 实际施放光电鳗并通过 15h 在雷沃斯控制席建立三枚不同角度的光球，保留角色自己的附加参数。
fn fluorescent(pos: [i32; 3]) -> Result<(PlayerCharacter, PlayerCharacter)> {
    use crate::character::{StateRequest, state::CharacterState};
    let pvf = &catalog().0;
    let mut mage = PlayerCharacter::load_job(pvf, 3, pos.map(|v| v as f32), 4, 0, 60, 1)?;
    let mut remote = PlayerCharacter::load_job(pvf, 3, pos.map(|v| v as f32), 4, 0, 60, 1)?;
    for (p, observer) in [(&mut mage, false), (&mut remote, true)] {
        p.runtime.network_identity = Some([0x111, 22]);
        p.runtime.controlling = !observer;
        p.install_skills(pvf, &[[17, 1]])?;
        p.objects
            .install_scene([0x111, 22], observer, Arc::from([]));
        p.runtime.damage.clock = || 0;
    }
    // 取自 743170 同版一级输出，800 毫秒松键。另一席只收三个正式物件包。
    for args in [
        vec![0, 0, 17, 0, 600, 2, 4, 4, 1000, 1000, -1, 800],
        vec![1, 800],
    ] {
        mage.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments: args,
            priority: 1,
            sent: true,
        })?;
    }
    let mut out = vec![];
    mage.objects.publish_creations(1, &mut out)?;
    for msg in transfer(1, out)? {
        let p = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body)?;
        assert_eq!((p.index, p.data.len()), (23010, 2));
        assert!(remote.receive_mage_moving(p, 1, 0)?);
    }
    assert_eq!(remote.objects.instances.len(), 3);
    Ok((mage, remote))
}

/// 4004 内不改攻击槽，光球与新建物并存。验证无额外蓄力、普通与友方比例、伪造物件和换主不再触发。
#[test]
fn spine_natural_wisp_light() -> Result<()> {
    for (team, scale) in [(100, 0.03f32), (0, 0.5)] {
        let (room, mut host, mut peer, mut a, _) = pair(4004, 0)?;
        let [x, y, _] = host.monsters[0].position();
        let (mut mage, remote) = fluorescent([x - 90, y, 0])?;
        let id = host.monsters[0].identity();
        for v in [&mut host, &mut peer] {
            v.monsters[0].set_initial_team(team);
        }
        let origin = host.monsters[0].position();
        let dir = host.monsters[0].right;
        host.update(&mut a, &room.collision, 0, &[&remote])?;
        let mut out = vec![];
        host.collect_peer([0x111, 11], [0; 2], 0, &mut out)?;
        let packets = transfer(0, out)?;
        let mut shots = packets
            .iter()
            .filter(|msg| msg.opcode == CREATE_PASSIVE_OBJECT);
        let raw = &shots.next().context("雷沃斯未复制光球")?.body;
        assert!(shots.next().is_none());
        let p = PassiveObjectPacket::<ParticleMovement>::decode_scaled_particle(raw, scale)?;
        assert_eq!((p.index, p.owner, p.parameter), (23010, id, 1));
        assert_eq!((p.motion.position, p.motion.right), (origin, dir));
        assert!(p.data.is_empty());
        assert!(WarningChild::decode(raw).is_err());
        assert!(PassiveObjectPacket::<ParticleMovement>::decode_particle(raw).is_err());
        let mut forged = p.clone();
        forged.motion.axes[0] = 1;
        // 第三席还没收到施法者的 15h，先收到雷沃斯的 15h。无技能声明者不能凭包创建。
        let mut third = Battle::load(&catalog().0, &catalog().1, &room, false, 0)?;
        let party = dnf_protocol::party::Party {
            id: 1,
            title: 0,
            capacity: 3,
            members: [Some(11), Some(22), Some(33), None],
            leader: 0,
        };
        third.install_control(33, Some(party), 0);
        third.monsters[0].set_initial_team(team);
        let mut caster =
            PlayerCharacter::load_job(&catalog().0, 3, [x as f32, y as f32, 0.], 4, 0, 60, 1)?;
        caster.runtime.network_identity = Some([0x111, 22]);
        caster.runtime.controlling = false;
        assert_eq!(
            third.receive_wisp_light(11, id, raw, 0, [&a].into_iter(), None)?,
            Some(false)
        );
        caster.install_skills(&catalog().0, &[[17, 1]])?;
        assert!(caster.objects.instances.is_empty());
        let mut wrong = p.clone();
        wrong.motion.life = i32::MAX;
        assert_eq!(
            third.receive_wisp_light(
                11,
                id,
                &wrong.encode_scaled_particle(scale)?,
                0,
                [&caster].into_iter(),
                None
            )?,
            Some(false)
        );
        assert_eq!(
            third.receive_wisp_light(11, id, raw, 0, [&caster].into_iter(), None)?,
            Some(true)
        );
        assert_eq!(third.monsters[0].objects.instances.len(), 1);
        for (sender, body) in [
            (22, raw.clone()),
            (11, p.encode_scaled_particle(1.)?),
            (11, forged.encode_scaled_particle(scale)?),
        ] {
            assert_eq!(
                peer.receive_wisp_light(sender, id, &body, 0, [&mage].into_iter(), None)?,
                Some(false)
            );
        }
        // 观察端已转身且各光球枚举次序不同，收到的轨迹仍以 15h 为准。
        peer.monsters[0].right = !dir;
        mage.objects.instances.reverse();
        assert_eq!(
            peer.receive_wisp_light(11, id, raw, 0, [&mage].into_iter(), None)?,
            Some(true)
        );
        assert_ne!(
            peer.receive_wisp_light(11, id, raw, 0, [&mage].into_iter(), None)?,
            Some(true)
        );
        for (battle, local) in [(&host, true), (&peer, false)] {
            let o = battle.monsters[0]
                .objects
                .instances
                .iter()
                .find(|o| o.network_identity() == Some(p.identity))
                .context("缺少雷沃斯投射物")?;
            assert_eq!(o.isMyControlObject(), local);
            assert_eq!(o.team, Some(i32::from(team)));
            let attack = o.attack.as_ref().unwrap();
            assert_eq!(
                attack.damage,
                o.definition.attack.as_ref().unwrap().damage * scale
            );
            assert_ne!(
                attack.damage,
                mage.objects.instances[0].attack.as_ref().unwrap().damage
            );
            assert_eq!(o.particle.as_ref().unwrap().life, Some(p.motion.life));
        }
        assert!(remote.objects.instances.iter().all(|o| !o.dead));
        assert!(peer.receive_master(11, id, 22));
        peer.update(&mut mage, &room.collision, 20, &[&a])?;
        let mut echo = vec![];
        peer.collect_peer([0x111, 22], [0; 2], 20, &mut echo)?;
        assert!(!echo.iter().any(|m| m.opcode == CREATE_PASSIVE_OBJECT));
    }
    Ok(())
}

/// 8281F2 的运动检查晚于按距离选取。最近的光球没有运动时不尝试第二枚，重新获得控制权也不重试。
#[test]
fn spine_natural_wisp_without_particle() -> Result<()> {
    let (room, mut host, _, mut a, _) = pair(4004, 0)?;
    let [x, y, _] = host.monsters[0].position();
    let (_, mut other) = fluorescent([x - 90, y, 0])?;
    let id = host.monsters[0].identity();
    let origin = host.monsters[0].position();
    let nearest = other
        .objects
        .instances
        .iter_mut()
        .min_by_key(|o| crate::global::motion::GetDistanceObject(origin, o.position(), false))
        .unwrap();
    let motion = nearest.particle.take().unwrap();
    let uid = nearest.local_identity();
    host.update(&mut a, &room.collision, 0, &[&other])?;
    assert!(host.monsters[0].native.wisp_light_used);
    other
        .objects
        .instances
        .iter_mut()
        .find(|o| o.local_identity() == uid)
        .unwrap()
        .particle = Some(motion);
    host.monsters[0].set_master(Some(22), 10);
    host.monsters[0].set_master(Some(11), 20);
    host.update(&mut a, &room.collision, 20, &[&other])?;
    assert_eq!(host.monsters[0].identity(), id);
    assert!(host.monsters[0].objects.instances.is_empty());
    let mut out = vec![];
    host.collect_peer([0x111, 11], [0; 2], 20, &mut out)?;
    assert!(!out.iter().any(|m| m.opcode == CREATE_PASSIVE_OBJECT));
    Ok(())
}
