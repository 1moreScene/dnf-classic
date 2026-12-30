//! 在双席施放已完成后，以同一受体的实际命中回调生成 1A、14、0C 与 15，再交另一席的房间分派。
use super::*;
use dnf_game::{
    attack::AttackInfo,
    character::StateRequest,
    combat::{
        character_hit::receive_attack_hit, damage::DamageRules, hit_receive::hit_receive_seed,
    },
    jobs::player::PlayerCharacter,
    random::room_random,
};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, HitPacket, SkillEffectPacket};

/// 第三方攻击在受体本机输入。控制端产生分摊、破盾或预警，队友端核对来源、扣款和物件身份。
pub(super) fn replay(
    id: u8,
    now: i32,
    source: &mut DungeonScene,
    owner: &mut ActiveCharacter,
    peer: &mut DungeonScene,
    recipient: &mut ActiveCharacter,
    a: &Assets,
    burn: bool,
    base: [[f32; 3]; 4],
) -> Result<()> {
    if !matches!(id, 20..=23) {
        return Ok(());
    }
    // 重施跨过完整冷却，先结算受体此前的自然恢复，再将本次攻击的起点同步给观察端。
    if id == 21 {
        for p in [&mut *recipient, &mut source.others[0].active] {
            p.player
                .update(now, &Default::default(), Some(source.world.collision_map()))?;
            p.player.apply_local_notifications()?;
        }
        assert!(recipient.player.runtime.request_hp(2, true)?);
        for msg in udp(recipient.drain_notifications())? {
            assert!(source.receive(10, msg, owner, &a.pvf)?);
        }
        assert_eq!(source.others[0].active.player.runtime.hp.value, 2);
    }
    let r = &mut recipient.player;
    let rules = DamageRules::load(&a.pvf)?;
    let [x, y, _] = r.runtime.position();
    let mut attacker =
        PlayerCharacter::load_initial(&a.pvf, [(x - 60) as f32, y as f32, 0.], 0, 0)?;
    let other = [0x111, 13];
    attacker.runtime.network_identity = Some(other);
    attacker.receive_state(&StateRequest {
        state: CharacterState::NormalAttack,
        arguments: vec![0],
        priority: 0,
        sent: true,
    })?;
    attacker.runtime.resources.install_attack(Some(&AttackInfo {
        hit_attack_type: if burn { 2 } else { 0 },
        attack_type: i32::from(id == 23),
        absolute_damage: if id == 22 { 5000 } else { 100 },
        weapon_damage_apply: false,
        damage_reaction: 1,
        ..Default::default()
    }));
    let mut hit = HitPacket {
        attacker: other,
        target: r.runtime.network_identity.unwrap(),
        contact_x_bits: (x as f32).to_bits(),
        contact_remaining: [y as i16, 0, 10, 10, 10],
        stuck: false,
        random_seed: 0,
    };
    if id == 23 {
        let chance = owner.player.runtime.skills.skills[&23].static_data(2, None) as u32;
        for n in 0..=u16::MAX {
            hit.random_seed = n;
            if room_random(hit_receive_seed(&hit) as u32, 0x18ca6a, 1000) < chance {
                break;
            }
        }
    }
    let before = owner.player.runtime.hp.value;
    let result = receive_attack_hit(&hit, &mut attacker, r, &rules, None)?;
    assert!(result.received);
    let mut out = Vec::new();
    r.apply_notifications(Some(&mut out))?;
    if id == 21 {
        use dnf_protocol::peer::{HpDamagePacket, HpPacket, SET_HP};
        let mut first = 20;
        if burn {
            // 4C1D5B 延时附加绕过 14h。旧版复审里的零实扣报告单作接收对照，不当作复活依据。
            assert!(result.report.is_none());
            let value = result.damage.unwrap();
            assert!(value.damage > r.runtime.hp.value);
            assert_eq!(r.runtime.hp.value, 2);
            if a.touch_controls {
                // 4C1CDA…4C1CF4 的灼伤历时 1000 ms。按实际结算伤害选到能扣完当前 HP 的
                // 采样帧，取整后再多覆盖一点，避免不同穿戴和防御结果把基准与致死拆到两帧。
                let lethal_ms = (r.runtime.hp.value + 1) * 1000 / value.damage;
                first = (lethal_ms / 20 + 1) * 20;
            } else {
                let old = HpDamagePacket {
                    target: hit.target,
                    attacker: hit.attacker,
                    hp: r.runtime.hp.value,
                    damage: value.damage,
                    applied: 0,
                    contact_x_bits: hit.contact_x_bits,
                    contact_remaining: hit.contact_remaining,
                    critical: value.critical,
                    additional: value.recorded_additional_damage,
                    response: 0,
                };
                for msg in udp(vec![old.message()])? {
                    assert!(source.receive(10, msg, owner, &a.pvf)?);
                }
            }
            let shadow = &source.others[0].active.player.runtime;
            assert_eq!(shadow.hp.value, 2);
            assert!(shadow.fountain_aura().is_some());
        } else {
            let packet = result.report.unwrap();
            assert_eq!(packet.hp, 1);
            assert!(packet.damage > packet.applied);
            for msg in udp(vec![packet.message()])? {
                assert!(source.receive(10, msg, owner, &a.pvf)?);
            }
            let shadow = &source.others[0].active.player.runtime;
            assert_eq!(shadow.hp.value, 1);
            assert!(!shadow.common_skills.changes().any(|v| v.kind == 14));
        }
        source.update_auras(owner, &a.pvf, now)?;
        peer.update_auras(recipient, &a.pvf, now)?;
        for (displayed, initial) in party_stats(source, owner, peer, recipient)?
            .into_iter()
            .zip(base)
        {
            for i in 0..3 {
                assert!(displayed[i] > initial[i]);
            }
        }
        let mut fatal = 0;
        let mut restored = 0;
        let mut refreshed_at = None;
        for at in (now + first..now + 10000).step_by(20) {
            // 路由在延时扣血期间恢复。保持 characters 帧末的真实顺序，普通席仍走无重连对照。
            let refreshed = burn && a.touch_controls && at == now + first;
            if refreshed {
                peer.refresh_peer_state();
                peer.collect_status(recipient)?;
            }
            let receiver = &mut recipient.player;
            receiver.update(at, &Default::default(), Some(source.world.collision_map()))?;
            receiver.apply_notifications(Some(&mut out))?;
            let mut frame = recipient.drain_notifications();
            if refreshed {
                frame.append(&mut peer.outgoing);
            }
            frame.append(&mut out);
            out = frame;
            out.retain(|m| matches!(m.opcode, dnf_protocol::peer::SET_HP | SET_STATE));
            let copy = &mut source.others[0].active.player;
            copy.update(at, &Default::default(), Some(source.world.collision_map()))?;
            copy.apply_local_notifications()?;
            if out.is_empty() {
                continue;
            }
            let mut complete = false;
            for msg in udp(std::mem::take(&mut out))? {
                let op = msg.opcode;
                let baseline = refreshed
                    && op == SET_HP
                    && fatal == 0
                    && HpPacket::decode_body(&msg.body)?.decrease == 0;
                if op == SET_HP {
                    let raw = HpPacket::decode_body(&msg.body)?;
                    assert_eq!(raw.identity, hit.target);
                    if raw.requested <= 0 {
                        assert!(raw.decrease > 0);
                        if refreshed && fatal == 0 {
                            assert_eq!(raw.requested + raw.decrease, 2);
                            assert_eq!(refreshed_at, Some(at));
                        }
                        fatal += 1;
                    }
                }
                assert!(source.receive(10, msg, owner, &a.pvf)?);
                if op != dnf_protocol::peer::SET_HP {
                    continue;
                }
                source.update_auras(owner, &a.pvf, at)?;
                let copy = &source.others[0].active.player.runtime;
                assert!(!copy.hp.dead);
                if baseline {
                    assert_eq!(copy.hp.value, 2);
                    refreshed_at = Some(at);
                    assert!(copy.fountain_aura().is_some());
                    continue;
                }
                if copy.hp.value > 1 {
                    restored += 1;
                    assert!(fatal > 0);
                    assert_eq!(restored, 1);
                    assert_eq!(copy.hp.value, recipient.player.runtime.hp.value);
                    assert!(
                        copy.fountain_aura().is_none()
                            && recipient.player.runtime.fountain_aura().is_none()
                    );
                    for clock in [at, at + 300] {
                        source.update_auras(owner, &a.pvf, clock)?;
                        peer.update_auras(recipient, &a.pvf, clock)?;
                        assert_eq!(party_stats(source, owner, peer, recipient)?, base);
                    }
                    complete = true;
                }
            }
            if refreshed {
                assert_eq!(refreshed_at, Some(at), "基准必须先于同帧扣血");
                assert!(fatal > 0, "路由基准与致死请求须同时出现在第 {first} ms");
                assert!(!recipient.player.runtime.hp.dead);
            }
            if complete {
                // 后续独立正恢复仍须由受体控制席提交。观察席不得补算或回送第二份。
                let hp = recipient.player.runtime.hp.value;
                let expected =
                    (hp + 1).min(recipient.player.runtime.attributes.integer("[hp max]")?);
                assert!(expected > hp);
                assert!(recipient.player.runtime.request_hp(expected, true)?);
                let messages = udp(recipient.drain_notifications())?;
                assert_eq!(messages.len(), 1);
                for msg in messages {
                    assert!(source.receive(10, msg, owner, &a.pvf)?);
                }
                let copy = &mut source.others[0].active;
                assert_eq!(copy.player.runtime.hp.value, expected);
                assert!(copy.drain_notifications().is_empty());
                return Ok(());
            }
        }
        anyhow::bail!(
            "生命源泉未完成双席恢复，状态 {:?}，HP {}",
            recipient.player.runtime.action.state,
            recipient.player.runtime.hp.value
        );
    }
    if id == 23 {
        r.update(now + 10, &Default::default(), None)?;
        r.objects.publish_creations(1, &mut out)?;
        out.extend(r.objects.take_messages());
    }
    out.retain(|m| {
        if id == 23 {
            m.opcode == CREATE_PASSIVE_OBJECT
        } else {
            m.opcode == CHANGE_SKILL_EFFECT && m.body.get(4) == Some(&id)
        }
    });
    assert_eq!(out.len(), 1, "保护附加未产生唯一通知 {id}");
    let mut paid = 0;
    for msg in udp(out)? {
        if id == 20 {
            let p = SkillEffectPacket::<21>::decode_body(&msg.body)?;
            paid = i32::from_le_bytes(p.data[8..12].try_into()?);
            assert!(paid > 0);
            assert_eq!(Some(p.identity), owner.player.runtime.network_identity);
        }
        assert!(
            source.receive(10, msg, owner, &a.pvf)?,
            "受体通知没有传回施放席 {id}"
        );
    }
    if id == 20 {
        assert_eq!(before - owner.player.runtime.hp.value, paid);
    } else if id == 22 {
        assert_eq!(result.report.unwrap().applied, 0);
        for p in [&*r, &source.others[0].active.player] {
            assert!(
                p.runtime
                    .common_skills
                    .timed_statuses(now)
                    .all(|v| v.0 != 22)
            );
        }
    } else {
        // 标记的接收与物件工厂生成 24012 分两次进行，两端都由原消息中的受体持有。
        for index in [48012, 24012] {
            if index == 24012 {
                r.objects.advance(now + 1500, r.runtime.position(), true)?;
                let out = r
                    .objects
                    .take_messages()
                    .into_iter()
                    .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
                    .collect::<Vec<_>>();
                assert_eq!(out.len(), 1);
                for msg in udp(out)? {
                    assert!(source.receive(10, msg, owner, &a.pvf)?);
                }
            }
            let mut ids = vec![];
            for p in [&*r, &source.others[0].active.player] {
                let o = p
                    .objects
                    .instances
                    .iter()
                    .find(|o| o.definition.index == index)
                    .unwrap();
                assert_eq!(o.position()[0], x - 60);
                ids.push(o.network_identity().unwrap());
            }
            assert_eq!(ids[0], ids[1]);
        }
    }
    Ok(())
}

/// 两套场景分别检查施法者、受体的本机与对端，区分职业属性与光环贡献。
pub(super) fn party_stats(
    source: &DungeonScene,
    owner: &ActiveCharacter,
    peer: &DungeonScene,
    recipient: &ActiveCharacter,
) -> Result<[[f32; 3]; 4]> {
    Ok([
        speeds(owner)?,
        speeds(&source.others[0].active)?,
        speeds(recipient)?,
        speeds(&peer.others[0].active)?,
    ])
}

/// 读取实际投影给动作和受击的两项倍率与硬直。
fn speeds(p: &ActiveCharacter) -> Result<[f32; 3]> {
    let runtime = &p.player.runtime;
    let attrs = &runtime.attributes;
    let motion = &runtime.resources.attributes;
    let recovery = attrs.integer("[hit recovery]")?;
    assert_eq!(motion.attack_speed, attrs.action_speed("[attack speed]")?);
    assert_eq!(motion.movement_speed, attrs.action_speed("[move speed]")?);
    assert_eq!(runtime.damage.recovery, recovery);
    Ok([
        attrs.get("[attack speed]")?.multiplier,
        attrs.get("[move speed]")?.multiplier,
        recovery as f32,
    ])
}

/// 两端分别以本机角色为首位。等第一次冷却结束后重学，触控再次指定同一持有者，核对施放者和受体的投影。
pub(super) fn recast(
    mut now: i32,
    source: &mut DungeonScene,
    owner: &mut ActiveCharacter,
    peer: &mut DungeonScene,
    recipient: &mut ActiveCharacter,
    touch: &mut Support,
    a: &Assets,
    stock: &mut Item,
) -> Result<i32> {
    use crate::dungeon::skill_render_test::monk_apparition::consume;
    // 模拟两次频道扣料成功及背包回执，保留真实的在途门和再次施放时的材料校验。
    consume(&mut owner.player, 21, stock)?;
    source.update_auras(owner, &a.pvf, now)?;
    peer.update_auras(recipient, &a.pvf, now)?;
    let (_, before) = recipient.player.runtime.fountain_aura().unwrap();
    let original = [
        speeds(owner)?,
        speeds(&peer.others[0].active)?,
        speeds(recipient)?,
        speeds(&source.others[0].active)?,
    ];
    let next = now + owner.player.runtime.skills.skills[&21].remaining_cool_time(now) + 1;
    let mut out = vec![];
    while owner.player.runtime.action.state != CharacterState::Standing {
        now += 20;
        assert!(now < next);
        touch.frame(&mut owner.player, now, &mut out)?;
    }
    touch.frame(&mut owner.player, next, &mut out)?;
    for msg in udp(out)? {
        assert!(peer.receive(9, msg, recipient, &a.pvf)?);
    }
    for caster in [&mut *owner, &mut peer.others[0].active] {
        caster.player.install_skills(&a.pvf, &[[21, 5]])?;
    }
    source.update_auras(owner, &a.pvf, next)?;
    peer.update_auras(recipient, &a.pvf, next)?;
    assert_eq!(before, recipient.player.runtime.fountain_aura().unwrap().1);
    assert_eq!(
        owner.player.shortcut_status(21, 0).reason,
        None,
        "第二次施放"
    );
    assert_eq!(owner.player.runtime.action.state, CharacterState::Standing);
    touch.start(&mut owner.player, 21);
    let mut out = vec![];
    now = next;
    loop {
        now += 10;
        assert!(
            now - next < 3000,
            "施放未到选人，动作 {:?}，通知 {out:?}，剩余 MP {}",
            owner.player.runtime.action.state,
            owner.player.usage.mp.value
        );
        touch.frame(&mut owner.player, now, &mut out)?;
        if owner.player.runtime.personal_cast().is_some() {
            touch.direction(TouchPhase::Moved, [60, 0]);
            now += 10;
            touch.frame(&mut owner.player, now, &mut out)?;
            touch.direction(TouchPhase::Ended, [0, 0]);
            break;
        }
    }
    consume(&mut owner.player, 21, stock)?;
    assert!(
        peer.others[0]
            .active
            .player
            .skill_environment
            .inventory
            .take_request()
            .is_none()
    );
    source.deliver_party_effects(owner, 9)?;
    recipient.player.runtime.resources.now_ms = now;
    out.extend(owner.drain_notifications());
    for msg in udp(out)? {
        assert!(peer.receive(9, msg, recipient, &a.pvf)?);
    }
    source.update_auras(owner, &a.pvf, now)?;
    peer.update_auras(recipient, &a.pvf, now)?;
    let (_, after) = recipient.player.runtime.fountain_aura().unwrap();
    assert_ne!(before, after);
    assert_eq!(
        after,
        source.others[0]
            .active
            .player
            .runtime
            .fountain_aura()
            .unwrap()
            .1
    );
    for (p, old) in [
        &*owner,
        &peer.others[0].active,
        &*recipient,
        &source.others[0].active,
    ]
    .into_iter()
    .zip(original)
    {
        let current = speeds(p)?;
        for i in 0..3 {
            let expected = (after[i] - before[i]) as f32 * if i < 2 { 0.001 } else { 1. };
            assert!(
                (current[i] - old[i] - expected).abs() < 1e-6,
                "{} {i} {current:?} {old:?}",
                p.actor_id
            );
        }
    }
    Ok(now)
}
