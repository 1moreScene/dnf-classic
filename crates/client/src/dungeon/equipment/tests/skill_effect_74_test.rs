//! 1Ah 的 74 号通知同时属于忏悔之锤和不动明王阵。经三席房间检查两名发送者及各自的状态。
use super::*;
use crate::dungeon::room_fixture_test;
use dnf_game::{
    character::{StateRequest, action_entry::ActionMotion},
    collision::CollisionBox,
    combat::character_hit::HitCharacter,
    global::{animation::GetFrameStartTime, skill::GetIntData},
    jobs::{player::PlayerCharacter, priest::PriestState},
    skill::{SkillDataSource, SkillModification},
};
use dnf_protocol::{
    dungeon::Notification,
    party::Party,
    peer::{SetStatePacket, SkillEffectPacket, WaveSpinChange, WaveSpinEffect},
    player::PlayerData,
};

/// 78D0B7 的 05h 参数取自实际施法时间、持续时间和收招动作第六帧，不依赖固定毫秒数。
fn spin_prepare(p: &mut PlayerCharacter) -> Result<Vec<i32>> {
    let r = &mut p.runtime;
    let skill = &r.skills.skills[&74];
    let modifier = &mut p.skill_environment.modifier;
    let previous = r.resources.current_motion().map(|(m, _)| m);
    let motion = r
        .resources
        .motions
        .body_motion(ActionMotion::Extra, 56)
        .context("missing wave spin motion")?;
    r.resources.motions.setCurrentAnimation(Some(motion))?;
    let offset = GetFrameStartTime(r.resources.current_motion().unwrap().1, 6);
    r.resources.motions.setCurrentAnimation(previous)?;
    Ok(vec![
        0,
        0,
        74,
        GetCastTime(skill, modifier),
        GetIntData(skill, 0, Some(modifier)) - offset,
        1,
        4,
        0,
    ])
}

/// 让两席都走相同的主体接触回调。通过技能修正使忏悔触发概率达到上限，避免随机抽样左右断言。
fn contact(p: &mut PlayerCharacter, target: &mut PlayerCharacter) -> Result<()> {
    let slot = &mut p.skill_environment.modifier.slots[9];
    slot.equipment.push(SkillModification {
        job: 4,
        skill: 74,
        index: 2,
        amount: 10000,
        operation: 0,
        mode: 14,
        source: SkillDataSource::LevelInfo,
    });
    let bounds = CollisionBox {
        origin: target.runtime.position().map(|v| v as f32),
        size: [1.; 3],
    };
    p.body_status_contact(target, bounds, false)
}

/// 05h 同时服务队员与召唤 APC，按报文携带的完整身份区分实际施放者。
fn state(
    [network_id, object_id]: [u16; 2],
    state: CharacterState,
    arguments: Vec<i32>,
) -> Result<PeerMessage> {
    ObjectMessage::State(SetStatePacket {
        network_id,
        object_id,
        state: state.native_code() as u8,
        arguments,
    })
    .message()
}

/// 两名在场队员使用相同的技能号。错误发送席和畸形长度都不得消费随后合法的一次性通知。
#[test]
fn party_skill_effect_74() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    let (mut room, mut local) = room_fixture_test::setup(&mut assets, 0)?;
    let (hammer, spin) = (11, 22);
    let (priest, mut saint) = priest_common::priest(&assets, 9, 35900, 74)?;
    saint.actor_id = hammer;
    let (mut swordman, mut asura) = loadout(&assets, spin)?;
    swordman.growth = 4;
    let (_, doc) = dnf_pvf::character::Document::for_job(&assets.pvf, swordman.job)?;
    asura.stats =
        CharacterStats::new(AttributeRecord::for_level(&doc, 60, swordman.grow_type())?.wire(100))?;
    asura.skills = vec![[47, 1], [74, 1]];
    let mut caster = ActiveCharacter::from_assets(&mut assets, &priest, &saint, false, 0)?;
    caster.player.runtime.controlling = true;
    let party = Party {
        id: 1,
        title: 0,
        capacity: 4,
        members: [Some(hammer), Some(local.actor_id), Some(spin), None],
        leader: 0,
    };
    room.install_party(
        &mut assets,
        Some(party),
        local.actor_id,
        &BTreeMap::from([(hammer, priest), (spin, swordman)]),
        &PlayerData {
            details: vec![saint, asura],
            ..Default::default()
        },
        0,
    )?;
    room.await_finish()?;
    room.confirm(
        &assets,
        &MapCatalog::load(&assets.pvf)?,
        &Notification::FinishLoading.frame()?,
        0,
    )?;
    let a = &assets.pvf;
    room.update_auras(&mut local, a, 0)?;
    let hammer_id = caster.player.runtime.network_identity.unwrap();
    let spin_id = room.others[1]
        .active
        .player
        .runtime
        .network_identity
        .unwrap();
    assert_eq!(
        hammer_id,
        room.others[0]
            .active
            .player
            .runtime
            .network_identity
            .unwrap()
    );
    let attack = CharacterState::for_job(PriestState::HammerOfContrition);
    caster.player.receive_state(&StateRequest {
        state: attack,
        arguments: vec![],
        priority: 1,
        sent: true,
    })?;
    assert!(room.receive(hammer, state(hammer_id, attack, vec![])?, &mut local, a)?);
    let prepare = spin_prepare(&mut room.others[1].active.player)?;
    for args in [prepare, vec![1]] {
        assert!(room.receive(
            spin,
            state(spin_id, CharacterState::Casting, args)?,
            &mut local,
            a
        )?);
    }

    let mut target = PlayerCharacter::load_initial(a, [300., 300., 0.], 0, 0)?;
    target.runtime.network_identity = local.player.runtime.network_identity;
    contact(&mut caster.player, &mut target)?;
    contact(&mut room.others[0].active.player, &mut local.player)?;
    assert!(target.runtime.damage.enemy_relation(1, 1, false));
    assert!(!local.player.runtime.damage.enemy_relation(1, 1, false));
    let wire = transfer(0, caster.player.objects.take_messages())?;
    let packet = SkillEffectPacket::<8>::decode_body(&wire[0].body)?;
    assert_eq!(packet.skill, WaveSpinEffect::SKILL);
    assert!(!room.receive(spin, wire[0].clone(), &mut local, a)?);
    let mut wrong = packet.clone();
    wrong.identity = spin_id;
    assert!(!room.receive(spin, wrong.message(), &mut local, a)?);
    let mut bad = packet.clone();
    bad.data[4] ^= 1;
    assert!(!room.receive(hammer, bad.message(), &mut local, a)?);
    let mut short = wire[0].clone();
    short.body.pop();
    assert!(room.receive(hammer, short, &mut local, a).is_err());
    assert!(!local.player.runtime.damage.enemy_relation(1, 1, false));
    assert!(room.receive(hammer, wire[0].clone(), &mut local, a)?);
    assert!(!room.receive(hammer, wire[0].clone(), &mut local, a)?);
    assert!(local.player.runtime.damage.enemy_relation(1, 1, false));

    let speed = WaveSpinEffect {
        identity: spin_id,
        effect: WaveSpinChange::Speed(1.),
    }
    .message()?;
    let victim = room.combat.battle.monsters[0].identity();
    let hold = WaveSpinEffect {
        identity: spin_id,
        effect: WaveSpinChange::Hold(vec![victim]),
    }
    .message()?;
    for msg in [&speed, &hold] {
        assert!(!room.receive(hammer, msg.clone(), &mut local, a)?);
        let mut wrong = WaveSpinEffect::decode_body(&msg.body)?;
        wrong.identity = hammer_id;
        assert!(!room.receive(hammer, wrong.message()?, &mut local, a)?);
        let mut truncated = msg.clone();
        truncated.body.pop();
        assert!(room.receive(spin, truncated, &mut local, a).is_err());
    }
    let mut malformed = hold.clone();
    malformed.body[10] += 1;
    assert!(room.receive(spin, malformed, &mut local, a).is_err());
    let extra = SkillEffectPacket {
        identity: spin_id,
        skill: WaveSpinEffect::SKILL,
        data: [0; 6],
    };
    assert!(room.receive(spin, extra.message(), &mut local, a).is_err());
    assert!(room.others[1].active.player.wave_hold(victim).is_none());
    // 旋转速度按周期同步，连续数次相同的值都合法。拘束和忏悔各只登记一次。
    for _ in 0..2 {
        assert!(room.receive(spin, speed.clone(), &mut local, a)?);
    }
    assert!(room.receive(spin, hold.clone(), &mut local, a)?);
    let bound = room.others[1].active.player.wave_hold(victim);
    assert!(bound.is_some());
    assert!(!room.receive(spin, hold, &mut local, a)?);
    assert_eq!(room.others[1].active.player.wave_hold(victim), bound);
    assert!(local.player.runtime.damage.enemy_relation(1, 1, false));
    assert!(
        room.others
            .iter_mut()
            .all(|m| m.active.player.objects.take_messages().is_empty())
    );
    apc_skill_effect_74(&mut assets)
}

/// 按两份 AIC 的原始等级和已学列表召唤。20609 的忏悔之锤为 3 级，406 的不动明王阵为 5 级。
fn register_apcs(
    summons: &mut dnf_game::character::equipment_effects::summon::Summons,
    owner: &ActiveCharacter,
    a: &dnf_pvf::Archive,
) -> Result<()> {
    use dnf_game::character::equipment_effects::summon::SummonRequest;
    use dnf_protocol::peer::{SummonOptions, passive_network};
    let r = &owner.player.runtime;
    let [strength, intelligence, ..] = r.attributes.primary_stats()?;
    for (index, level) in [(20609, 30), (406, 50)] {
        let request = SummonRequest {
            owner: r.network_identity.unwrap(),
            target: r.position(),
            right: true,
            kind: dnf_pvf::summon::Kind::Apc,
            index,
            level,
            limit: 0,
            duration: 0,
        };
        assert!(summons.create_at(a, request, r.resources.now_ms, 0, false)?);
        summons.0.last_mut().unwrap().bind_equipment(
            passive_network(0),
            !IsMyControlObject(r),
            SummonOptions::equipment(0),
            [strength, intelligence],
        )?;
    }
    Ok(())
}

/// 同一控制端的 2Eh、05h、1Ah 在两个接收副本各重放一次，仅对照组先收到 4D18C1 的退场通知。
fn apc_skill_effect_74(assets: &mut Assets) -> Result<()> {
    let (mut source, mut owner) = party_room(assets, 9, 0)?;
    register_apcs(&mut source.summons, &owner, &assets.pvf)?;
    let now = owner.player.runtime.resources.now_ms;
    source.update_auras(&mut owner, &assets.pvf, now)?;
    let created = transfer(0, std::mem::take(&mut source.outgoing))?;
    assert_eq!(created.len(), 2);
    let [priest, asura] = source.combat.battle.apcs.as_mut_slice() else {
        anyhow::bail!("missing skill 74 APCs");
    };
    let (hammer, spin) = (priest.identity(), asura.identity());
    let attack = CharacterState::for_job(PriestState::HammerOfContrition);
    priest.player.receive_state(&StateRequest {
        state: attack,
        arguments: vec![],
        priority: 1,
        sent: true,
    })?;
    contact(&mut priest.player, &mut source.others[0].active.player)?;
    let wire = transfer(0, priest.player.objects.take_messages())?;
    let packet = SkillEffectPacket::<8>::decode_body(&wire[0].body)?;
    assert_eq!(
        (packet.identity, packet.skill),
        (hammer, WaveSpinEffect::SKILL)
    );
    let prepare = spin_prepare(&mut asura.player)?;
    let speed = WaveSpinEffect {
        identity: spin,
        effect: WaveSpinChange::Speed(1.),
    }
    .message()?;
    let victim = source.combat.battle.monsters[0].identity();
    let hold = WaveSpinEffect {
        identity: spin,
        effect: WaveSpinChange::Hold(vec![victim]),
    }
    .message()?;

    for leaving in [false, true] {
        let (mut room, mut local) = party_room(assets, 10, 0)?;
        let a = &assets.pvf;
        let sender = owner.actor_id;
        let remote = &room.others[0].active;
        assert_eq!(remote.actor_id, sender);
        register_apcs(&mut room.summons, remote, a)?;
        for msg in &created {
            assert!(room.receive(sender, msg.clone(), &mut local, a)?);
        }
        assert!(room.receive(sender, state(hammer, attack, vec![])?, &mut local, a)?);
        for args in [prepare.clone(), vec![1]] {
            assert!(room.receive(
                sender,
                state(spin, CharacterState::Casting, args)?,
                &mut local,
                a
            )?);
        }
        contact(&mut room.combat.battle.apcs[0].player, &mut local.player)?;
        assert!(!local.player.runtime.damage.enemy_relation(1, 1, false));
        assert!(room.receive(sender, speed.clone(), &mut local, a)?);
        for id in [hammer, spin] {
            if leaving {
                let exit = state(id, CharacterState::from_native(0x12), vec![])?;
                assert!(room.receive(sender, exit, &mut local, a)?);
            }
            let apc = room
                .combat
                .battle
                .remote_apc(sender, id)
                .context("missing controlled APC")?;
            assert_eq!(apc.unsummoning(), leaving);
            if id == spin {
                assert_eq!(
                    GetState(&apc.player.runtime.action),
                    if leaving {
                        CharacterState::Standing
                    } else {
                        CharacterState::Casting
                    }
                );
            }
        }
        // 八字节忏悔只查在场施放者，明王阵仍按 APC 本身是否施法检查速度和拘束。
        assert_eq!(
            room.receive(sender, wire[0].clone(), &mut local, a)?,
            !leaving
        );
        assert_eq!(
            local.player.runtime.damage.enemy_relation(1, 1, false),
            !leaving
        );
        assert!(!room.receive(sender, wire[0].clone(), &mut local, a)?);
        assert_eq!(
            room.receive(sender, speed.clone(), &mut local, a)?,
            !leaving
        );
        assert_eq!(room.receive(sender, hold.clone(), &mut local, a)?, !leaving);
        assert_eq!(
            room.combat.battle.apcs[1]
                .player
                .wave_hold(victim)
                .is_some(),
            !leaving
        );
        assert!(!room.receive(sender, hold.clone(), &mut local, a)?);
    }
    Ok(())
}
