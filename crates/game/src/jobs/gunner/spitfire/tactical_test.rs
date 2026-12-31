//! 真实技能表、角色输入、控制席物件创建与观察席回放。
use super::*;
use crate::jobs::basic::BasicJob;
use crate::{
    character::{StateRequest, skill_use::SkillShortcut},
    input::BindingInputContext,
    jobs::player::PlayerCharacter,
};
use dnf_protocol::peer::APC_NETWORK;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, SET_STATE, SetStatePacket};

/// 两端使用彼此独立的 CHR、技能表和物件表。
fn actor(a: &Archive, skill: i32, level: u8, peer: bool) -> Result<PlayerCharacter> {
    actor_for_job(a, BasicJob::Gunner, skill, level, peer)
}

/// 用相同房间和材料安装角色各自的 CHR 与 SKL。
fn actor_for_job(
    a: &Archive,
    job: BasicJob,
    skill: i32,
    level: u8,
    peer: bool,
) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, job.native_code(), [300., 300., 0.], 0, 0, 60, 4)?;
    p.runtime.network_identity = Some([APC_NETWORK, 11]);
    p.objects.install_scene([APC_NETWORK, 11], peer, [].into());
    p.runtime.controlling = !peer;
    p.install_skills(a, &[[skill as u8, level]])?;
    p.runtime.skill_input.entries[0] = Some(skill);
    p.skill_camera_origin([11, 101]);
    if !peer {
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 169,
                id: 3037,
                additional: 9,
                ..Default::default()
            });
    }
    p.update(0, &Default::default(), None)?;
    Ok(p)
}

/// 使用与游戏相同的快捷栏采样和本机通知。
fn frame(p: &mut PlayerCharacter, t: i32, key: bool) -> Result<()> {
    let mut keys = BindingInputContext::default();
    let b = &mut p.skill_environment.bindings;
    keys.primary.set_key(b.shortcuts[0], key);
    let held = b.sample(&mut keys, &mut p.runtime, true);
    p.update(t, &held, None)?;
    p.apply_local_notifications()?;
    p.objects.advance(t, p.runtime.position(), true)
}

/// 观察席只消费两段 05，不消耗材料。
fn cast(p: &mut PlayerCharacter, args: Vec<i32>) -> Result<()> {
    p.receive_state(&StateRequest {
        state: CharacterState::Casting,
        arguments: args,
        priority: 1,
        sent: true,
    })
}

/// 设备角色编号、尾部、重放检测均经实际接收 API。
fn submit<const N: usize>(
    peer: &mut PlayerCharacter,
    body: &[u8],
    t: i32,
) -> Result<StationaryObjectPacket<N>> {
    let p = StationaryObjectPacket::<N>::decode_body(body)?;
    let mut bad = p.clone();
    bad.data[N - 1] ^= 1;
    assert!(!peer.receive_skill_object(bad, 0, t)?);
    assert!(peer.receive_skill_object(p.clone(), 0, t)?);
    assert!(!peer.receive_skill_object(p.clone(), 0, t)?);
    Ok(p)
}

/// 改动实际等级列及静态列，验证碰触后产生一个眩晕判定和独立的 FireExplosion。
#[test]
fn flash_mine_packet_and_contact() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut host = actor(&a, FLASH, 3, false)?;
    let mut peer = actor(&a, FLASH, 3, true)?;
    // 延迟 04h 时 15h 建雷位置仍以施放席为准。
    peer.runtime.physics.axes[0].position += 6.;
    for p in [&mut host, &mut peer] {
        let s = p.runtime.skills.skills.get_mut(&FLASH).unwrap();
        s.data.static_data[1] = 4321;
        s.data.static_data[3] = 177;
        for (i, n) in [515, 380, 673, 58, 1812].into_iter().enumerate() {
            s.data.level_info[i][2] = n;
        }
    }
    let s = peer.runtime.skills.skills[&FLASH].data.static_data.clone();
    cast(&mut peer, vec![0, 0, FLASH, s[4], s[0], 3, 2, 2])?;
    cast(&mut peer, vec![1])?;
    frame(&mut host, 1, true)?;
    assert_eq!(host.runtime.casting.unwrap().skill, FLASH);
    let mut now = 1;
    while host.objects.instances.is_empty() && now < 1000 {
        now += 10;
        frame(&mut host, now, false)?;
    }
    let mut out = vec![];
    host.objects.publish_creations(0, &mut out)?;
    assert_eq!(out.len(), 1);
    let mine = submit::<18>(&mut peer, &out[0].body, now)?;
    assert_eq!(mine.index, 22242);
    assert_eq!(
        peer.objects.instances[0].position(),
        mine.position.map(i32::from)
    );
    assert_eq!(mine.parameter, 4321);
    assert_eq!(mine.data[6..8], 190u16.to_le_bytes());
    for p in [&mut host, &mut peer] {
        let o = &mut p.objects.instances[0];
        assert_eq!(o.object_layers().len(), 3);
        o.flash_contact(now)?;
        assert_eq!(
            o.received_state,
            Some(if p.runtime.controlling { 3 } else { 2 })
        );
    }
    out.clear();
    host.objects.publish_creations(0, &mut out)?;
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].opcode, SET_STATE);
    peer.objects
        .receive_object_state(&SetStatePacket::decode_body(&out[0].body)?, now)?;
    for p in [&mut host, &mut peer] {
        let o = &p.objects.instances[0];
        let a = &o.attack.as_ref().unwrap().active_status[0];
        assert_eq!((a.probability, a.level, a.duration), (673. * 0.1, 58, 1812));
        p.objects.advance(now + 176, p.runtime.position(), true)?;
        assert_eq!(p.objects.instances.len(), 1);
        p.objects.advance(now + 177, p.runtime.position(), true)?;
        let mine = &mut p.objects.instances[0];
        let pos = mine.position();
        let flash = mine
            .take_spitfire_flash(pos, now + 177, |_, _| false)
            .context("missing mine flash")?;
        assert_eq!(flash.sample(now + 277), Some([255, 255, 255, 75]));
        assert!(
            mine.take_spitfire_flash(pos, now + 178, |_, _| true)
                .is_none()
        );
    }
    out.clear();
    host.objects.publish_creations(0, &mut out)?;
    assert_eq!(out.len(), 1);
    let exp = submit::<4>(&mut peer, &out[0].body, now + 177)?;
    assert_eq!(exp.index, 22243);
    assert_eq!(exp.data[2..4], 415u16.to_le_bytes());
    for p in [&host, &peer] {
        assert_eq!(p.objects.instances.len(), 2);
    }
    Ok(())
}

/// 枪数、间隔、落点与每发固定攻击均出自原始角色入口；观察席被动接收同一路径。
#[test]
fn niel_scope_party_and_interrupt() -> Result<()> {
    niel_party_for_job(BasicJob::Gunner)
}

/// 78 女枪与男枪共用准星，控制席显示与观察席清场也要分别经过女枪的真实入口。
#[test]
fn at_spitfire_catalog_niel_party() -> Result<()> {
    niel_party_for_job(BasicJob::AtGunner)
}

/// 准星可用首帧和第二发的间隔截止帧各按一次，不靠之后反复按键补发。
#[test]
fn niel_first_ready_frame() -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for job in [BasicJob::Gunner, BasicJob::AtGunner] {
        let mut p = actor_for_job(&a, job, NIEL, 1, false)?;
        let interval = p.runtime.skills.skills[&NIEL].static_data(2, None);
        frame(&mut p, 1, true)?;
        let mut device = BindingInputContext::default();
        let x = p.skill_environment.bindings.keys[&(LogicalKey::Attack as i32)].key;
        let mut shots = Vec::new();
        for now in (11..3000).step_by(10) {
            let ready = p
                .objects
                .instances
                .iter()
                .any(|o| o.definition.index == 22245 && o.scope_ready(now));
            device.primary.set_key(x, ready);
            let held = p
                .skill_environment
                .bindings
                .sample(&mut device, &mut p.runtime, true);
            p.update(now, &held, None)?;
            if ready {
                assert!(p.runtime.checker.commands[p.runtime.bindings.attack].state == 1);
                assert!(
                    p.objects
                        .instances
                        .iter()
                        .any(|o| o.definition.index == 22246)
                );
                shots.push(now);
            }
            p.apply_local_notifications()?;
            p.objects.advance(now, p.runtime.position(), true)?;
            if shots.len() == 2 {
                break;
            }
        }
        assert_eq!(shots.len(), 2);
        assert_eq!(shots[1] - shots[0], interval);
        assert_eq!(p.usage.counted_skill_uses, 1);
    }
    Ok(())
}

/// 经 05h、15h 流转，检查额外输入仍能开枪、只扣一次材料和本机装填显示。
fn niel_party_for_job(job: BasicJob) -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut host = actor_for_job(&a, job, NIEL, 1, false)?;
    let mut peer = actor_for_job(&a, job, NIEL, 1, true)?;
    for p in [&mut host, &mut peer] {
        let s = p.runtime.skills.skills.get_mut(&NIEL).unwrap();
        s.data.static_data[1] = 2;
        s.data.static_data[2] = 830;
        s.data.level_info[0][0] = 3489;
        s.data.level_info[1][0] = 624;
    }
    let prep = peer.runtime.skills.skills[&NIEL].data.static_data[8];
    cast(&mut peer, vec![0, 0, NIEL, prep, -1, 3, 3, 3])?;
    check_radio(&peer, "radioappear1.ani")?;
    cast(&mut peer, vec![1])?;
    let mut fired = 0;
    let mut first = None;
    for t in (1..3000).step_by(10) {
        let repeat = matches!(host.skill_shortcut(NIEL).0, SkillShortcut::InputOnly);
        if repeat {
            let key = host.shortcut_status(NIEL, 0);
            assert_eq!((key.reason, key.mp), (None, 0));
        }
        let fire = t == 1 || repeat;
        frame(&mut host, t, fire)?;
        peer.objects.advance(t, peer.runtime.position(), true)?;
        let mut out = vec![];
        host.objects.publish_creations(0, &mut out)?;
        for msg in out {
            match msg.opcode {
                CREATE_PASSIVE_OBJECT => {
                    let p = submit::<10>(&mut peer, &msg.body, t)?;
                    match p.index {
                        22245 => {
                            assert_eq!(p.position, [331, 251, 0]);
                            assert_eq!(p.parameter, 2);
                            assert_eq!(p.data[..2], 830u16.to_le_bytes());
                            assert_eq!(
                                host.skill_environment.inventory.take_request().unwrap()[0].amount,
                                2
                            );
                        }
                        22246 => {
                            assert_eq!(
                                p.parameter,
                                host.runtime.skills.skills[&NIEL].fixed_damage(0, None)
                            );
                            assert_eq!(p.data[..4], (624f32 * 0.1).to_le_bytes());
                            assert_eq!(
                                host.runtime.resources.motions.object_damage_type(),
                                Some(1)
                            );
                            assert_eq!(host.camera_position(), p.position.map(i32::from));
                            if let Some(time) = first {
                                assert!(t - time >= 830);
                            } else {
                                first = Some(t);
                            }
                            fired += 1;
                        }
                        _ => panic!("unexpected object"),
                    }
                }
                SET_STATE => peer
                    .objects
                    .receive_object_state(&SetStatePacket::decode_body(&msg.body)?, t)?,
                _ => {}
            }
        }
        assert!(
            peer.objects
                .instances
                .iter()
                .all(|o| o.sniping_hud().is_none())
        );
        if let Some(hud) = host.objects.instances.iter().find_map(|o| o.sniping_hud()) {
            assert_eq!(hud.gauge[2], 830);
            if !hud.appearing {
                assert_eq!(hud.bullets, [fired, 2]);
            }
            if first == Some(t) || fired == 2 {
                assert!(hud.shell.is_some());
                assert_eq!(hud.gauge[1], 0);
            }
        }
        if fired == 2 {
            check_radio(&host, "radioappear1.ani")?;
            assert!(host.skill_environment.inventory.take_request().is_none());
            assert!(peer.skill_environment.inventory.take_request().is_none());
            break;
        }
    }
    assert_eq!(fired, 2);
    for p in [&mut host, &mut peer] {
        p.leave_room_objects(p.runtime.resources.now_ms)?;
        assert!(p.runtime.resources.motions.object_damage_type().is_none());
        assert!(
            p.gunner_actions
                .tactical
                .as_ref()
                .unwrap()
                .niel
                .scope
                .is_none()
        );
        assert!(
            p.effects
                .animations
                .iter()
                .all(|e| !e.path.contains("/nielsniping/radio"))
        );
        // 战斗换房先退出技能，再由 place_in_scene 重建实际物件世界。
        p.place_in_scene(9, p.runtime.resources.now_ms, [320, 300])?;
        assert!(p.objects.instances.is_empty());
        assert_eq!(p.runtime.action.state, CharacterState::Standing);
    }
    Ok(())
}

/// 出现和撤收都沿面向偏移，瞄准期间保留无线电主层的最后一帧。
fn check_radio(p: &PlayerCharacter, name: &str) -> Result<()> {
    let layers = p
        .effects
        .animations
        .iter()
        .filter(|e| e.path.contains("/nielsniping/radio"));
    for e in layers.clone() {
        assert_eq!(e.offset, [83, 0]);
        assert_eq!(
            e.animation.detach_on_finish,
            !e.path.ends_with("radioappear1.ani")
        );
    }
    assert!(
        layers
            .into_iter()
            .any(|e| e.attached && e.path.ends_with(name))
    );
    Ok(())
}

/// 77 通过真实输入、1A 空通知、身体接触、15 第二归属和带延迟的 05 走完一次主动引爆。
#[test]
fn c4_attach_hold_and_detonate() -> Result<()> {
    c4_for_job(BasicJob::Gunner)
}

/// 女枪的投掷动作和攻击框单独加载，命中光、附着和引爆仍要在两席各走一次。
#[test]
fn at_spitfire_c4_attach_hold_and_detonate() -> Result<()> {
    c4_for_job(BasicJob::AtGunner)
}

/// 对照男、女弹药专家各自的角色和技能表，检查命中图形与炸弹的独立时钟。
fn c4_for_job(job: BasicJob) -> Result<()> {
    use crate::{
        character::equipment_effects::{AuraActor, AuraChanges},
        collision::CollisionBox,
        combat::target_kind::TargetKind,
        jobs::gunner::GunnerState,
        passive_object::GraphicObject,
    };
    use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, SkillEffectPacket};
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut host = actor_for_job(&a, job, C4, 2, false)?;
    let mut peer = actor_for_job(&a, job, C4, 2, true)?;
    // 只冻结测试角色的自动恢复时钟。长按跨过自然回蓝时刻时仍能精确检查没有重复消费。
    crate::global::state::SetPause(
        &mut host.runtime.regeneration_clock, crate::character::state::PauseKind::Full, 0,
    )?;
    let before = host.usage.mp.value;
    for p in [&mut host, &mut peer] {
        let s = p.runtime.skills.skills.get_mut(&C4).unwrap();
        s.data.static_data[5] = 50;
        s.data.level_info[1][1] = 130;
        s.data.level_info[2][1] = 312;
        s.data.level_info[3][1] = 174;
    }
    let state = CharacterState::for_job(GunnerState::C4Remote);
    peer.receive_state(&StateRequest {
        state,
        arguments: vec![1],
        priority: 1,
        sent: true,
    })?;
    let mut thrown = None;
    for now in (1..1200).step_by(10) {
        let mut keys = BindingInputContext::default();
        let b = &mut host.skill_environment.bindings;
        keys.primary.set_key(b.shortcuts[0], now == 1);
        let held = b.sample(&mut keys, &mut host.runtime, true);
        host.update(now, &held, None)?;
        let mut out = vec![];
        host.apply_notifications(Some(&mut out))?;
        for msg in out.iter().filter(|msg| msg.opcode == CHANGE_SKILL_EFFECT) {
            let packet = SkillEffectPacket::<0>::decode_body(&msg.body)?;
            // 同号两字节是格斗家的调整速度，异号、异主和控制席回环也不能消费准备段。
            assert!(!peer.receive_word_skill_effect(SkillEffectPacket {
                identity: packet.identity,
                skill: packet.skill,
                data: 100u16.to_le_bytes(),
            })?);
            assert!(!peer.receive_empty_skill_effect(SkillEffectPacket {
                skill: u8::MAX,
                ..packet
            })?);
            assert!(!peer.receive_empty_skill_effect(SkillEffectPacket {
                identity: [u16::MAX; 2],
                ..packet
            })?);
            assert!(!host.receive_empty_skill_effect(packet)?);
            assert!(peer.receive_empty_skill_effect(packet)?);
            assert!(!peer.receive_empty_skill_effect(packet)?);
            thrown = Some(now);
        }
        if thrown.is_some() {
            break;
        }
    }
    let now = thrown.context("missing C4 throw notification")?;
    assert_eq!(
        host.skill_environment.inventory.take_request().unwrap()[0].amount,
        1
    );
    let mp = host.usage.mp.value;
    assert!(mp < before);
    let target = [0x222, 17];
    let at = [377, 300, 0];
    let peer_at = [382, 297, 0];
    let target_actor = crate::action::Candidate {
        key: Key::Monster(target),
        network: Some(target),
        kind: crate::action::Kind::Monster(1),
        team: Some(1),
        position: [401, 329, 10],
        right: true,
        level: 60,
        hp: Some(100),
        max: Some(100),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    };
    for (p, observed) in [(&mut host, at), (&mut peer, peer_at)] {
        // 安装目标的下一帧场景，不能用空场景代替仍在移动的受体。
        p.objects.install_scene(
            [APC_NETWORK, 11],
            !p.runtime.controlling,
            [target_actor].into(),
        );
        // 首次 STUCK 不得消耗本次投掷，随后的实际命中及重复接触只登记一次。
        for stuck in [true, false, false] {
            p.gunner_body_contact(
                || {
                    Some(crate::combat::target_kind::BodyTarget {
                        key: Key::Monster(target),
                        at: observed,
                        height: 120,
                        kind: TargetKind::Boss,
                        armor: false,
                    })
                },
                CollisionBox {
                    origin: [370., 291., 52.],
                    size: [14., 6., 16.],
                },
                stuck,
            )?;
            if stuck {
                assert!(p.objects.effects.is_empty());
                assert!(!p.objects.has_attached_slow());
            }
        }
        // 两次有效回调只能登记一次命中光。X、Z 取交集中心，Y 取各席看到的受体脚底。
        let [hit] = p.objects.effects.as_slice() else {
            anyhow::bail!("C4 命中图形数量错误")
        };
        assert!(hit.independent && hit.path.ends_with("c4remote/hit.ani"));
        let reference = hit.reference.context("C4 命中图形缺少受体引用")?;
        assert_eq!(reference.object, GraphicObject::Network(target));
        assert!(!reference.before);
        assert_eq!(hit.position, [377, observed[1], 60]);
        assert_eq!(hit.right, p.runtime.resources.facing == Direction::Right);
        assert_eq!(hit.animation.frame, Some(0));
        assert!(p.effects.stationary.is_empty());
    }
    let mut created = vec![];
    host.objects.publish_creations(0, &mut created)?;
    assert_eq!(created.len(), 1);
    let packet = StationaryObjectPacket::<10>::decode_with_secondary(&created[0].body, target)?;
    let packet_position = packet.position;
    assert_eq!(packet.position, [377, 301, 68]);
    assert_eq!(
        packet.data,
        [17u16, 0x222, 130, 156, 87]
            .map(u16::to_le_bytes)
            .concat()
            .as_slice()
    );
    assert!(peer.receive_skill_object(packet.clone(), 0, now)?);
    assert!(!peer.receive_skill_object(packet, 0, now)?);
    let actors = [AuraActor {
        identity: target,
        position: at,
        team: 1,
        excluded: false,
    }];
    for p in [&mut host, &mut peer] {
        let mut changes = vec![];
        assert!(p.has_auras());
        p.objects.instances[0].c4_changes(&actors, &mut changes, &mut AuraChanges::default());
        assert_eq!(
            changes
                .iter()
                .map(|(_, n)| (n.kind, n.value))
                .collect::<Vec<_>>(),
            [(11, -156.), (10, -87.)]
        );
        p.receive_state(&StateRequest {
            state: CharacterState::Standing,
            arguments: vec![],
            priority: 1,
            sent: true,
        })?;
    }
    frame(&mut host, now + 10, false)?;
    assert_eq!(host.objects.instances[0].position(), [401, 330, 78]);
    peer.objects
        .advance(now + 10, peer.runtime.position(), true)?;
    // 521B70：包内坐标减接收时所见的受体位置，522D96：跟随新的受体坐标。
    assert_eq!(
        peer.objects.instances[0].position(),
        std::array::from_fn(
            |i| target_actor.position[i] + i32::from(packet_position[i]) - peer_at[i]
        )
    );
    assert_eq!(host.shortcut_status(C4, 0).mp, 0);
    let mut casting = false;
    for t in ((now + 20)..(now + 1600)).step_by(10) {
        frame(&mut host, t, true)?;
        // 受体已移动，命中图形按原坐标播完三帧，不能随炸弹一起移动或等到引爆才回收。
        match t - now {
            70 | 140 => {
                let hit = &host.objects.effects[0];
                assert_eq!(hit.position, [377, 300, 60]);
                assert_eq!(hit.animation.frame, Some(((t - now) / 70) as usize));
            }
            210 => {
                assert!(host.objects.effects.is_empty());
                assert_eq!(host.objects.instances[0].c4_target(), Some(target));
            }
            _ => {}
        }
        if host
            .runtime
            .casting
            .is_some_and(|c| c.skill == C4 && c.phase == CastingPhase::Casting)
        {
            casting = true;
            break;
        }
    }
    assert!(casting);
    assert_eq!(host.usage.mp.value, mp);
    assert!(host.skill_environment.inventory.take_request().is_none());
    let time = host.runtime.resources.now_ms;
    let msg = host
        .objects
        .take_messages()
        .into_iter()
        .find(|m| m.opcode == SET_STATE)
        .context("missing C4 delay")?;
    let state = SetStatePacket::decode_body(&msg.body)?;
    assert_eq!((state.state, state.arguments.as_slice()), (3, &[0][..]));
    peer.objects.receive_object_state(&state, time)?;
    peer.objects.advance(time, peer.runtime.position(), true)?;
    for p in [&mut host, &mut peer] {
        assert!(
            p.objects
                .effects
                .iter()
                .all(|e| !e.path.ends_with("c4remote/hit.ani"))
        );
        let o = &mut p.objects.instances[0];
        assert_eq!(o.body_scale(), 130. * 0.01);
        assert_eq!(
            o.take_native_contact_for(Key::Monster(target)).is_some(),
            p.runtime.controlling
        );
        assert!(o.take_native_contact_for(Key::Monster(target)).is_none());
        let mut changes = vec![];
        o.c4_changes(&actors, &mut changes, &mut AuraChanges::default());
        assert!(changes.is_empty());
        assert!(!p.has_auras());
    }
    Ok(())
}

/// 决斗场表在实例化时切换，生成的准星参数不沿用地下城的五发和方向速度。
#[test]
fn niel_arena_and_timeout() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut p = actor(&a, NIEL, 1, false)?;
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    p.install_pvp_skills(&a, &table, &[])?;
    let s = p.runtime.skills.skills.get_mut(&NIEL).unwrap();
    s.data.static_data[3] = 720;
    let prep = s.data.static_data[8];
    cast(&mut p, vec![0, 0, NIEL, prep, -1, 3, 3, 3])?;
    cast(&mut p, vec![1])?;
    let mut out = vec![];
    p.objects.publish_creations(0, &mut out)?;
    let scope = StationaryObjectPacket::<10>::decode_body(&out[0].body)?;
    assert_eq!(scope.parameter, 3);
    assert_eq!(
        scope.data,
        [1500u16, 250, 150, 640, 320]
            .map(u16::to_le_bytes)
            .concat()
            .as_slice()
    );
    let mut closing = false;
    for t in (10..2400).step_by(10) {
        frame(&mut p, t, false)?;
        if !closing
            && p.effects
                .animations
                .iter()
                .any(|e| e.path.ends_with("radiodisappear1.ani"))
        {
            check_radio(&p, "radiodisappear1.ani")?;
            closing = true;
        }
    }
    assert!(closing);
    assert!(p.runtime.casting.is_none());
    assert!(p.runtime.resources.motions.object_damage_type().is_none());
    assert!(
        !p.objects
            .instances
            .iter()
            .any(|o| !o.dead && matches!(o.definition.index, 22245 | 22246))
    );
    Ok(())
}

/// 用共用次输入设备模拟触屏的按下、松开和左右摇杆，逐发核对普攻、技能与技能栏三条入口。
#[test]
fn niel_secondary_device_aim_release() -> Result<()> {
    use crate::character::input::LogicalKey;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for right in [false, true] {
        let mut p = actor(&a, NIEL, 1, false)?;
        let mut keys = BindingInputContext {
            secondary: Some(Default::default()),
            ..Default::default()
        };
        let mut shots = vec![];
        let direction = if right {
            LogicalKey::Right
        } else {
            LogicalKey::Left
        };
        for t in (1..=3201).step_by(10) {
            let b = &mut p.skill_environment.bindings;
            let device = keys.secondary.as_mut().unwrap();
            device.set_key(b.shortcuts[0], matches!(t, 1 | 1201 | 3001));
            for (button, pressed) in [
                (direction, (701..901).contains(&t)),
                (LogicalKey::Attack, t == 1001),
                (LogicalKey::Skill, t == 2001),
            ] {
                device.set_key(b.keys[&(button as i32)].key, pressed);
            }
            let held = b.sample(&mut keys, &mut p.runtime, true);
            p.update(t, &held, None)?;
            p.apply_local_notifications()?;
            let mut out = vec![];
            p.objects.publish_creations(0, &mut out)?;
            for msg in out.iter().filter(|m| m.opcode == CREATE_PASSIVE_OBJECT) {
                let packet = StationaryObjectPacket::<10>::decode_body(&msg.body)?;
                if packet.index == 22246 {
                    assert_eq!(packet.position[0] > 331, right);
                    assert_ne!(packet.position[0], 331);
                    shots.push(t);
                }
            }
            if t == 1201 {
                assert!(matches!(p.skill_shortcut(NIEL).0, SkillShortcut::Disabled));
                assert!(p.runtime.casting.is_some());
            }
        }
        assert_eq!(shots, [1001, 2001, 3001]);
        assert_eq!(
            p.skill_environment.inventory.take_request().unwrap()[0].amount,
            2
        );
        p.leave_room_objects(3202)?;
        assert!(p.runtime.resources.motions.object_damage_type().is_none());
    }
    Ok(())
}

/// 22244 同一批次的 05 与 13 按实际目标消费一次，旁人仍能被爆炸主 ANI 命中。
#[test]
fn c4_character_direct_then_area() -> Result<()> {
    use crate::combat::hit_history::HitHistory;
    use dnf_protocol::peer::HitPacket;
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let def = Arc::new(ObjectDefinition::load(&a, SpitfireObject::C4Remote as u32)?);
    let owner = [APC_NETWORK, 11];
    let target = [APC_NETWORK, 22];
    let other = [APC_NETWORK, 33];
    let mut p = StationaryObjectPacket::<0> {
        identity: [u16::MAX, 0],
        owner: Some(owner),
        parameter: 543,
        index: SpitfireObject::C4Remote as u16,
        position: [333, 301, 68],
        direction: ObjectDirection::Left,
        data: [],
    };
    let data = [target[1], target[0], 127, 52, 31]
        .map(u16::to_le_bytes)
        .concat();
    let mut host = ObjectWorld::default();
    let mut peer = ObjectWorld::default();
    host.install_scene(owner, false, [].into());
    host.spawn_skill_stationary(def.clone(), p.clone(), data.clone(), 15, true)?;
    host.instances[0].attach_c4(Key::Character(target), [333, 300, 0])?;
    let mut out = vec![];
    host.publish_creations(0, &mut out)?;
    let message = StationaryObjectPacket::<10>::decode_with_secondary(&out[0].body, target)?;
    p.identity = message.identity;
    peer.install_scene(owner, true, [].into());
    peer.spawn_skill_stationary(def, p.clone(), message.data.to_vec(), 15, false)?;
    peer.instances[0].attach_c4(Key::Character(target), [333, 300, 0])?;
    host.instances[0].detonate_c4(0, 31)?;
    host.advance(31, [300, 300, 0], true)?;
    let msg = host
        .take_messages()
        .into_iter()
        .find(|m| m.opcode == SET_STATE)
        .context("missing C4 state")?;
    peer.receive_object_state(&SetStatePacket::decode_body(&msg.body)?, 31)?;
    let o = &mut host.instances[0];
    assert!(o.pending_character_contact(target));
    assert!(!o.pending_character_contact(other));
    let (bounds, flags) = o.take_native_contact_for(Key::Character(target)).unwrap();
    assert_eq!(flags, [1, 1]);
    assert!(o.take_native_contact_for(Key::Character(target)).is_none());
    let (contact_x_bits, contact_remaining) =
        crate::combat::hit_dispatch::quantize_hit_contact(bounds);
    let mut h = HitPacket {
        attacker: p.identity,
        target: other,
        contact_x_bits,
        contact_remaining,
        stuck: false,
        random_seed: 0,
    };
    let remote = &mut peer.instances[0];
    assert!(remote.attack_enabled);
    assert!(!remote.accept_character_contact(&h));
    h.target = target;
    assert!(remote.accept_character_contact(&h));
    assert!(!remote.accept_character_contact(&h));
    assert!(!remote.native_contact_only());
    assert!(
        remote
            .history
            .objects
            .contains(&HitHistory::party_target(target))
    );
    assert!(
        !remote
            .history
            .objects
            .contains(&HitHistory::party_target(other))
    );
    Ok(())
}

#[path = "c4_stock_test.rs"]
mod c4_stock_test;
