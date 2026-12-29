//! 由真实队伍入口验证 05h 角色状态、15h 创建、05h 物件状态和 17h 退场。
use super::*;
use dnf_protocol::{
    nudp::PeerMessage,
    peer::{ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, WarningChild},
};

/// 每次仅修改一个字段，沿正式协议重编码。替换流水号后重发可检验快照授权，不能只靠房间重号检查。
enum Change {
    Seat(u8),
    Owner([u16; 2]),
    Payload,
    Serial,
}

impl Change {
    /// 15h 的创建者、发射席和流水号分开核对，附加区格式由各对象的编码器处理。
    fn apply(&self, owner: &mut [u16; 2], id: &mut [u16; 2], data: &mut [u8]) {
        match *self {
            Self::Seat(seat) => id[0] = passive_network(seat),
            Self::Owner(other) => *owner = other,
            Self::Payload => *data.last_mut().unwrap() ^= 1,
            Self::Serial => id[1] ^= 0x4000,
        }
    }

    /// 量子爆弹的子 15h 仍保留原有的单位比例尾部。
    fn packet(&self, source: &PeerMessage) -> Result<PeerMessage> {
        let mut msg = source.clone();
        if let Ok(mut p) = PassiveObjectPacket::<ParticleMovement>::decode_particle(&msg.body) {
            self.apply(&mut p.owner, &mut p.identity, &mut p.data);
            msg.body = p.encode_particle()?;
            return Ok(msg);
        }
        if let Ok(mut p) = StationaryObjectPacket::<31>::decode_body(&msg.body) {
            self.apply(p.owner.as_mut().unwrap(), &mut p.identity, &mut p.data);
            return Ok(p.message());
        }
        let mut child = WarningChild::decode(&msg.body)?;
        let WarningChild::Additional(p, data) = &mut child else {
            anyhow::bail!("unexpected warning child")
        };
        self.apply(p.owner.as_mut().unwrap(), &mut p.identity, data);
        child.message()
    }
}

/// 先拒绝错误的席位、创建者和数据，再接收原包。拒绝重发同号与改号的原始请求。
fn deliver(
    room: &mut DungeonScene,
    local: &mut ActiveCharacter,
    pvf: &dnf_pvf::Archive,
    sender: u16,
    seat: u8,
    msg: PeerMessage,
) -> Result<bool> {
    if msg.opcode != CREATE_PASSIVE_OBJECT {
        return room.receive(sender, msg, local, pvf);
    }
    let head = PassiveObjectHeader::decode(&msg.body)?;
    let wrong_owner = if head.owner == Some([0x111, sender]) {
        [0x111, local.actor_id]
    } else {
        [0x111, sender]
    };
    for change in [
        Change::Seat(1 - seat),
        Change::Owner(wrong_owner),
        Change::Payload,
    ] {
        assert!(
            !room.receive(sender, change.packet(&msg)?, local, pvf)?,
            "invalid 15h {}",
            head.index
        );
    }
    let accepted = room.receive(sender, msg.clone(), local, pvf)?;
    assert!(!room.receive(sender, Change::Serial.packet(&msg)?, local, pvf)?);
    assert!(!room.receive(sender, msg, local, pvf)?);
    Ok(accepted)
}


/// 两席交换控制者，重放完整消息序列，包含同一个预警对象带附加数据的 22206 子包。
#[test]
fn at_launcher_grenade_party() -> Result<()> {
    super::delivery(|| grenade_party(5, 22260, 22261))
}

/// 男枪炮双向交换领队和队员，使用真实 DungeonScene::receive 路由母弹、子弹和预警。
#[test]
fn gunner_launcher_bomb_party() -> Result<()> {
    super::delivery(|| grenade_party(2, 22240, 22241))
}

/// 只替换职业号和预期的 OBJ，保留所有角色、方向、时钟及收发顺序。
fn grenade_party(job: u8, main: u16, sub: u16) -> Result<()> {
    let (mut assets, _font) = sources()?;
    for seat in 0..=1 {
        for skill in [45, 75] {
            let (mut room, mut local, mut actor, sender, id) =
                setup_job(&mut assets, seat, skill, job)?;
            let p = &mut actor.player;
            let mut keys = BindingInputContext::default();
            let mut out = vec![];
            let mut created = vec![];
            let mut retired = 0;
            let mut armed = std::collections::BTreeSet::new();
            let mut aim = false;
            let mut progress = false;
            for t in (0..=5000).step_by(20) {
                let map = room.world.collision_map();
                local.player.update(t, &Default::default(), Some(map))?;
                room.others[0]
                    .active
                    .player
                    .update(t, &Default::default(), Some(map))?;
                let b = &mut p.skill_environment.bindings;
                keys.primary
                    .set_key(b.shortcuts[0], t == 20 || skill == 75 && t > 20 && t < 1000);
                let held = b.sample(&mut keys, &mut p.runtime, true);
                p.update(t, &held, Some(map))?;
                p.apply_notifications(Some(&mut out))?;
                p.objects.publish_creations(seat, &mut out)?;
                out.extend(p.objects.take_messages());
                p.objects.publish_removals(&mut out)?;
                for msg in out.drain(..) {
                    let op = msg.opcode;
                    if op == CREATE_PASSIVE_OBJECT {
                        let h = PassiveObjectHeader::decode(&msg.body)?;
                        assert_eq!(h.identity[0], passive_network(seat));
                        if h.index != 22206 {
                            assert_eq!(h.owner, Some(id));
                        }
                        created.push(h.index);
                    }
                    let accepted = deliver(&mut room, &mut local, &assets.pvf, sender, seat, msg)?;
                    if matches!(op, SET_STATE | CREATE_PASSIVE_OBJECT | DESTROY_OBJECT) {
                        assert!(
                            accepted,
                            "seat={seat} skill={skill} t={t} op={op:X} {created:?}"
                        );
                    }
                    if op == DESTROY_OBJECT {
                        retired += 1;
                    }
                }
                p.advance_particles(&assets.pvf)?;
                let remote = &mut room.others[0].active.player;
                remote.advance_particles(&assets.pvf)?;
                remote.objects.publish_creations(1 - seat, &mut out)?;
                out.extend(remote.objects.take_messages());
                remote.objects.publish_removals(&mut out)?;
                assert!(out.is_empty(), "observer echoed {out:?}");
                assert!(remote.runtime.cursor_effects().next().is_none());
                if skill == 45 {
                    aim |= p.runtime.cursor_effects().next().is_some();
                    assert!(
                        p.skill_hold(45).is_none() && p.runtime.casting_gauge_width().is_none()
                    );
                } else if let Some(hold) = p.skill_hold(75) {
                    progress |= hold.active && hold.progress > 0.;
                }
                for shot in p.objects.instances.iter().filter(|o| !o.dead) {
                    let identity = shot.network_identity().context("unpublished object")?;
                    let other = remote
                        .objects
                        .instances
                        .iter()
                        .find(|o| o.network_identity() == Some(identity))
                        .context("missing room object")?;
                    assert_eq!(
                        shot.position(),
                        other.position(),
                        "seat {seat} t={t} {identity:?}"
                    );
                    assert_eq!(shot.received_state, other.received_state);
                    if shot.attack_enabled && !shot.attack_boxes().is_empty() {
                        armed.insert((identity, shot.animation_path().to_owned()));
                    }
                }
            }
            if skill == 45 {
                assert!(aim);
                assert_eq!(created, [48012, 22206]);
                assert_eq!(armed.len(), 2);
            } else {
                let n = p.runtime.skills.skills[&75]
                    .static_data(4, Some(&mut p.skill_environment.modifier))
                    as usize;
                assert!(progress && !p.skill_hold(75).unwrap().active);
                assert_eq!(created.first(), Some(&main));
                assert_eq!(created[1..], vec![sub; n]);
                assert_eq!(armed.len(), n);
            }
            assert_eq!(retired, created.len());
            assert!(
                p.objects.instances.is_empty()
                    && room.others[0].active.player.objects.instances.is_empty()
            );
        }
    }
    Ok(())
}

/// 原 AIC 的快捷栏、装备和禁止物件表原样生效。第二个房间只经控制席的消息安装 APC 物件。
#[test]
fn at_launcher_grenade_apc() -> Result<()> {
    super::delivery(grenade_apc)
}

/// 在独立测试栈上创建控制席和观察席两份完整副本，沿用相同的原版 APC 输入、装备和创建校验。
fn grenade_apc() -> Result<()> {
    use dnf_game::{
        ai_character::Scripts, character::equipment::EquipmentRules, dungeon::battle::Apc,
    };
    use dnf_protocol::dungeon::MapMonster;
    use std::sync::Arc;
    let (mut assets, _) = sources()?;
    let values = dnf_pvf::monster::ai::OperatingValues::load(&assets.pvf)?;
    let rules = EquipmentRules::load(&assets.pvf)?;
    let items = dnf_pvf::equipment::Catalog::load_runtime(&assets.pvf)?;
    for (index, folder, skill) in [
        (25619, "lancer", 75),
        (25620, "lancer_engineer", 75),
        (25621, "lancer_leader", 75),
        (25621, "lancer_leader", 45),
    ] {
        let (mut room, mut local, mut actor, sender, id) = setup(&mut assets, 0, skill)?;
        let (mut host, _) =
            benchmark_room::setup_monsters(&mut assets, 0, 0, benchmark_room::LORIEN)?;
        let path = format!("aicharacter/_weresist/gunner/{folder}/body.aic");
        let scripts = Arc::new(Scripts::load(&assets.pvf, &values, &path, 0)?);
        let profile = &scripts.character.profile;
        let slot = profile
            .quick_skills
            .iter()
            .position(|v| *v == [skill, 1])
            .context("APC 未登记发动键")?;
        // 以 AIC 实际选择的输入流为准，提前定好朝向，仅发送对应快捷键，保持其原始按住时间。
        let name = if skill == 75 { "lancer" } else { "bomb" };
        let key = scripts
            .character
            .keys
            .iter()
            .find(|k| k.name == name)
            .context("AIC 缺按键流")?;
        let input = dnf_pvf::monster::ai::key::Input::sequence(&assets.pvf.read(&key.file)?)?
            .and_then(|v| v.last().copied())
            .context("KEY 缺按键记录")?;
        let mut controller = dnf_game::ai_character::Controller::new(scripts.clone(), 0);
        let info = MapMonster {
            prefix: 0,
            list_index: 0,
            monster_unique_id: 30000,
            monster_index: index,
            monster_level: profile.identity.level,
            monster_type: 5,
            is_box_monster: 0,
            box_index: 0,
        };
        let pos = actor.player.runtime.position();
        for (scene, owner) in [(&mut host, sender), (&mut room, local.actor_id)] {
            let apc = Apc::from_scripts(
                &assets.pvf,
                &items,
                &rules,
                scripts.clone(),
                info.clone(),
                pos,
                100,
                0,
            )?;
            let battle = &mut scene.combat.battle;
            assert!(battle.apcs.is_empty());
            battle.apcs.push(apc);
            battle.install_control(
                owner,
                Some(Party {
                    id: 1,
                    title: 0,
                    capacity: 4,
                    members: [Some(sender), Some(local.actor_id), None, None],
                    leader: 0,
                }),
                0,
            );
            battle.install_player_native_targets(&mut [&mut actor.player, &mut local.player])?;
        }
        let battle = &mut host.combat.battle;
        let apc_id = battle.apcs[0].identity();
        let mut keys = BindingInputContext::default();
        let mut created = vec![];
        let mut retired = 0;
        let mut out = vec![];
        for t in (0..=5000).step_by(20) {
            let map = room.world.collision_map();
            local.player.update(t, &Default::default(), Some(map))?;
            room.combat.battle.apcs[0]
                .player
                .update(t, &Default::default(), Some(map))?;
            let p = &mut battle.apcs[0].player;
            let b = &mut p.skill_environment.bindings;
            let down = controller
                .press(t, (t == 20).then_some(input), true, None, || 0)
                .any(|code| code == input.code);
            keys.primary.set_key(b.shortcuts[slot], down);
            let held = b.sample(&mut keys, &mut p.runtime, true);
            p.update(t, &held, Some(map))?;
            p.apply_notifications(Some(&mut out))?;
            assert!(p.runtime.cursor_effects().next().is_none());
            battle.create_apc_objects(&assets.pvf, map, &mut actor.player, &[&local.player], t)?;
            battle.collect_peer(id, [0; 2], t, &mut out)?;
            for msg in out.drain(..) {
                let op = msg.opcode;
                if !matches!(op, SET_STATE | CREATE_PASSIVE_OBJECT | DESTROY_OBJECT) {
                    continue;
                }
                if op == CREATE_PASSIVE_OBJECT {
                    let h = PassiveObjectHeader::decode(&msg.body)?;
                    assert_eq!(h.owner, Some(apc_id));
                    assert_eq!(h.identity[0], passive_network(0));
                    assert!(
                        !room
                            .combat
                            .battle
                            .receive_apc_launcher_bomb(local.actor_id, &msg.body)?
                    );
                    created.push(h.index);
                }
                assert!(
                    deliver(&mut room, &mut local, &assets.pvf, sender, 0, msg)?,
                    "APC={index} skill={skill} op={op:X} t={t} {created:?}"
                );
                // deliver 已验证原号及新号重发。
                if op == DESTROY_OBJECT {
                    retired += 1;
                }
            }
            let remote = &mut room.combat.battle.apcs[0].player;
            assert!(remote.objects.take_messages().is_empty());
            for o in battle.apcs[0]
                .player
                .objects
                .instances
                .iter()
                .filter(|o| !o.dead)
            {
                let other = remote
                    .objects
                    .instances
                    .iter()
                    .find(|r| r.network_identity() == o.network_identity())
                    .context("APC 观察席漏收")?;
                assert_eq!(
                    (other.position(), other.received_state),
                    (o.position(), o.received_state),
                    "APC={index} skill={skill} t={t}"
                );
            }
        }
        if skill == 75 {
            let n = battle.apcs[0].player.runtime.skills.skills[&75].static_data(4, None) as usize;
            assert_eq!(created.first(), Some(&22260));
            assert_eq!(created[1..], vec![22261; n]);
        } else {
            assert_eq!(created, [48012, 22206]);
        }
        assert_eq!(created.len(), retired);
        assert!(battle.apcs[0].player.objects.instances.is_empty());
        assert!(
            room.combat.battle.apcs[0]
                .player
                .objects
                .instances
                .is_empty()
        );
        assert!(room.others[0].active.player.objects.instances.is_empty());
    }
    Ok(())
}
