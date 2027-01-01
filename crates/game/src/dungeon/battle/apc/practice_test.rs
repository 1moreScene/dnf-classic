//! 用原始 MAP、AIC、技能与伤害入口验证练习 APC 的登记和自动操作。
use super::*;
use crate::{
    character::{StateRequest, state::CharacterState},
    combat::character_hit::receive_attack_hit,
};
use dnf_protocol::{
    peer::HitPacket,
    pvp::{PRACTICE, PvpRoomInfo, PvpRoomState, PvpSeatInfo, PvpSeats},
};

/// 练习房只向对象控制表登记本机，第二席留给本地虚拟用户。
fn practice_room(map: u16, actor: u16) -> PvpRoomInfo {
    PvpRoomInfo {
        title: 0,
        name: None,
        password: false,
        state: PvpRoomState {
            room: 1,
            state: 0,
            host: 0,
            map,
            mode: PRACTICE,
            extra: 0,
        },
        seats: PvpSeats {
            room: 1,
            mode: PRACTICE,
            changes: vec![PvpSeatInfo {
                seat: 0,
                team: 1,
                actor,
            }],
        },
    }
}

/// 48F820 取同一随机序列的第 1、2 和 1000 个点。首个格子只许红队通过。
#[test]
fn practice_apc_spawn_uses_team_and_retries() -> Result<()> {
    let mut map = CNRDMap {
        original_gate_cells: Default::default(),
        tiles: vec![vec![[0; 14]]],
        extended_tiles: vec![],
        virtual_movable_area: vec![],
        passive_objects: vec![],
    };
    let area = [0, 0, 220, 11];
    let seed = Battle::practice_spawn_seed(11, true);
    assert_eq!(seed, 131082);
    assert_eq!(Battle::practice_spawn_seed(11, false), 65558);
    map.tiles[0][0][11] = 3;
    assert_eq!(map.getPVPStartPos(seed, [2, 2], area, 0)?, [184, 3]);
    assert_eq!(map.getPVPStartPos(seed, [2, 2], area, 1)?, [138, 3]);
    map.tiles[0][0] = [2; 14];
    assert_eq!(map.getPVPStartPos(seed, [2, 2], area, 1)?, [64, 2]);
    Ok(())
}

/// AI 自主选键后用当前 ANI 的攻击框与本机受击框求交，命中通知使用实际交集。
fn counter_contact(actor: &Apc, player: &PlayerCharacter) -> Option<HitPacket> {
    let a = &actor.player.runtime;
    let b = &player.runtime;
    if !a.attack_enabled || !b.hit_enabled || !b.damage_box_active() {
        return None;
    }
    let contact = crate::collision::intersect_animation_boxes(
        &a.resources.motions.current_attack_boxes(),
        a.position(),
        GetDirection(&a.resources) == MovementDirection::Right,
        &b.resources.motions.current_frame()?.damage_boxes,
        b.position(),
        GetDirection(&b.resources) == MovementDirection::Right,
    )?;
    let [_, y, z, w, d, h] = contact.temporary_contact();
    Some(HitPacket {
        attacker: actor.identity(),
        target: b.network_identity?,
        contact_x_bits: contact.origin[0].to_bits(),
        contact_remaining: [y, z, w, d, h],
        stuck: false,
        random_seed: 1,
    })
}

/// 开关前后都通过实际本地控制席驱动，命中使用 13h 解析后的受体入口。
#[test]
fn practice_apc() -> Result<()> {
    let pvf = crate::test_archive()?;
    let maps = MapCatalog::load(&pvf)?;
    let equipment = Catalog::load_runtime(&pvf)?;
    let rules = EquipmentRules::load(&pvf)?;
    let pvp = dnf_pvf::pvp::Rules::load(&pvf)?;
    let mut counts = [0; 2];
    for id in &pvp.order[1..] {
        let map = &maps.maps[id].map;
        let area = map
            .practice_areas()
            .context("missing practice spawn area")?;
        if let Some(explicit) = map.pvp_practice_start_area {
            assert_eq!(area, explicit);
            counts[0] += 1;
        } else {
            assert_eq!(area, map.pvp_start_area.unwrap()[4..]);
            counts[1] += 1;
        }
    }
    assert_eq!(counts, [3, 6]);
    let map = pvp.order[1];
    let data = &maps.maps[&map];
    let area = data
        .map
        .practice_areas()
        .context("missing practice spawn area")?;
    let collision = CNRDMap::load(&pvf, &data.path, &data.map)?;
    let entry = crate::dungeon::DungeonEntry::pvp(
        map,
        collision,
        area[..4].try_into()?,
        1,
        Default::default(),
    );
    let room = entry.room().unwrap();
    let local_id = 11;
    let info = practice_room(map, local_id);
    let mut countered = false;
    assert_eq!(pvp.practice.len(), 8);
    for (&slot, &index) in &pvp.practice {
        let mut player = PlayerCharacter::load_job_in_mode(&pvf, 0, [0.; 3], 0, 0, 60, 0, 4)?;
        player.runtime.network_identity = Some([0x111, local_id]);
        player.skill_environment.network_identity = player.runtime.network_identity;
        player.runtime.damage.clock = || 0;
        player.runtime.pvp_group = Some(0);
        player.enter_pvp(&pvf)?;
        let point = room.practice_spawn(
            Battle::practice_spawn_seed(local_id, false),
            player.runtime.footprint,
            area[..4].try_into()?,
            0,
        )?;
        player.place_in_room(room, 0, point)?;
        player.receive_state(&StateRequest {
            state: CharacterState::NormalAttack,
            arguments: vec![0],
            priority: 0,
            sent: true,
        })?;
        let mut battle = Battle::load(&pvf, &maps, room, false, 0)?;
        battle.install_control(local_id, None, 0);
        battle.install_pvp_control(&info)?;
        let actor = battle
            .install_practice_apc(
                &pvf,
                &maps,
                &equipment,
                &rules,
                room,
                index,
                area[4..].try_into()?,
                false,
                0,
            )
            .with_context(|| format!("practice slot {slot}, AIC {index}"))?;
        assert_eq!(u32::from(actor.getAICharacterIndex()), index);
        assert_eq!(actor.master, Some(local_id));
        assert_ne!(actor.identity()[1], local_id);
        assert!(!actor.hostile() && IsMyControlObject(&actor.player.runtime));
        assert_eq!(actor.player.runtime.pvp_hit_group(), Some(1));
        assert_eq!(actor.player.skill_environment.modifier.mode, 4);
        assert_eq!(actor.player.runtime.resources.statuses.mode, 4);
        assert_eq!(
            actor.player.runtime.level as u8,
            actor.ai.scripts.character.profile.identity.level
        );
        assert!(actor.player.runtime.attributes.pvp.is_some());
        assert_eq!(actor.player.runtime.pvp_protection(), [true; 5]);
        assert!(actor.ai.scripts.diagnostics.is_empty());
        let hp = actor.player.runtime.hp.value;
        assert_eq!(hp, actor.player.runtime.attributes.integer("[hp max]")?);
        let position = actor.player.runtime.position();
        actor.player.runtime.damage.clock = || 0;
        assert!(battle.has_summon_work_for(&player));
        let damage = battle.rules.clone();
        let mut deaths = Vec::new();
        for now in (0..=1000).step_by(20) {
            battle.advance_apcs(&player, &[], &room.collision, now, &mut deaths)?;
        }
        let actor = battle.practice_apc_mut().unwrap();
        assert_eq!(actor.player.runtime.position(), position);
        assert_eq!(actor.player.runtime.action.state, CharacterState::Standing);
        assert!(!actor.ai.playing());
        // 15206、604 和 600 的 [vision] 仅 400，地图出生位可能在视野之外。近身后才开始交战。
        player.runtime.physics.axes[0].position = (position[0] - 50) as f32;
        player.runtime.physics.axes[1].position = position[1] as f32;
        assert!(actor.sees(player.runtime.position()));
        let hit = HitPacket {
            attacker: player.runtime.network_identity.unwrap(),
            target: actor.identity(),
            contact_x_bits: (position[0] as f32).to_bits(),
            contact_remaining: [position[1].try_into()?, 0, 10, 10, 10],
            stuck: false,
            random_seed: 1,
        };
        let result = receive_attack_hit(&hit, &mut player, &mut actor.player, &damage, None)?;
        assert!(result.received && result.report.is_some_and(|p| p.applied > 0));
        assert!(actor.player.runtime.hp.value < hp);
        actor.event(&player, hp, true, false, 1000)?;
        assert!(!actor.ai.playing());
        actor.set_practice_ai(true);
        for now in (1020..=6020).step_by(20) {
            battle
                .advance_apcs(&player, &[], &room.collision, now, &mut deaths)
                .with_context(|| format!("AIC {index} t={now}"))?;
            let actor = battle.practice_apc_mut().unwrap();
            if !countered && let Some(hit) = counter_contact(actor, &player) {
                assert!(actor.ai.key_use_times().iter().any(Option::is_some));
                let before = player.runtime.hp.value;
                let result =
                    receive_attack_hit(&hit, &mut actor.player, &mut player, &damage, None)?;
                countered = result.received && player.runtime.hp.value < before;
            }
        }
        let actor = battle.practice_apc_mut().unwrap();
        assert_eq!(
            actor.ai_target,
            player
                .runtime
                .network_identity
                .map(crate::action::Key::Character)
        );
        actor.set_practice_ai(false);
        assert!(actor.ai_target.is_none() && !actor.ai.playing());
        assert!(deaths.is_empty());
        assert!(
            battle
                .install_practice_apc(
                    &pvf,
                    &maps,
                    &equipment,
                    &rules,
                    room,
                    index,
                    area[4..].try_into()?,
                    false,
                    6020
                )
                .is_err()
        );
    }
    assert!(countered, "no natural APC attack reached the player");
    Ok(())
}
