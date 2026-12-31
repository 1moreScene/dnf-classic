//! 同图两个独立客户端副本，经本机 UDP 投递构造人物、技能输入和定点物件通知。
use super::*;
use crate::touch_pad::Support;
use dnf_protocol::peer::{CREATE_PASSIVE_OBJECT, PassiveObjectHeader};

/// 为蓝拳双席用例一次挂载角色、武器、技能环和实际消耗品资源。
pub(super) fn assets() -> Result<Assets> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dnf-client");
    let mut a = Assets::open(&root)?;
    for pack in [
        "equipment-apc",
        "career",
        "character-effects",
        "priest_common",
        "priest_monk",
        "common-skill",
        "character-action",
        "skill-quickslot",
    ] {
        a.mount(&format!("{pack}-resources.json"))?;
    }
    Ok(a)
}

/// 按真实穿戴资料分别建立两席视图，9 号为蓝拳，10 号仍为原队友。双方出生在同一地面。
pub(super) fn pair(
    a: &mut Assets,
    weapon: u32,
    extras: &[[u8; 2]],
) -> Result<[(DungeonScene, ActiveCharacter); 2]> {
    let load = |a: &Assets, id: u16| -> Result<(Character, CharacterDetails)> {
        let (mut c, mut d) = priest_common::priest(a, id, weapon, 13)?;
        if id == 9 {
            c.growth = 0x12;
            d.skills.extend_from_slice(extras);
            let (_, doc) = dnf_pvf::character::Document::for_job(&a.pvf, 4)?;
            d.stats = CharacterStats::new(AttributeRecord::for_level(&doc, 60, 2)?.wire(100))?;
        }
        Ok((c, d))
    };
    let (mut source, mut leader) = party_with_loadout(a, 9, 1, load)?;
    let (mut peer, mut recipient) = party_with_loadout(a, 10, 1, load)?;
    for (room, local) in [(&mut source, &mut leader), (&mut peer, &mut recipient)] {
        let [x, y] = room.world.ground_position([420, 340]);
        for actor in [&mut *local, &mut room.others[0].active] {
            let p = &mut actor.player;
            let dx = if actor.actor_id == 9 { 0 } else { 60 };
            assert!(
                p.runtime
                    .teleport(room.world.collision_map(), [x + dx, y, 0])
            );
            p.runtime.resources.facing = MovementDirection::Right;
        }
        room.update_auras(local, &a.pvf, 100)?;
    }
    Ok([(source, leader), (peer, recipient)])
}

/// 13、35、37 都由触控技能环发送；真实 NUDP 每份数据报交付两次，观察端只生成一套人物和飓风。
#[test]
fn monk_apparition_udp() -> Result<()> {
    let mut a = assets()?;
    for weapon in [0, 35001, 35300, 35600, 35900, 36200] {
        let [(_source, mut leader), (mut peer, mut recipient)] =
            pair(&mut a, weapon, &[[35, 5], [36, 1], [37, 1]])?;
        let p = &mut leader.player;
        let mut stock = Item {
            slot: 73,
            id: 3037,
            additional: 10,
            ..Default::default()
        };
        p.skill_environment.inventory.observe(&stock);
        p.runtime.skill_input.entries.fill(None);
        for (i, id) in [13, 35, 37].into_iter().enumerate() {
            p.runtime.skill_input.entries[dnf_protocol::skill::QUICK_SLOTS[i] as usize] = Some(id);
        }
        let mut touch = Support::default();
        let mut created = vec![];
        let mut mirrored = false;
        for now in (110..=3900).step_by(10) {
            match now {
                120 => touch.start(p, 13),
                1400 => touch.start(p, 35),
                2200 => {
                    crate::dungeon::skill_render_test::monk_apparition::consume(p, 35, &mut stock)?
                }
                2700 => touch.start(p, 37),
                _ => {}
            }
            let mut wire = vec![];
            touch.frame(p, now, &mut wire)?;
            p.objects.publish_creations(0, &mut wire)?;
            peer.others[0]
                .active
                .player
                .update(now, &Default::default(), None)?;
            recipient.player.runtime.resources.now_ms = now;
            if !wire.is_empty() {
                for msg in priest_common::udp(wire)? {
                    let opcode = msg.opcode;
                    if opcode == CREATE_PASSIVE_OBJECT {
                        created.push(PassiveObjectHeader::decode(&msg.body)?.index);
                    }
                    assert!(
                        peer.receive(9, msg, &mut recipient, &a.pvf)?,
                        "{now} {opcode:x}"
                    );
                }
            }
            let q = &peer.others[0].active.player;
            mirrored |= p.effects.shadow_boxers.len() == 2 && q.effects.shadow_boxers.len() == 2;
            assert_eq!(
                !p.runtime.resources.motions.isCarryWeapon(), !q.runtime.resources.motions.isCarryWeapon(),
                "{now}"
            );
            assert_eq!(
                p.runtime.common_skills.active(35),
                q.runtime.common_skills.active(35),
                "{now}"
            );
        }
        crate::dungeon::skill_render_test::monk_apparition::consume(p, 37, &mut stock)?;
        assert!(mirrored);
        assert_eq!(created, [24002, 24008]);
        let ids = |p: &dnf_game::jobs::player::PlayerCharacter| {
            p.objects
                .instances
                .iter()
                .filter(|o| o.definition.index == 24008)
                .map(|o| o.network_identity())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(p).len(), 1);
        assert_eq!(ids(p), ids(&peer.others[0].active.player));
    }
    Ok(())
}

/// 实际手机环经过 19、05 和 1A，验证空槽及每种武器跟随控制席，重传不会重复发招或重置计时。
#[test]
fn monk_combo_udp() -> Result<()> {
    use dnf_protocol::peer::{CHANGE_SKILL_EFFECT, SkillEffectPacket};
    let mut a = assets()?;
    for weapon in [0, 35001, 35300, 35600, 35900, 36200] {
        let [(_source, mut leader), (mut peer, mut recipient)] =
            pair(&mut a, weapon, &[[4, 1], [17, 10], [78, 1]])?;
        let p = &mut leader.player;
        p.skill_environment.inventory.observe(&Item {
            slot: 73,
            id: 3037,
            additional: 10,
            ..Default::default()
        });
        p.runtime.skill_input.entries.fill(None);
        for (i, id) in [13, 78, 4].into_iter().enumerate() {
            p.runtime.skill_input.entries[dnf_protocol::skill::QUICK_SLOTS[i] as usize] = Some(id);
        }
        let mut touch = Support::default();
        let mut seen = vec![];
        let mut changes = 0;
        for now in (110..=9400).step_by(10) {
            let state = p.runtime.action.state.native_code();
            match now {
                120 => touch.start(p, 13),
                1400 => touch.start(p, 78),
                5200 => touch.start(p, 4),
                _ if now % 60 == 0
                    && state == 45
                    && p.runtime.action.first_state_argument != Some(2) =>
                {
                    touch.start(p, 78)
                }
                _ if now % 60 == 0
                    && state == 37
                    && p.runtime.action.first_state_argument == Some(0) =>
                {
                    touch.start(p, 4)
                }
                _ => {}
            }
            let mut wire = vec![];
            touch.frame(p, now, &mut wire)?;
            p.objects.publish_creations(0, &mut wire)?;
            peer.others[0]
                .active
                .player
                .update(now, &Default::default(), None)?;
            recipient.player.runtime.resources.now_ms = now;
            if !wire.is_empty() {
                for msg in priest_common::udp(wire)? {
                    let opcode = msg.opcode;
                    if opcode == CHANGE_SKILL_EFFECT && msg.body.get(4) == Some(&78) {
                        let packet = SkillEffectPacket::<4>::decode_body(&msg.body)?;
                        assert!(f32::from_le_bytes(packet.data).is_finite());
                        changes += 1;
                    }
                    assert!(
                        peer.receive(9, msg, &mut recipient, &a.pvf)?,
                        "{weapon} {now} {opcode:x}"
                    );
                }
            }
            let q = &peer.others[0].active.player;
            assert_eq!(
                !p.runtime.resources.motions.isCarryWeapon(), !q.runtime.resources.motions.isCarryWeapon(),
                "{weapon} {now}"
            );
            let state = p.runtime.action.state.native_code();
            if matches!(state, 37 | 45) {
                let step = (state, p.runtime.action.first_state_argument);
                assert_eq!(
                    step,
                    (
                        q.runtime.action.state.native_code(),
                        q.runtime.action.first_state_argument
                    ),
                    "{weapon} {now}"
                );
                if seen.last() != Some(&step) {
                    seen.push(step);
                }
            }
        }
        assert!(changes > 0, "{weapon}");
        assert_eq!(
            seen,
            [
                (45, Some(0)),
                (45, Some(1)),
                (45, Some(2)),
                (37, Some(0)),
                (37, Some(1))
            ],
            "{weapon}"
        );
    }
    Ok(())
}
