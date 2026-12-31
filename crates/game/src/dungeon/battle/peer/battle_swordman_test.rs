/// 20012 由第二席创建，第一席管理怪物。双方回放 15 和 13，只有怪物控制者能结算。
#[test]
fn spirit_wave_saya_battle() -> Result<()> {
    use crate::character::{StateRequest, state::CharacterState};
    let (pvf, room, mut host, party) = fixture()?;
    let mut guest = Battle::load(&pvf, &MapCatalog::load(&pvf)?, &room, false, 0)?;
    host.install_control(11, Some(party.clone()), 0);
    guest.install_control(22, Some(party), 0);
    let make = |local| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 1, 0, 60, 2)?;
        p.runtime.network_identity = Some([0x111, 22]);
        p.runtime.controlling = local;
        p.objects.remote = !local;
        p.install_skills(&pvf, &[[36, 1], [35, 1]])?;
        for arguments in [vec![0, 0, 36, 500, 600, 0, 4, 0], vec![1]] {
            p.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments,
                priority: 1,
                sent: true,
            })?;
        }
        Ok(p)
    };
    let (mut owner, mut replica) = (make(true)?, make(false)?);
    let mut messages = vec![];
    owner.objects.publish_creations(1, &mut messages)?;
    assert_eq!(messages.len(), 1);
    let body = &messages[0].body;
    assert!(!replica.receive_mastery_object(body, 0, 0)?);
    assert!(replica.receive_mastery_object(body, 1, 0)?);
    assert!(!replica.receive_mastery_object(body, 1, 0)?);
    let [x, y, z] = owner.objects.instances[0].position();
    for (battle, actor) in [(&mut host, &mut replica), (&mut guest, &mut owner)] {
        let m = &mut battle.monsters[0];
        m.position = [x as f32, y as f32, z as f32];
        m.hp = 100000;
        m.set_master(Some(11), 0);
        actor.objects.advance_with_source(0, [0; 3], true, None, Some(crate::skill::SkillSource {
            skills: &actor.runtime.skills, modifier: &mut actor.skill_environment.modifier,
        }))?;
        let o = &mut actor.objects.instances[0];
        assert_eq!((o.definition.index, o.position()), (20012, [x, y, z]));
        let hit = o.area_contact([x + 250, y, 70], false).unwrap();
        assert_eq!(hit.origin[2], 70.);
        assert!(o.area_contact([x + 251, y, 0], false).is_none());
        assert!(o.area_contact([x, y, 71], false).is_none());
        assert!(o.attack_boxes().is_empty());
        let atk = o.attack.as_mut().unwrap();
        assert_eq!(atk.damage_bonus, 5);
        let freeze = &atk.active_status[0];
        assert_eq!(
            (freeze.level, freeze.duration, freeze.probability),
            (33, 2053, 127. * 0.1)
        );
        atk.stuck = -100.;
    }
    guest.resolve_controlled_areas(&mut owner, 0, true)?;
    assert!(guest.hits.is_empty());
    host.resolve_controlled_areas(&mut replica, 0, true)?;
    host.resolve_controlled_areas(&mut replica, 0, true)?;
    assert_eq!(host.hits.len(), 1);
    let packet = host.hits.pop().unwrap();
    assert!(!packet.stuck);
    assert!(host.monsters[0].hp < 100000);
    assert!(!guest.receive_area_hit(33, &mut owner, &packet)?);
    assert!(!guest.receive_hit(&mut owner, packet.clone())?);
    assert!(guest.receive_area_hit(11, &mut owner, &packet)?);
    assert!(!guest.receive_area_hit(11, &mut owner, &packet)?);
    assert_eq!(guest.monsters[0].hp, 100000);
    for (now, active) in [(999, false), (1007, true), (1999, false), (2000, true)] {
        replica.objects.advance(now, [0; 3], true)?;
        assert_eq!(replica.objects.instances[0].area_due(), active);
    }
    Ok(())
}

/// 真实右门 TIL 覆盖第二只战士脚底。只有控制端选点，普通合法点不变。
#[test]
fn ridge_gate_position() -> Result<()> {
    let (pvf, mut room, mut battle, party) = placement_fixture(5601, 1, 43)?;
    let scene = dnf_pvf::town::Map::parse(&pvf.read("map/charnakridge/s5601.map")?)?;
    let [gx, gy] = scene.dungeon.pathgate_pos.unwrap()[1];
    // 第二名战士与右门一起平移。保持原始相对位置及脚底向左修正四个三像素步长的精确检查。
    let spawn = [gx - 106, gy - 25, 0];
    let resolved = [spawn[0] - 12, spawn[1], spawn[2]];
    let map = &mut room.collision;
    let tile = dnf_pvf::town::Tile::parse(
        &pvf.read("passiveobject/mapobject/pathgate/act5/tile/rightdoor.til")?,
    )?;
    let m = &battle.monsters[0];
    assert_eq!(m.position(), spawn);
    assert!(map.can_place_character(&m.footprint(), 0, &[]));
    map.apply_pathgate(crate::dungeon::Direction::Right, [gx, gy], [12, 12], &tile)?;
    assert!(!map.can_place_character(&m.footprint(), 0, &[]));
    let mut player = actor(&pvf, 22, [gx - 275, gy + 71, 0])?;
    battle.install_control(22, Some(party), 0);
    battle.update(&mut player, map, 0, &[])?;
    assert_eq!(battle.monsters[0].position(), spawn);
    battle.install_control(22, None, 1);
    battle.update(&mut player, map, 1, &[])?;
    let m = &mut battle.monsters[0];
    assert_eq!(m.position(), resolved);
    assert!(map.can_place_character(&m.footprint(), 0, &[]));
    m.resolve_blocked_position(map);
    assert_eq!(m.position(), resolved);
    m.move_to(map, player.runtime.position(), 100, 101)?;
    assert!(m.position()[0] < resolved[0] && m.position()[1] > resolved[1]);
    Ok(())
}

/// 血柱对通过受击检查但不可推倒的目标使用状态九，接收端等待控制端释放。
#[test]
fn berserker_column_hold() -> Result<()> {
    let (_, room, mut host, _) = fixture()?;
    let (_, _, mut peer, _) = fixture()?;
    let m = &mut host.monsters[0];
    let other = &mut peer.monsters[0];
    m.animation.advance(0)?;
    m.touch_column(0, true, true, false, false);
    assert!(m.column_hit.is_none());
    m.touch_column(1, false, false, false, false);
    m.sync_hold(1, true)?;
    assert_ne!(m.state, State::Held);
    m.touch_column(2, false, true, false, false);
    m.sync_hold(2, true)?;
    let packet = m.state_packet();
    assert_eq!((packet.state, packet.arguments.as_slice()), (9, &[0, 0][..]));
    assert!(other.receive(&room.collision, ObjectMessage::State(packet))?);
    other.sync_hold(3, false)?;
    assert_eq!(other.state, State::Held);
    m.touch_column(200, true, true, false, false);
    m.sync_hold(799, true)?;
    assert_eq!(m.state, State::Held);
    m.sync_hold(800, true)?;
    assert_eq!(m.state, State::Waiting);
    assert!(other.receive(&room.collision, ObjectMessage::State(m.state_packet()))?);
    assert_eq!(other.state, State::Waiting);
    m.touch_column(900, false, true, false, false);
    m.sync_hold(900, true)?;
    assert_eq!(m.state, State::Held);
    m.touch_column(950, false, true, false, true);
    m.sync_hold(950, true)?;
    assert_eq!(m.state, State::Waiting);
    Ok(())
}

/// 从真实第九帧攻击框命中，不直接写吸附列表。按住后目标无法行动，松开时解除。
#[test]
fn berserker_rave_battle() -> Result<()> {
    let (pvf, room, mut battle, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    // 扫描实际地图的连续可通行地面，避免在墙内测试吸附。
    let map=&room.collision;
    let mut body=battle.monsters[0].footprint();
    let (x,y)=(1..map.rows() as i32*12).rev().step_by(6).find_map(|y| {
        (0..map.columns() as i32*16-140).step_by(16).find(|&x| {
            (0..=140).all(|dx| {
                body.position=[x+dx,y,0];
                map.can_place_character(&body,0,&[])
            })
        }).map(|x|(x,y))
    }).context("no walkable corridor")?;
    let mut p = PlayerCharacter::load_job(&pvf, 0, [x as f32, y as f32, 0.], 0, 0, 60, 3)?;
    p.install_skills(&pvf, &[[76,1],[79,1]])?;
    p.runtime.network_identity = Some([0x111,11]);
    p.runtime.damage.clock = || 0;
    p.runtime.hp.value = p.runtime.attributes.integer("[hp max]")?;
    p.runtime.common_skills.sustain(76, 0, 0., vec![]);
    p.skill_environment.inventory.observe(&dnf_protocol::inventory::Item {
        slot:169,id:3037,additional:5,..Default::default()
    });
    let entries=&mut p.runtime.skill_input.entries;
    let n=entries.iter().position(|v| *v==Some(79)).unwrap();
    entries.swap(n,0);
    let mut device=crate::input::BindingInputContext::default();
    let mut bound=false;
    let mut controlled=0;
    let mut holding_without_movement=false;
    let mut wind=false;
    let mut release=false;
    for now in (10..=8000).step_by(10) {
        device.primary.set_key(p.skill_environment.bindings.shortcuts[0], now<2700);
        let held=p.skill_environment.bindings.sample(&mut device,&mut p.runtime,true);
        p.update(now,&held,None)?;
        p.apply_local_notifications()?;
        p.skill_environment.inventory.take_request();
        let stage=p.runtime.resources.current_motion().and_then(|(_,c)|c.frame);
        wind |= !p.effects.repeated.is_empty();
        if !bound && stage!=Some(9) { continue; }
        let m=&mut battle.monsters[0];
        if !bound {
            assert!(!p.runtime.shows_super_armor());
            m.position=[(x+140) as f32,y as f32,0.];
            m.hp=100000;
            m.animation.advance(now)?;
            p.runtime.resources.motions.attack.stuck=-100.;
        }
        battle.update(&mut p,&room.collision,now,&[])?;
        let m=&battle.monsters[0];
        if let Some(pull)=p.suction(m.identity()) {
            assert_eq!(p.runtime.shows_super_armor(), pull.movement.is_none());
            if pull.movement.is_none() {
                assert_eq!(m.state,State::Held);
                assert!(m.super_armor());
                holding_without_movement=true;
            }
            if !bound {
                assert!(p.objects.effects.iter().any(|fx|fx.path.ends_with("bloodyrave/hit.ani")));
            }
            bound=true;
            if m.state == State::Held {
                assert!(m.super_armor());
                assert!(m.armor.is_none(), "damage motion must not draw the armor outline");
                controlled += 1;
            }
            if controlled>40 {
                assert!(m.position()[0]<x+140, "target did not move {:?}",m.position());
            }
        } else if bound && m.state!=State::Held {
            release=true;
            break;
        }
    }
    assert!(wind && bound && controlled>40 && release && holding_without_movement,
        "{wind} {bound} {controlled} {release} {holding_without_movement}");
    Ok(())
}

/// 866820 给班图战士设置 2、2，另一个 MOB 的脚本明确声明 0、1，两者不可互相套用。
#[test]
fn ridge_airborne_pause() -> Result<()> {
    let (_, _, mut battle, _) = map_fixture(5601, 43)?;
    check_airborne_pause(&mut battle.monsters[0], 2, 2)?;
    let (_, _, mut scripted, _) = placement_fixture(9000, 3, 43)?;
    assert_eq!(scripted.monsters[0].info.monster_index, 56707);
    check_airborne_pause(&mut scripted.monsters[0], 0, 1)
}

/// 暂停和恢复会在内部重新选帧，长时间滞空也不得提前进入躺地段。
fn check_airborne_pause(m: &mut Monster, up: usize, down: usize) -> Result<()> {
    m.enter_reaction(State::Damage, vec![4, 0, 0, 0, 100], 0)?;
    m.advance_body(500)?;
    assert_eq!(m.animation.frame, Some(up));
    m.animation.SetPause(true, 501)?;
    assert_eq!(m.animation.frame, Some(up));
    m.animation.SetPause(false, 701)?;
    assert_eq!(m.animation.frame, Some(up));
    m.reaction.axes.as_mut().unwrap()[2].velocity = -1.;
    m.advance_body(702)?;
    m.advance_body(1702)?;
    assert_eq!(m.animation.frame, Some(down));
    assert!(!m.animation.finished);
    Ok(())
}

/// 山脊首房上挑命中后同帧追加伤害，班图战士须再次扣血并保留原浮空速度。
#[test]
fn ridge_upper_slash_with_additional_damage() -> Result<()> {
    use crate::character::{StateRequest, active_status::StatusAttack};
    use crate::jobs::swordman::state::{SwordmanAttackState, SwordmanState};
    let (pvf, room, mut battle, _) = map_fixture(5601, 43)?;
    battle.install_control(11, None, 0);
    let [x, y, z] = battle.monsters[0].position();
    let mut player = actor(&pvf, 11, [x - 40, y, z])?;
    player.receive_state(&StateRequest {
        state: CharacterState::for_job(SwordmanState::NormalAttackSkill),
        arguments: SwordmanAttackState::UpperSlash.arguments(2),
        priority: 1,
        sent: true,
    })?;
    let before = battle.monsters[0].hp;
    let mut added = false;
    let mut peak = 0;
    let mut phases = Vec::new();
    for now in (0..2000).step_by(16) {
        player.update(now, &Default::default(), Some(&room.collision))?;
        player.apply_local_notifications()?;
        battle.update(&mut player, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        if !added && m.hp < before {
            let hp = m.hp;
            let args = m.reaction.arguments.clone();
            let velocity = m.reaction.axes.as_ref().unwrap()[2].velocity;
            assert_eq!(m.state, State::Damage);
            assert!(velocity > 0.);
            let p = m.immediate_packet(StatusAttack::ABSOLUTE, 12, player.runtime.network_identity);
            let (_, hit) = battle
                .immediate_hit(&pvf, &mut player, p, None, None)?
                .context("missing additional damage")?;
            assert!(!hit.stuck);
            let m = &battle.monsters[0];
            assert!(m.hp > 0 && m.hp < hp);
            assert_eq!(m.state, State::Damage);
            assert_eq!(m.reaction.arguments, args);
            assert_eq!(m.reaction.axes.as_ref().unwrap()[2].velocity, velocity);
            assert_eq!(battle.immediate_attacks[&StatusAttack::ABSOLUTE].damage_reaction, 3);
            added = true;
        }
        let m = &battle.monsters[0];
        peak = peak.max(m.position()[2]);
        if m.state == State::Damage {
            let sample = (m.reaction.arguments[1], m.animation.frame.unwrap());
            if phases.last() != Some(&sample) {
                phases.push(sample);
            }
        }
    }
    assert_eq!(phases, [(0, 0), (0, 1), (0, 2), (1, 2), (1, 3), (2, 3)]);
    assert!(added);
    assert!(peak > 0);
    assert_eq!(battle.monsters[0].position()[2], 0);
    Ok(())
}

/// 钝器跳攻从真实命中包进入怪物倒地流程，检查首次落地才创建 20059。
#[test]
fn mastery_actions_blunt_battle() -> Result<()> {
    let (pvf, room, mut battle, _) = fixture()?;
    battle.install_control(11, None, 0);
    let mut player = PlayerCharacter::load_job(&pvf, 0, [180., 60., 60.], 2, 0, 60, 1)?;
    player.install_skills(&pvf, &[[27, 1], [15, 10], [17, 1]])?;
    let owner = [0x111, 11];
    player.runtime.network_identity = Some(owner);
    player.runtime.controlling = true;
    player.runtime.damage.clock = || 0;
    player.receive_state(&crate::character::StateRequest {
        state: crate::character::state::CharacterState::JumpAttack,
        arguments: vec![], priority: 1, sent: true,
    })?;
    assert_eq!(player.runtime.resources.motions.attack.bounce, 1);
    let m = &mut battle.monsters[0];
    m.hp = 100000;
    let target = m.identity();
    let [x, y, z] = m.position();
    let bounds = crate::collision::CollisionBox::from_bounds([x, y, z, 10, 10, 10]);
    let hit = crate::global::network::SendHitObjectPacketWithNoStuck(
        &mut player,
        owner,
        target,
        bounds,
    );
    assert!(m.receive_attack(
        &mut player,
        &hit,
        true,
        &battle.rules,
        &mut battle.effects,
        None
    )?);
    assert!(player.objects.instances.is_empty());
    for now in (0..2000).step_by(10) {
        player.runtime.resources.now_ms = now;
        battle.update(&mut player, &room.collision, now, &[])?;
        let m = &battle.monsters[0];
        if let Some(o) = player.objects.instances.first() {
            assert!(m.landed_after_bounce());
            assert_eq!(o.definition.index, 20059);
            assert_eq!(o.position()[..2], m.position()[..2]);
            assert!(o.excludes_target(target));
            return Ok(());
        }
    }
    anyhow::bail!("missing blunt mastery shockwave")
}

/// 用洛兰注册怪物验证角色首击与延迟追击各消费一次，追击不再递归产生延迟攻击。
#[test]
fn mastery_actions_dual_battle() -> Result<()> {
    let (pvf, _, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let mut player = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 5, 0, 1, 1)?;
    player.install_skills(&pvf, &[[67, 1]])?;
    let owner = [0x111, 11];
    player.runtime.network_identity = Some(owner);
    player.runtime.controlling = true;
    player.runtime.damage.clock = || 0;
    player.receive_state(&crate::character::StateRequest {
        state: crate::character::state::CharacterState::NormalAttack,
        arguments: vec![0,67], priority: 1, sent: true,
    })?;
    player.runtime.resources.motions.attack.stuck = -100.;
    let m = &mut battle.monsters[0];
    m.hp = 100000;
    let bounds = crate::collision::CollisionBox::from_bounds([200, 60, 30, 10, 10, 10]);
    let hit = crate::global::network::SendHitObjectPacketWithNoStuck(
        &mut player,
        owner,
        m.identity(),
        bounds,
    );
    assert!(m.receive_attack(
        &mut player,
        &hit,
        true,
        &battle.rules,
        &mut battle.effects,
        None
    )?);
    let before = m.hp;
    assert!(before < 100000);
    let mut messages = vec![];
    player.objects.publish_creations(0, &mut messages)?;
    assert_eq!(messages.len(), 2);
    battle.advance_dual_hit(&mut player, 49, true)?;
    assert_eq!(battle.monsters[0].hp, before);
    battle.advance_dual_hit(&mut player, 50, true)?;
    assert_eq!(battle.hits.len(), 1);
    assert_eq!(battle.score.combo_counts()[0], 1);
    assert!(!battle.hits[0].stuck);
    assert!(battle.monsters[0].hp < before);
    battle.advance_dual_hit(&mut player, 100, true)?;
    assert_eq!(battle.hits.len(), 1);
    Ok(())
}

/// 洛兰怪物直接攻击触发逆转反击，验证技能、暂停、状态的次序和换向后的伤害列。
#[test]
fn swordman_hit_back() -> Result<()> {
    use crate::jobs::swordman::state::SwordmanState;
    let (pvf, room, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let (_, _, mut replica, group) = fixture()?;
    replica.install_control(22, Some(group), 0);
    let make = || -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&pvf, 0, [180., 60., 0.], 0, 0, 60, 1)?;
        p.runtime.network_identity = Some([0x111, 11]);
        p.runtime.damage.clock = || 0;
        p.install_skills(&pvf, &[[7, 10]])?;
        Ok(p)
    };
    let mut p = make()?;
    let mut remote = make()?;
    remote.runtime.controlling = false;
    let m = &mut battle.monsters[0];
    let atk = AttackInfo { absolute_damage: 1, ..Default::default() };
    let back = p.runtime.resources.facing.opposite();
    let before = p.usage.mp.value;
    for (flags, dir) in [(0x21, back), (MONSTER, p.runtime.resources.facing), (MONSTER, back)] {
        for _ in 0..32 {
            let contact = Contact {
                bounds: CollisionBox::from_bounds([10, 50, 12, 20, 10, 30]),
                direction: dir, facing: dir.opposite(), custom: None,
            };
            let (_, pause) = Monster::strike(
                (&m.data, flags, m.attack_stuck_penalty()), &m.data.attacker, m.identity(), m.position(), &mut vec![],
                &mut p, &battle.rules, &atk, 1, contact, &mut battle.effects,
            )?;
            if let Some(ms) = pause {
                assert_eq!((flags, dir, ms), (MONSTER, back, 200));
                m.pause_object(ms, 0)?;
                break;
            }
            assert_eq!(before, p.usage.mp.value);
            // 每次抽样独立，从同一站立状态受击。之前失败的普通受击请求不能覆盖下一组。
            p.runtime.queue.pending = None;
        }
    }
    assert!(p.usage.mp.value < before);
    let mut out = vec![];
    p.apply_notifications(Some(&mut out))?;
    let offset = out.iter().position(|msg| msg.opcode == PAUSE_OBJECT).unwrap();
    assert_eq!(out[offset-1].opcode, USE_SKILL);
    assert_eq!(out[offset+1].opcode, SET_STATE);
    for msg in out {
        if msg.opcode == PAUSE_OBJECT {
            assert_eq!(msg.body.len(), 20);
            assert!(PauseObjectPacket::decode_body(&msg.body[..19]).is_err());
            let mut packet = PauseObjectPacket::decode_body(&msg.body)?;
            assert!(!replica.receive_pause(22, &mut remote, &packet, 0)?);
            packet.0[1].duration += 1;
            assert!(!replica.receive_pause(11, &mut remote, &packet, 0)?);
            assert!(!replica.monsters[0].animation.IsPause());
            packet.0[1].duration -= 1;
            assert!(replica.receive_pause(11, &mut remote, &packet, 0)?);
        } else {
            let packet = ObjectMessage::decode(&msg, [0; 2], [0x111, 11], |_| None)?.unwrap();
            assert!(remote.receive_object(packet, 0, &room.collision, &mut None)?);
        }
    }
    for mob in [m, &mut replica.monsters[0]] {
        assert!(mob.animation.IsPause());
        mob.pause_object(50, 100)?;
        assert_eq!(mob.object_elapsed(199, 99)?, (0, true));
        assert_eq!(mob.object_elapsed(211, 12)?, (11, false));
        assert!(!mob.animation.IsPause());
    }
    for actor in [&mut p, &mut remote] {
        assert_eq!(actor.runtime.action.state.job::<SwordmanState>(), Some(SwordmanState::HitBack),
            "{:?}", actor.runtime.action.state);
        assert_eq!(actor.runtime.resources.facing, back);
        assert_eq!(actor.runtime.resources.motions.attack.damage_bonus, 150);
        assert_eq!(actor.defense_response(1)?.kind, 1);
    }
    Ok(())
}

/// 洛兰控制端的裂波斩。通过普通 13 接触确认唯一抓取目标并验证 15 和解抓。
#[test]
fn swordman_vane_target() -> Result<()> {
    use crate::character::{StateRequest, state::CharacterState};
    use dnf_protocol::peer::CREATE_PASSIVE_OBJECT;
    for abort in [true, false] {
        let (pvf, room, mut battle, group) = fixture()?;
        battle.install_control(11, Some(group), 0);
        let mut source = actor(&pvf, 11, [180, 60, 0])?;
        let mut peer = actor(&pvf, 11, [180, 60, 0])?;
        peer.objects.remote = true;
        let m = &mut battle.monsters[0];
        m.position = [230., 60., 0.];
        m.hp = 100000;
        m.animation.advance(0)?;
        assert!(
            m.eligible_for_grab(),
            "down={} hit={} frame={:?}",
            m.data.down.is_some(),
            m.data.damage[0].is_some(),
            m.animation.current_frame().map(|f| f.damage_type)
        );
        let mut args = vec![];
        for (p, local) in [(&mut source, true), (&mut peer, false)] {
            p.runtime.controlling = local;
            p.install_skills(&pvf, &[[58, 1], [47, 1]])?;
            let id = p.runtime.network_identity.unwrap();
            let state = CharacterState::JobSpecific(32);
            p.receive_state(&StateRequest {
                state,
                arguments: vec![0],
                priority: 0,
                sent: true,
            })?;
            assert_eq!(p.runtime.common_skills.wave_mark_count(), 0);
            let packet = crate::global::network::SendHitObjectPacket(
                p,
                id,
                m.identity(),
                CollisionBox {
                    origin: [220., 60., 40.],
                    size: [4.; 3],
                },
                false,
            );
            assert!(m.receive_attack(
                p,
                &packet,
                local,
                &battle.rules,
                &mut battle.effects,
                None
            )?);
            if local {
                args = p
                    .runtime
                    .pending_request()
                    .context("missing grab request")?
                    .arguments
                    .clone();
                assert_eq!(args[3..], [222, 42]);
            }
            if local {
                p.apply_local_notifications()?;
            } else {
                p.receive_state(&StateRequest {
                    state,
                    arguments: args.clone(),
                    priority: 4,
                    sent: true,
                })?;
            }
            assert!(!p.runtime.hit_enabled && !p.runtime.attack_enabled);
            let duplicate = StateRequest {
                state,
                arguments: args.clone(),
                priority: 4,
                sent: true,
            };
            assert_eq!(p.runtime.common_skills.wave_mark_count(), 1);
            assert!(p.receive_state(&duplicate).is_err());
            assert_eq!(p.runtime.common_skills.wave_mark_count(), 1);
            let additions = p.runtime.resources.outputs.iter().filter(|event| matches!(
                event, crate::character::runtime_resources::ActionOutput::SoundResource(name)
                    if name == "WAVE_CARVING"
            )).count();
            assert_eq!(additions, 1);
            assert!(!p.runtime.hit_enabled && !p.runtime.attack_enabled);
        }
        let mut created = 0;
        let mut released = false;
        for now in (10..4500).step_by(10) {
            source.update(now, &Default::default(), None)?;
            peer.update(now, &Default::default(), None)?;
            if abort && now == 20 {
                source.leave_room_objects(now)?;
                assert_eq!(source.runtime.action.state, CharacterState::Standing);
                assert_eq!(source.grab_target(), None);
                source.place_in_room(&room, now, [180, 60])?;
            }
            source.apply_local_notifications()?;
            let mut out = vec![];
            source.objects.publish_creations(1, &mut out)?;
            for msg in out.iter().filter(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
                assert!(peer.receive_mastery_object(&msg.body, 1, now)?);
                assert!(!peer.receive_mastery_object(&msg.body, 1, now)?);
                let o = peer.objects.instances.last().unwrap();
                let atk = o.attack.as_ref().unwrap();
                assert_eq!(
                    (o.definition.index, atk.damage_bonus, atk.damage),
                    (20022, -23, 14.)
                );
                created += 1;
            }
            battle.update(&mut source, &room.collision, now, &[])?;
            let m = &battle.monsters[0];
            if now == 10 {
                assert!(m.held.is_some());
                assert_eq!(m.state, State::Held);
                assert!(m.state_packet().arguments.is_empty());
            }
            if !released && m.held.is_none() {
                assert_eq!(m.state, State::Damage);
                assert_eq!(m.reaction.arguments[1..], [0, 1, 500, 200]);
                released = true;
            }
        }
        assert!(
            released && source.runtime.hit_enabled && source.runtime.attack_enabled,
            "abort={abort} released={released} state={:?} motion={:?} created={created} hit={} atk={}",
            source.runtime.action.state,
            source.runtime.resources.current_motion().map(|(b, a)| (
                b.index,
                a.frame,
                a.finished,
                a.frame_start_ms
            )),
            source.runtime.hit_enabled,
            source.runtime.attack_enabled
        );
        assert_eq!(created, i32::from(!abort));
        assert!(source.objects.instances.iter().all(|o| o.dead));
    }
    Ok(())
}

/// 13 的伤害预估不触发斩铁式，控制端和收到 14 的副本依次减少同一怪物的物理防御。
#[test]
fn swordman_critical_defense() -> Result<()> {
    let (pvf, room, mut battle, group) = fixture()?;
    battle.install_control(11, Some(group), 0);
    let (_, _, mut replica, group) = fixture()?;
    replica.install_control(22, Some(group), 0);
    let mut source = actor(&pvf, 11, [180, 60, 0])?;
    let mut remote = actor(&pvf, 11, [180, 60, 0])?;
    let atk = AttackInfo {
        damage: 1.,
        critical_hit: 100.,
        ..Default::default()
    };
    for p in [&mut source, &mut remote] {
        p.install_skills(&pvf, &[[91, 1]])?;
        p.runtime.resources.install_attack(Some(&atk));
    }
    let m = &mut battle.monsters[0];
    let base = m.defense_values().defense;
    let id = source.runtime.network_identity.unwrap();
    let packet = crate::global::network::SendHitObjectPacket(
        &mut source,
        id,
        m.identity(),
        CollisionBox {
            origin: [0.; 3],
            size: [1.; 3],
        },
        false,
    );
    assert!(m.receive_attack(
        &mut source,
        &packet,
        true,
        &battle.rules,
        &mut battle.effects,
        None
    )?);
    let report = HpDamagePacket::decode_body(&m.take_damage_reports()[0].message().body)?;
    assert!(report.critical && report.hp > 0);
    assert_eq!(m.defense_values().defense, [base[0] - 200, base[1]]);
    assert!(!replica.receive_monster_damage(
        22,
        report,
        &room.collision,
        std::iter::once(&mut remote),
        0
    )?);
    assert_eq!(replica.monsters[0].defense_values().defense, base);
    assert!(replica.receive_monster_damage(
        11,
        report,
        &room.collision,
        std::iter::once(&mut remote),
        0
    )?);
    assert_eq!(
        replica.monsters[0].defense_values().defense,
        m.defense_values().defense
    );
    // 第二位剑圣的等级不同。第六次只替换最早的一层，之后按各自起点到期。
    let mut second = actor(&pvf, 22, [180, 60, 0])?;
    second.install_skills(&pvf, &[[91, 2]])?;
    for i in 1..=5 {
        m.critical_change(&mut second, 100 * i);
    }
    assert_eq!(m.defense_values().defense, [base[0] - 1500, base[1]]);
    m.advance_equipment(10100, true)?;
    assert_eq!(m.defense_values().defense, [base[0] - 1200, base[1]]);
    m.disenchant();
    assert_eq!(m.defense_values().defense, base);
    Ok(())
}
