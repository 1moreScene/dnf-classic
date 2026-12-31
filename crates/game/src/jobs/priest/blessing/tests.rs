//! 使用同版本原表验证施法者与受体分离、换武器、控制端恢复、净化及决斗场读列。
use super::*;
use crate::{
    attack::AttackInfo,
    character::{
        active_status::ActiveStatusSource, equipment::EquipmentRules,
        equipment_effects::StatusProjection,
    },
    jobs::player::PlayerCharacter,
    skill::{SkillDataSource, SkillModification},
};
use dnf_pvf::{Archive, KeyMaterial, character::Document, equipment::Catalog};

/// 只使用本地原版 PVF，缺资源应令测试失败。
fn archive() -> Result<Archive> {
    Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &KeyMaterial::default(),
    )
}

/// 固定网络身份和四维以观察修正，其他属性取 CHR。
fn actor(a: &Archive, seat: u16) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(a, 4, [300., 300., 0.], 0, 0, 60, 1)?;
    p.runtime.network_identity = Some([0x111, 10000 + seat]);
    p.install_skills(a, &[[7, 1], [51, 1], [52, 1], [53, 1], [55, 1]])?;
    p.runtime.attributes.set_base("[physical defense]", 250)?;
    p.runtime.attributes.set_base("[magical defense]", 500)?;
    p.runtime.controlling = true;
    p.runtime.damage.clock = || 0;
    Ok(p)
}

/// 锁定出手时的有效等级和装备链。
fn take(p: &mut PlayerCharacter, skill: i32) -> Result<Blessing> {
    prepare(&p.runtime, &mut p.skill_environment.modifier, skill)
}

/// 5B5FC0 的技能名称只绑定施法者本人，不占用队友自己的同号技能。
#[test]
fn priest_blessing_personal_weapon_and_projection() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 1)?;
    let mut t = actor(&a, 2)?;
    let mut projection = StatusProjection::default();
    let skill = take(&mut p, 7)?;
    let mut time = 0;
    let changes = |t: &PlayerCharacter| {
        t.runtime
            .common_skills
            .changes()
            .cloned()
            .collect::<Vec<_>>()
    };
    let (_, doc) = Document::for_job(&a, 4)?;
    let default = EquipmentRules::load(&a)?.collect(&a, &Catalog::load_runtime(&a)?, 4, &[])?;
    let original = t.runtime.attributes.weapon_attack[0].integer();
    let hit_rate = t.runtime.attributes.hit_rate;
    let attack = AttackInfo {
        stuck: 3.,
        weapon_damage_apply: false,
        ..Default::default()
    };
    skill.clone().apply(&mut t.runtime, time)?;
    assert_eq!(p.runtime.status_changes(time).count(), 0);
    assert_eq!(
        t.runtime
            .status_changes(time)
            .next()
            .map(|(c, d, s)| (c.kind, c.value, d, s)),
        Some((4, 9., Some(120000), None))
    );
    assert!(
        t.runtime
            .common_skills
            .visuals()
            .any(|v| v.icon == Some(41))
    );
    assert_eq!(t.runtime.common_skills.blessing_visuals(false).count(), 3);
    let rows = changes(&t);
    projection.sync(&mut t.runtime.attributes, rows)?;
    assert_eq!(
        t.runtime.attributes.weapon_attack[0].integer(),
        original + 9
    );
    assert_eq!(t.runtime.attributes.hit_rate, hit_rate);
    let baseline = [51, 52, 53, 55].map(|id| {
        p.runtime.damage.random.borrow_mut().seed = 4321;
        take(&mut p, id).unwrap().data
    });
    // 卸武器时 111h 角色使用原职业默认装备，离手仅隐藏现有武器附层。
    for kind in (0..5).chain([default.weapon_index()?]) {
        p.change_weapon(&a, &doc, kind)?;
        t.change_weapon(&a, &doc, kind)?;
        for placed in [false, true] {
            p.runtime.resources.motions.setCarryWeapon(!placed);
            t.runtime.resources.motions.setCarryWeapon(!placed);
            let snapshot = take(&mut p, 7)?;
            if let Data::Striking {
                attack,
                stuck,
                vitality,
            } = snapshot.data
            {
                assert_eq!((attack, stuck, vitality), (6, -0.5, 1.5));
            } else {
                anyhow::bail!("wrong blessing");
            }
            for (id, expected) in [51, 52, 53, 55].into_iter().zip(&baseline) {
                p.runtime.damage.random.borrow_mut().seed = 4321;
                assert_eq!(&take(&mut p, id)?.data, expected, "{kind}/{placed}/{id}");
            }
            let ty = t.getWeaponSubType();
            let r = &mut t.runtime.resources;
            r.now_ms = time;
            r.install_attack(Some(&attack));
            assert_eq!(r.motions.attack.stuck, 2.5);
            assert_eq!(
                r.weapon_attack_color(ty),
                Some((
                    2,
                    [0, 255, 255, if time % 500 == 0 { 100 } else { 220 }],
                    true
                ))
            );
            time += 250;
        }
    }
    t.leave_room_objects(time)?;
    assert!(
        t.runtime
            .resources
            .weapon_attack_color(t.getWeaponSubType())
            .is_some()
    );
    skill.apply(&mut t.runtime, time)?;
    assert_eq!(t.runtime.status_changes(time).count(), 1);
    let next = take(&mut p, 53)?;
    next.apply(&mut t.runtime, time)?;
    let rows = t
        .runtime
        .status_changes(time)
        .map(|(c, _, _)| (c.kind, c.value))
        .collect::<Vec<_>>();
    assert_eq!(rows, [(4, 9.), (31, 12.), (1, 30.), (3, 0.), (2, 0.)]);
    assert_eq!(t.runtime.common_skills.dispellable_count(&[]), 2);
    assert!(t.runtime.common_skills.remove_one_dispellable(&mut vec![]));
    t.flush_dispel()?;
    assert_eq!(t.runtime.resources.weapon_attack_color(0), None);
    assert_eq!(t.runtime.common_skills.blessing_visuals(false).count(), 0);
    t.runtime.resources.install_attack(Some(&attack));
    assert_eq!(t.runtime.resources.motions.attack.stuck, 3.);
    assert_eq!(t.runtime.status_changes(time).count(), 4);
    assert_eq!(t.runtime.status_changes(time + 120000).count(), 0);
    // 新副本移除效果，但保留施法者预载的原模板。
    p.runtime.clear_object_effects()?;
    take(&mut p, 7)?.apply(&mut p.runtime, 0)?;
    assert!(p.runtime.status_changes(0).all(|(_, _, id)| id == Some(7)));
    Ok(())
}

/// 对照装备修正后的四次读表，重算属性不会修改施法时已交付的实例。
#[test]
fn priest_blessing_equipment_and_pvp() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 1)?;
    let mut t = actor(&a, 2)?;
    let skills = [[7, 1], [51, 1], [52, 1], [53, 1], [55, 1]];
    let equipment = skills.map(
        |[id, _]| crate::character::character_entry::SkillLevelAdjustment {
            job: 4,
            skill: i32::from(id),
            amount: 1,
        },
    );
    p.install_skills_with_equipment(&a, &skills, &equipment)?;
    let mut snapshots = Vec::new();
    for [id, _] in skills {
        let id = i32::from(id);
        assert_eq!(p.runtime.skills.skills[&id].level, 2);
        p.runtime.damage.random.borrow_mut().seed = 22;
        snapshots.push((id, take(&mut p, id)?.data));
    }
    p.install_skills_with_equipment(&a, &skills, &[])?;
    for (id, data) in snapshots {
        p.runtime.damage.random.borrow_mut().seed = 22;
        assert_eq!(p.runtime.skills.skills[&id].level, 1);
        assert_ne!(take(&mut p, id)?.data, data, "effective level {id}");
    }
    p.runtime.attributes.set_base("[magical defense]", 500)?;
    let modify = |index, amount, source| SkillModification {
        job: 4,
        skill: 53,
        index,
        operation: 0,
        amount,
        source,
        mode: 3,
    };
    let m = &mut p.skill_environment.modifier;
    m.slots[9]
        .equipment
        .push(modify(1, 4, SkillDataSource::LevelInfo));
    m.slots[9]
        .appendage
        .push(modify(3, 500, SkillDataSource::StaticData));
    m.slots[9]
        .appendage
        .push(modify(4, 17, SkillDataSource::LevelInfo));
    let value = take(&mut p, 53)?;
    p.runtime.attributes.set_base("[magical defense]", 0)?;
    value.apply(&mut t.runtime, 0)?;
    let rows = t
        .runtime
        .status_changes(0)
        .map(|(c, _, _)| c.value)
        .collect::<Vec<_>>();
    assert_eq!(rows, [20., 22., 0., 17.]);
    let table = Arc::new(
        dnf_pvf::parameter::EtcParameterDocument::parse(&a.read("etc/etcparameter.etc")?)?
            .pvp_equalization()?,
    );
    p.install_pvp_skills(&a, &table, &[])?;
    p.runtime.attributes.set_base("[magical defense]", 500)?;
    p.runtime.attributes.pvp = Some(table.row(60));
    t.runtime.level = 48;
    t.runtime.attributes.pvp = Some(table.row(48));
    p.runtime.attributes.set_base("[physical defense]", 250)?;
    for (id, raw) in [(51, 23), (55, 33)] {
        let Data::Heal {
            base, multiplier, ..
        } = take(&mut p, id)?.data
        else {
            anyhow::bail!("wrong recovery")
        };
        assert_eq!(base, raw);
        assert!((1.42..=1.58).contains(&multiplier));
    }
    let Data::Cure { maximum, limit, .. } = take(&mut p, 52)?.data else {
        anyhow::bail!("wrong cure")
    };
    assert_eq!((maximum, limit), (19, 1));
    let expected = truncate_i32(f64::from(6. * table.row(60)[0]) / f64::from(table.row(48)[0]));
    take(&mut p, 53)?.apply(&mut t.runtime, 100)?;
    let rows = t
        .runtime
        .status_changes(100)
        .map(|(c, d, _)| (c.value, d))
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            (truncate_i32(f64::from(expected) * 1.5) as f32, Some(60000)),
            (22., Some(60000)),
            (0., Some(60000)),
            (0., Some(60000))
        ]
    );
    take(&mut p, 7)?.apply(&mut t.runtime, 100)?;
    t.runtime.resources.now_ms = 100;
    t.runtime
        .resources
        .install_attack(Some(&AttackInfo::default()));
    assert_eq!(
        t.runtime.resources.motions.attack.stuck,
        AttackInfo::default().stuck - 0.3
    );
    assert_eq!(
        t.runtime.status_changes(100).last().unwrap().0.value,
        truncate_i32(f64::from(expected) * 1.25) as f32
    );
    Ok(())
}

/// 同一恢复实例分别在控制者和副本上推进，核对逐帧与跨帧总量、换房、死亡清除与动画寿命。
#[test]
fn priest_blessing_restore_owner() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 1)?;
    for (id, duration, base) in [(51, 20000, 26), (55, 1000, 66)] {
        let snapshot = take(&mut p, id)?;
        let total = match &snapshot.data {
            Data::Heal {
                base: raw,
                multiplier,
                ..
            } => {
                assert_eq!(*raw, base);
                assert!((1.89..=2.11).contains(multiplier));
                truncate_i32(f64::from(*raw) * multiplier)
            }
            _ => anyhow::bail!("wrong recovery"),
        };
        assert_eq!(snapshot.duration, duration);
        for controlled in [true, false] {
            let mut t = actor(&a, 2)?;
            let r = &mut t.runtime;
            r.controlling = controlled;
            r.assign_hp(100, true);
            snapshot.clone().apply(r, 0)?;
            assert_eq!(r.status_changes(0).count(), 0);
            assert_eq!(
                r.common_skills.blessing_visuals(true).count(),
                usize::from(id == 51)
            );
            assert_eq!(
                r.common_skills.blessing_visuals(false).count(),
                if id == 51 { 2 } else { 1 }
            );
            if id == 51 {
                assert!(
                    r.common_skills
                        .blessing_visuals(false)
                        .chain(r.common_skills.blessing_visuals(true))
                        .all(|v| v.animation.alpha_override == Some(255))
                );
            } else {
                r.common_skills
                    .advance_blessing_layers(0, 100, 0, false, None)?;
                let visual = r
                    .common_skills
                    .blessing_visuals(false)
                    .next()
                    .context("missing FastHeal")?;
                assert_eq!(visual.projected_y(340), 279);
                assert_eq!(visual.projected_y(20), -40);
            }
            for now in [0, 1, duration / 2, duration - 150, duration, duration + 1] {
                r.resources.now_ms = now;
                if now == duration / 2 {
                    r.leave_room_objects(now)?;
                }
                r.advance_hit_damage(&mut t.usage.mp, &mut t.skill_environment)?;
                r.common_skills
                    .advance_blessing_layers(now, r.height, 33, false, None)?;
                let expected = if controlled {
                    total * now.min(duration) / duration
                } else {
                    0
                };
                assert_eq!(
                    r.hp.value,
                    100 + expected,
                    "skill {id}, t={now}, controlling={controlled}"
                );
                if now == duration - 150 && id == 51 {
                    let rear = r
                        .common_skills
                        .blessing_visuals(true)
                        .next()
                        .context("slow heal rear")?;
                    assert_eq!(rear.offset[2], -33);
                    assert_eq!(rear.animation.alpha_override, Some(127));
                }
            }
            assert!(r.damage.delayed.is_empty());
            assert_eq!(r.common_skills.blessing_visuals(true).count(), 0);
            snapshot.clone().apply(r, duration + 1)?;
            r.hp.dead = true;
            r.advance_hit_damage(&mut t.usage.mp, &mut t.skill_environment)?;
            assert!(r.damage.delayed.is_empty());
            r.hp.dead = false;
            snapshot.clone().apply(r, duration + 2)?;
            r.damage
                .delayed
                .push(Restore::new(false, false, 10, 0, 2000, duration + 2));
            r.clear_object_effects()?;
            assert_eq!(r.damage.delayed.len(), 1);
            assert!(!r.damage.delayed[0].hp);
            assert_eq!(r.common_skills.blessing_visuals(false).count(), 0);
        }
    }
    Ok(())
}

/// 5AEF57 经 4BE060 等候合并通知。受体控制端发 0C，另一端只接受本人身份并且不回送。
#[test]
fn priest_blessing_restore_notification() -> Result<()> {
    use crate::character::hp::HpOutput;
    use dnf_protocol::peer::HpPacket;
    let a = archive()?;
    let mut caster = actor(&a, 1)?;
    for id in [51, 55] {
        let mut own = actor(&a, 2)?;
        let mut peer = actor(&a, 2)?;
        peer.runtime.controlling = false;
        let snapshot = take(&mut caster, id)?;
        for p in [&mut own, &mut peer] {
            p.runtime.assign_hp(100, true);
            snapshot.clone().apply(&mut p.runtime, 0)?;
        }
        for time in [500, 1500, 1501, 1502] {
            for p in [&mut own, &mut peer] {
                p.runtime
                    .update_status(time, &mut p.usage.mp, &mut p.skill_environment)?;
            }
            assert!(own.runtime.hp.value > 100);
            let sent = own
                .runtime
                .hp_outputs
                .iter()
                .filter_map(|e| match e {
                    HpOutput::Synchronize(v) => Some(v),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(sent.len(), usize::from(time > 1500));
            if time == 1501 {
                let packet = HpPacket::decode_body(&sent[0].encode_body())?;
                assert_eq!(Some(packet.identity), own.runtime.network_identity);
                assert_eq!(packet.requested, own.runtime.hp.value);
                assert!(caster.runtime.receive_hp(&packet).is_err());
                peer.runtime.receive_hp(&packet)?;
                assert_eq!(own.runtime.hp.value, peer.runtime.hp.value);
            }
            assert!(
                !peer
                    .runtime
                    .hp_outputs
                    .iter()
                    .any(|e| matches!(e, HpOutput::Synchronize(_)))
            );
        }
    }
    Ok(())
}

/// 75BDC0 的查询不看施法者和能力表。没有可清除异常的净化也应维持到第一层结束。
#[test]
fn priest_blessing_recipient_query() -> Result<()> {
    let a = archive()?;
    let mut caster = actor(&a, 1)?;
    caster.runtime.regeneration_scene.hp_scale = 2.;
    for id in [51, 52, 55] {
        let mut target = actor(&a, 2)?;
        target.runtime.assign_hp(100, true);
        let snapshot = take(&mut caster, id)?;
        let (duration, increase) = match snapshot.data {
            Data::Heal {
                base, multiplier, ..
            } => {
                let initial = truncate_i32(f64::from(base) * multiplier);
                (snapshot.duration, truncate_i32(f64::from(initial) * 1.5))
            }
            Data::Cure { .. } => (0, 0),
            _ => unreachable!(),
        };
        assert!(!target.ai_skill_on(22));
        snapshot.apply(&mut target.runtime, 0)?;
        assert!(target.ai_skill_on(22));
        assert!(!target.ai_skill_on(id));
        assert!(!caster.ai_skill_on(22));
        target.runtime.regeneration_scene.hp_scale = 1.5;
        let end = if id == 52 { 2000 } else { duration };
        for now in [0, 100, end - 1, end] {
            let r = &mut target.runtime;
            r.resources.now_ms = now;
            r.advance_hit_damage(&mut target.usage.mp, &mut target.skill_environment)?;
            r.advance_blessings(now)?;
            // 首次结算后变更场景倍率，已挂接的实例不再二次应用。
            r.regeneration_scene.hp_scale = 3.;
            if now <= 100 || (id != 52 && now < duration) {
                assert!(target.ai_skill_on(22), "{id} at {now}");
            }
        }
        assert_eq!(target.runtime.hp.value, 100 + increase);
        assert!(!target.ai_skill_on(22), "{id}");
    }
    Ok(())
}

/// 净化先跳过等级过高的诅咒，再按 SKL 顺序选中减速。第二个受体另有一次名额。
#[test]
fn priest_blessing_cure_priority() -> Result<()> {
    let a = archive()?;
    let mut p = actor(&a, 1)?;
    let value = take(&mut p, 52)?;
    for seat in [2, 3, 4] {
        let mut t = actor(&a, seat)?;
        let r = &mut t.runtime;
        r.controlling = seat != 4;
        let source = ActiveStatusSource::character(r)?;
        for (kind, level) in [
            (ActiveStatus::Curse, 20),
            (ActiveStatus::Slow, 19),
            (ActiveStatus::Blind, 8),
        ] {
            let slot = kind.parameters(&r.resources.statuses.table, level, r.queue.object_flags);
            assert!(r.set_active_status(kind, level, 3000, &slot.parameters, source)?);
        }
        r.resources.statuses.outgoing.clear();
        value.clone().apply(r, 0)?;
        assert!(r.resources.statuses.outgoing.is_empty());
        r.advance_blessings(0)?;
        r.advance_blessings(1)?;
        assert_eq!(
            r.resources.statuses.outgoing.len(),
            usize::from(r.controlling)
        );
        if r.controlling {
            let message = &r.resources.statuses.outgoing[0];
            assert_eq!(message.status, ActiveStatus::Slow as u8);
            assert_eq!(message.level, 0);
            assert_eq!(message.source, r.network_identity);
            assert_eq!(Some(message.target), r.network_identity);
            let msg = message.message()?;
            assert_eq!(msg.opcode, dnf_protocol::peer::SET_ACTIVE_STATUS);
            let packet = dnf_protocol::peer::ActiveStatusPacket::decode_body(&msg.body)?;
            let mut peer = actor(&a, seat)?;
            let copy = &mut peer.runtime;
            copy.controlling = false;
            let kind = ActiveStatus::Slow;
            let slot = kind.parameters(&copy.resources.statuses.table, 19, copy.queue.object_flags);
            assert!(copy.set_active_status(kind, 19, 3000, &slot.parameters, source)?);
            assert!(copy.receive_active_status(&packet, source)?);
            assert!(!copy.has_active_status(kind));
            assert!(copy.resources.statuses.outgoing.is_empty());
        }
        assert_eq!(r.has_active_status(ActiveStatus::Slow), !r.controlling);
        assert!(r.has_active_status(ActiveStatus::Curse));
        assert!(r.has_active_status(ActiveStatus::Blind));
        assert_eq!(r.common_skills.blessing_visuals(true).count(), 1);
        assert_eq!(r.common_skills.blessing_visuals(false).count(), 1);
        assert_eq!(r.status_changes(0).count(), 0);
        if r.controlling {
            // 已选中的槽自行消失时不追选其他槽，也不重发解除通知。
            r.resources.statuses.outgoing.clear();
            value.clone().apply(r, 2)?;
            assert!(r.remove_active_status(ActiveStatus::Blind, false)?);
            r.advance_blessings(3)?;
            assert!(r.resources.statuses.outgoing.is_empty());
            assert!(r.has_active_status(ActiveStatus::Curse));
        }
    }
    Ok(())
}

/// 644558、646338、677B18 是角色外的三处 +8。检查发射端和 15 接收端各自只在创建时安装一次。
#[test]
fn priest_blessing_attack_objects() -> Result<()> {
    use crate::{
        character::{StateRequest, state::CharacterState, weapon::SwordmanWeapon},
        jobs::swordman::state::SwordmanState,
    };
    use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, PassiveObjectPacket};
    let a = archive()?;
    let mut priest = actor(&a, 1)?;
    let buff = take(&mut priest, 7)?;
    for (job, id) in [(0, 73), (0, 86), (2, 0), (5, 0)] {
        let make = |local| -> Result<PlayerCharacter> {
            let weapon = if job == 0 {
                SwordmanWeapon::LightSword.index()
            } else {
                0
            };
            let mut p = PlayerCharacter::load_job(&a, job, [300., 300., 0.], weapon, 0, 60, 1)?;
            p.runtime.network_identity = Some([0x111, 23]);
            p.runtime.controlling = local;
            p.objects.remote = !local;
            if id != 0 {
                p.install_skills(&a, &[[id, 1]])?;
            }
            buff.clone().apply(&mut p.runtime, 0)?;
            let (state, arguments) = match id {
                73 => (
                    CharacterState::for_job(SwordmanState::IllusionSlash),
                    vec![0],
                ),
                86 => (
                    CharacterState::for_job(SwordmanState::HundredSwordReady),
                    vec![1],
                ),
                _ => (CharacterState::NormalAttack, vec![0, 0]),
            };
            let request = StateRequest {
                state,
                arguments,
                priority: 1,
                sent: true,
            };
            p.receive_state(&request)?;
            if id == 86 {
                for frame in [4, 11, 18] {
                    let now = frame * 20;
                    p.runtime.resources.motions.seek_frame(frame, now)?;
                    p.update(now, &Default::default(), None)?;
                }
            } else if id == 0 {
                // 枪手首次普攻进入拔枪，第二次同状态请求才进入发射。
                p.receive_state(&request)?;
                p.update(180, &Default::default(), None)?;
            }
            Ok(p)
        };
        let mut own = make(true)?;
        let mut peer = make(false)?;
        let mut out = vec![];
        own.objects.publish_creations(1, &mut out)?;
        let msg = out
            .iter()
            .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
            .with_context(|| format!("missing object {job}/{id}"))?;
        if job == 0 {
            assert!(peer.receive_mastery_object(&msg.body, 1, 360)?);
            assert!(!peer.receive_mastery_object(&msg.body, 1, 360)?);
        } else {
            peer.receive_passive(PassiveObjectPacket::decode_body(&msg.body)?)?;
        }
        for player in [&mut own, &mut peer] {
            assert_eq!(player.objects.instances.len(), 1);
            let obj = &player.objects.instances[0];
            let raw = obj
                .definition
                .attack
                .as_ref()
                .context("missing definition attack")?
                .stuck;
            let installed = obj.attack.as_ref().context("missing attack")?.stuck;
            assert_eq!(installed, raw - 0.5, "{job}/{id}/{}", obj.definition.index);
            player.runtime.common_skills.disenchant();
            player.flush_dispel()?;
            assert_eq!(
                player.objects.instances[0].attack.as_ref().unwrap().stuck,
                installed
            );
        }
    }
    Ok(())
}

/// 51327 与普通异常分列，净化和自然到期都只撤销上限变化，不回填生命。
#[test]
fn monster_slot_rune_cure() -> Result<()> {
    use crate::passive_object::ObjectDefinition;
    let a=archive()?;
    let mut caster=actor(&a,1)?;
    let gift=take(&mut caster,52)?;
    for purify in [false,true] {
        let mut target=actor(&a,2)?;
        let id=target.runtime.network_identity.unwrap();
        target.objects.install_scene(id,false,Default::default());
        let def=std::sync::Arc::new(ObjectDefinition::load(&a,51327)?);
        target.objects.create_stationary(def,[320,300,20],true,0,0,(dnf_protocol::peer::passive_network(0),None))?;
        let mut projection=StatusProjection::default();
        target.runtime.attributes.set_base("[hp max]",1000)?;
        target.runtime.hp.value=1000;
        for at in [0,1,9999,10000] {
            if at==1 && purify {gift.clone().apply(&mut target.runtime,at)?;}
            target.update(at,&Default::default(),None)?;
            let mut changes=Vec::new();
            target.objects.rune_changes(id,&mut target.runtime.hp.value,||target.runtime.attributes.integer("[hp max]").ok(),&mut changes);
            let active=at==0||!purify&&at<10000;
            assert_eq!(changes.len(),usize::from(active),"{at} {purify}");
            projection.sync_character(&mut target, changes.into_iter().map(|(_,v)|v).collect())?;
            assert_eq!(target.runtime.hp.value,950);
            // 当前生命先与单精度 950 比较。属性倍率写回 f32 后再乘 1000 截断到 949。
            assert_eq!(target.runtime.attributes.integer("[hp max]")?,if active{949}else{1000});
        }
    }
    Ok(())
}
