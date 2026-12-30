//! 从技能创建、应用层回送到 48081 和真实飘字，不直接调用装备事件。
use super::*;
use dnf_game::{
    character::{
        StateRequest,
        active_status::{ActiveStatus, ActiveStatusSource},
        state::CharacterState,
    },
    jobs::{player::PlayerCharacter, swordman::state::SwordmanState},
};
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, StatusObjectPacket};

/// 使用原有技能入口创建地裂·波动剑。另一席位从同一份 15 重建 ATK 和物件归属。
pub(in crate::dungeon) fn wave(
    pvf: &dnf_pvf::Archive,
    actor: &mut PlayerCharacter,
    mut peer: Option<&mut PlayerCharacter>,
    seat: u8,
) -> Result<[u16; 2]> {
    let owner = actor.runtime.network_identity.unwrap();
    for p in std::iter::once(&mut *actor).chain(peer.as_deref_mut()) {
        p.objects
            .install_scene(owner, !p.runtime.controlling, Default::default());
        p.install_skills(pvf, &[[20, 1]])?;
        p.runtime.damage.clock = || 0;
        p.receive_state(&StateRequest {
            state: CharacterState::for_job(SwordmanState::Wave),
            arguments: vec![20],
            priority: 1,
            sent: true,
        })?;
    }
    let start = actor.runtime.resources.now_ms;
    for now in (start + 10..start + 1500).step_by(10) {
        actor.update(now, &Default::default(), None)?;
        if let Some(p) = peer.as_deref_mut() {
            p.update(now, &Default::default(), None)?;
        }
        let mut messages = vec![];
        actor.objects.publish_creations(seat, &mut messages)?;
        for msg in messages
            .into_iter()
            .filter(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        {
            let obj = actor
                .objects
                .instances
                .iter()
                .find(|o| o.definition.index == 20001)
                .unwrap();
            let id = obj.network_identity().unwrap();
            if let Some(p) = peer.as_deref_mut() {
                assert!(p.receive_mastery_object(&msg.body, seat, now)?);
                assert!(
                    p.objects
                        .instances
                        .iter()
                        .any(|o| o.network_identity() == Some(id))
                );
            }
            return Ok(id);
        }
    }
    anyhow::bail!("地裂·波动剑未生成 20001")
}

/// 地裂·波动剑走应用层回送。一次真实物件命中只结算一份主伤害和符合条件的追加段。
#[test]
fn damage_number_passive_equipment() -> Result<()> {
    use super::super::benchmark_room::{LORIEN, setup_level};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for (weapon, blind, stuck, extra) in [
        (27098, false, false, true),
        (28011, false, false, false),
        (28011, true, false, true),
        (27098, false, true, false),
    ] {
        let (mut room, mut active) = setup_level(&mut assets, 0, 1, LORIEN, weapon, 60)?;
        room.begin_application_dispatch();
        let m = &mut room.combat.battle.monsters[0];
        let target = m.identity();
        let before = m.hp;
        let p = &mut active.player;
        let owner = p.runtime.network_identity.unwrap();
        wave(&assets.pvf, p, None, 0)?;
        if blind {
            let source = ActiveStatusSource::character(&p.runtime)?;
            assert!(p.runtime.set_active_status(
                ActiveStatus::Blind,
                60,
                10000,
                &[80, 10],
                source
            )?);
        }
        let o = p
            .objects
            .instances
            .iter_mut()
            .find(|o| o.definition.index == 20001)
            .unwrap();
        let [x, y, z] = m.position();
        let packet = HitPacket {
            attacker: o.local_identity(),
            target,
            stuck,
            random_seed: 128,
            contact_x_bits: (x as f32).to_bits(),
            contact_remaining: [y as i16, z as i16, 10, 10, 10],
        };
        let app = &mut room.combat.application;
        app.local.post(Delivery::Contact(SubmittedContact::capture(
            o, owner, packet,
        )));
        room.dispatch_local(&mut active, &assets.pvf)?;
        room.dispatch_local(&mut active, &assets.pvf)?;
        let numbers = room.impacts.numbers.displayed_hits();
        let loss = before - room.combat.battle.monsters[0].hp;
        eprintln!("EQU {weapon} blind={blind} stuck={stuck} HP -{loss} {numbers:?}");
        assert_eq!(
            numbers.iter().filter(|n| n.0 == 143).count(),
            usize::from(!stuck)
        );
        assert_eq!(
            numbers.iter().filter(|n| n.0 == 44).count(),
            usize::from(extra)
        );
        assert_eq!(numbers.len(), usize::from(!stuck) + usize::from(extra));
        assert!(numbers.iter().all(|n| n.1 > 0));
        assert_eq!(loss, numbers.iter().map(|n| n.1).sum::<i32>());
        assert!(
            room.combat.battle.equipment_hits.is_empty() && room.combat.pending_damage.is_empty()
        );
    }
    Ok(())
}

/// 受击怪物归队友控制。物件在 14 前消失，失明在往返期间变化，仍只按原命中条件派发一次。
#[test]
fn damage_number_passive_party() -> Result<()> {
    use super::super::equipment::tests::{loadout, party_with_loadout, transfer};
    use dnf_protocol::peer::EQUIPMENT_EFFECT;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    for (weapon, blind, percent) in [(27098, false, 30), (28011, true, 50), (28011, false, 0)] {
        let equipped = |assets: &Assets, id| {
            let (mut role, mut details) = loadout(assets, id)?;
            details.equipment.truncate(1);
            details.equipment[0].id = weapon;
            role.appearance[0].item = weapon;
            Ok((role, details))
        };
        let (mut room, mut active) = party_with_loadout(&mut assets, 9, 1, equipped)?;
        let (mut peer, mut other) = party_with_loadout(&mut assets, 10, 1, equipped)?;
        let pvf = &assets.pvf;
        let attacker = wave(
            pvf,
            &mut active.player,
            Some(&mut peer.others[0].active.player),
            0,
        )?;
        let owner = active.player.runtime.network_identity.unwrap();
        let m = &room.combat.battle.monsters[0];
        let before = m.hp;
        let target = m.identity();
        let [x, y, z] = m.position();
        let hit = HitPacket {
            attacker,
            target,
            stuck: false,
            random_seed: 128,
            contact_x_bits: (x as f32 + 0.25).to_bits(),
            contact_remaining: [y as i16, z as i16, 10, 10, 10],
        };
        let source = ActiveStatusSource::character(&active.player.runtime)?;
        if blind {
            assert!(active.player.runtime.set_active_status(
                ActiveStatus::Blind,
                60,
                10000,
                &[80, 10],
                source
            )?);
        }
        room.begin_application_dispatch();
        let o = active
            .player
            .objects
            .instances
            .iter()
            .find(|o| o.local_identity() == attacker)
            .unwrap();
        room.combat
            .application
            .local
            .post(Delivery::Contact(SubmittedContact::capture(
                o,
                owner,
                hit.clone(),
            )));
        room.dispatch_local(&mut active, pvf)?;
        assert_eq!(room.combat.pending_damage.len(), 1);
        assert!(room.outgoing.is_empty());
        assert_eq!(room.combat.battle.monsters[0].hp, before);
        for msg in transfer(0, vec![ObjectMessage::Hit(hit).message()?])? {
            assert!(peer.receive(9, msg, &mut other, pvf)?);
        }
        let reports = peer.combat.battle.monsters[0].take_damage_reports();
        assert_eq!(reports.len(), 1);
        let main = reports[0];
        assert_eq!(main.attacker, attacker);
        assert!(main.damage > 0);
        let ctx = &room.combat.pending_damage[0];
        assert!(ctx.attacker.is_none() && ctx.skill.is_none());
        assert!(ctx.matches_report(&main));
        assert!(!ctx.matches_report(&HpDamagePacket {
            attacker: owner,
            ..main
        }));
        assert!(!ctx.matches_report(&HpDamagePacket {
            contact_x_bits: (x as f32).to_bits(),
            ..main
        }));
        active.player.objects.instances.clear();
        if blind {
            assert!(
                active
                    .player
                    .runtime
                    .remove_active_status(ActiveStatus::Blind, false)?
            );
        } else if weapon == 28011 {
            assert!(active.player.runtime.set_active_status(
                ActiveStatus::Blind,
                60,
                10000,
                &[80, 10],
                source
            )?);
        }
        for msg in transfer(1, vec![main.message()])? {
            assert!(room.receive(10, msg, &mut active, pvf)?);
        }
        assert!(room.combat.pending_damage.is_empty());
        let mut created = vec![];
        for msg in transfer(0, std::mem::take(&mut room.outgoing))? {
            if msg.opcode == CREATE_PASSIVE_OBJECT {
                let (p, _) = StatusObjectPacket::decode_directed(&msg.body)?;
                assert_eq!(p.owner, Some(owner));
                assert_eq!(p.target, target);
                created.push((p.index, p.parameter));
            }
            if matches!(msg.opcode, EQUIPMENT_EFFECT | CREATE_PASSIVE_OBJECT | HIT) {
                assert!(peer.receive(9, msg, &mut other, pvf)?);
            }
        }
        let reports = peer.combat.battle.monsters[0].take_damage_reports();
        if percent == 0 {
            assert!(created.is_empty() && reports.is_empty());
        } else {
            assert_eq!(created, [(48081, main.damage * percent / 100)]);
            assert_eq!(reports.len(), 1);
            let extra = reports[0];
            assert_ne!(extra.attacker, attacker);
            assert!(extra.damage > 0);
            for msg in transfer(1, vec![extra.message()])? {
                assert!(room.receive(10, msg, &mut active, pvf)?);
            }
            assert_eq!(
                room.impacts.numbers.displayed_hits().last(),
                Some(&(44, extra.damage))
            );
            assert_eq!(before - extra.hp, main.applied + extra.applied);
            assert!(room.outgoing.is_empty() && room.combat.pending_damage.is_empty());
        }
        assert_eq!(
            room.combat.battle.monsters[0].hp,
            peer.combat.battle.monsters[0].hp
        );
        eprintln!(
            "组队 {weapon} 失明 {blind} 主伤害 {} 追加对象 {created:?} 回报 {reports:?}",
            main.damage
        );
    }
    Ok(())
}

/// 修炼场由正式的攻击框判交和本机收件驱动。逐击统计要包含白字且不能重复累计。
#[test]
fn damage_number_passive_training() -> Result<()> {
    use super::super::benchmark_room::{LORIEN, setup_level};
    use crate::{
        canvas::Canvas,
        font::Font,
        game_ui::{GameUi, training::Training},
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut assets = Assets::open(&root)?;
    assets.load_chinese_numbered_strings()?;
    assets.mount_swordman()?;
    GameUi::mount(&mut assets)?;
    let maps = MapCatalog::load(&assets.pvf)?;
    for (weapon, blind) in [(27098, false), (28011, true)] {
        let (base, mut actor) = setup_level(&mut assets, 0, 0, LORIEN, weapon, 60)?;
        let mut settings = Training::load(&mut assets, &maps, 60)?;
        settings.state = 1;
        settings.monster = 2;
        let mut room = DungeonScene::load_training(
            &mut assets,
            &maps,
            &mut actor,
            base.view.character.clone(),
            settings.map_id(),
            0,
        )?;
        room.summon_target(&assets, &actor, &mut settings, 1, 0)?;
        let [x, y, _] = room.combat.battle.monsters[0].position();
        let r = &mut actor.player.runtime;
        r.resources.facing = dnf_game::character::movement::MovementDirection::Right;
        r.physics.axes[0].position = (x - 160) as f32;
        r.physics.axes[1].position = y as f32;
        room.world.follow_world([x - 80, y]);
        room.begin_application_dispatch();
        let source = wave(&assets.pvf, &mut actor.player, None, 0)?;
        // 夹具在进入房间后才安装技能，此时才能准备新增的波动剑动作层。
        room.view =
            ActorView::prepare(&mut assets, &mut actor.player, room.view.character.clone())?;
        if blind {
            let r = &mut actor.player.runtime;
            let source = ActiveStatusSource::character(r)?;
            assert!(r.set_active_status(ActiveStatus::Blind, 60, 10000, &[80, 10], source)?);
        }
        let start = actor.player.runtime.resources.now_ms;
        for now in (start..start + 1500).step_by(10) {
            room.dispatch_local(&mut actor, &assets.pvf)?;
            actor
                .player
                .update(now, &Default::default(), Some(room.world.collision_map()))?;
            room.advance_battle(&mut actor, now, &mut assets)?;
            room.dispatch_equipment_hits(&mut actor, &assets.pvf, 0)?;
            room.finish_training_frame(&mut actor, &assets.pvf)?;
            if room.analysis.hits >= 2 {
                break;
            }
        }
        let hits = room.impacts.numbers.displayed_hits();
        eprintln!("修炼场 {weapon} {hits:?} 总伤害 {}", room.analysis.damage);
        assert!(
            room.combat
                .application
                .display
                .iter()
                .any(|(p, _)| p.attacker == source)
        );
        assert_eq!(room.analysis.hits, 2);
        assert_eq!(
            room.analysis.damage,
            hits.iter().map(|n| n.1 as u64).sum::<u64>()
        );
        assert_eq!(hits.iter().filter(|n| n.0 == 44).count(), 1);
        assert_eq!(hits.iter().filter(|n| n.0 == 143).count(), 1);
        let mut canvas = Canvas::desktop()?;
        let mut font = Font::new(assets.font()?)?;
        room.impacts
            .advance(&mut assets, actor.player.runtime.resources.now_ms + 100)?;
        room.scene(&mut assets, &mut font, &actor)?
            .render(&mut assets, &mut font, &mut canvas)?;
        if let Some(out) = std::env::var_os("DNF_DAMAGE_OUTPUT") {
            canvas.save(&std::path::Path::new(&out).join(format!("wave-{weapon}.png")))?;
        }
    }
    Ok(())
}
