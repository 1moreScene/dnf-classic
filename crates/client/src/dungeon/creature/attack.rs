//! 05h 只登记一次动作。主体、物件、状态各自由原回调时点消费，观察席不重发 15h。
use super::*;
use dnf_game::{
    creature::{
        Rush,
        attack::{Emission, hit_status},
    },
    dungeon::battle::Battle,
};
use dnf_protocol::peer::{HitPacket, ObjectDirection};

/// 各类型的 537490 后置处理。进入动作时保留对象参数，避免远端用新一帧的角色朝向推算创建包。
pub(super) fn prepare(
    pvf: &Archive,
    pet: &mut Pet,
    source: Attack,
    tier: usize,
    owner: [i32; 3],
    now: i32,
) -> Result<()> {
    let species = pet.species;
    if matches!((species, tier), (7 | 9, _) | (10, 0)) {
        pet.remember_attack_origin();
    }
    pet.attack.status = hit_status(&pet.info, species, tier, source)?;
    match (species, tier) {
        (1, 1) => pet.attack.wave = Some(pet.follow.start_wave(&pet.info, owner, now)),
        (3, 1) | (10 | 22..=24, 0) => {
            pet.rush = Some(Rush::contact(
                pvf,
                &pet.info,
                source,
                species,
                tier,
                &mut pet.follow,
                owner,
                now,
            )?)
        }
        (8, 0) => pet.attack.until = Some(now + pet.info.integers[0]),
        (8, 1) => pet.attack.until = Some(now + pet.info.integers[2]),
        (10, 1) => pet.attack.until = Some(now + pet.info.integers[1]),
        (22..=24 | 41, 1) => pet.attack.jump(&mut pet.follow, &pet.info, species)?,
        _ => {}
    }
    for emission in pet.attack.emissions(
        &pet.info,
        species,
        pet.follow.position(),
        owner,
        pet.follow.right,
    )? {
        pet.attack.expect(emission.index, emission.parameter);
    }
    Ok(())
}

/// 88DF10、88C07A、88D8C5 的场景遍历在离开状态 5 时触发。05h 的接收席也需要更新自己的受控对象。
pub(super) fn release(
    pet: &mut Pet,
    battle: &mut Battle,
    active: &mut ActiveCharacter,
    pvf: &Archive,
    remote: bool,
    net: Option<u16>,
    now: i32,
) -> Result<()> {
    let actor = active.actor_id;
    let player = &mut active.player;
    let sequence = &mut pet.attack;
    if pet.species == 8 && sequence.tier == 1 && !sequence.bound && !sequence.finished {
        battle.creature_bind_rope(pvf, player, &pet.info, pet.follow.position(), now)?;
        sequence.bound = true;
    }
    if !sequence.due(pet.species)
        || !dnf_game::creature::attack::supports(pet.species, sequence.tier)
    {
        return Ok(());
    }
    let source = sequence.source.context("missing active creature attack")?;
    let position = pet.follow.position();
    if sequence.tier == 1 && matches!(pet.species, 2 | 5 | 8) {
        let radius = match pet.species {
            2 => Some(pet.info.integers[4]),
            8 => Some(pet.info.integers[3]),
            _ => None,
        };
        let resistance = if pet.species == 5 {
            Some(
                skill_value(
                    &pet.info,
                    1,
                    0,
                    i32::from(source.level),
                    i32::from(source.owner_level),
                )
                .context("missing CRE resistance")?,
            )
        } else {
            None
        };
        battle.creature_area(
            player,
            actor,
            position,
            radius,
            sequence.status.as_ref(),
            resistance,
            now,
        )?;
    }
    if !remote {
        let owner = player.runtime.position();
        for emission in
            sequence.emissions(&pet.info, pet.species, position, owner, pet.follow.right)?
        {
            // 886349、88637E、886470 取 +198，不以宠物自身充当 60022、60023 的父对象。
            let creator = if matches!(emission.index, 60022 | 60023) {
                player
                    .runtime
                    .network_identity
                    .context("missing CRE character owner")?
            } else {
                [CREATURE_NETWORK, actor]
            };
            let id = emission.emit(&mut player.objects, pvf, source, creator, net, now)?;
            sequence.install(&mut player.objects, id, pvf, now)?;
        }
    }
    sequence.released = true;
    Ok(())
}

/// 88E20B 仅终结技把 13h 目标转交给 CNHellFire。观察席登记同一数量，等待后续创建报文。
pub(super) fn after_hit(
    pet: &mut Pet,
    battle: &Battle,
    hit: &HitPacket,
    local: Option<(&mut ActiveCharacter, &Archive, Option<u16>)>,
    now: i32,
) -> Result<()> {
    if pet.species == 3 && pet.attack.tier == 1 && !hit.stuck {
        if let Some((active, pvf, net)) = local {
            if let Some(position) = battle.creature_target(hit.target) {
                let source = pet.attack.source.context("missing CRE hit owner")?;
                let id = Emission {
                    index: 60008,
                    parameter: 0,
                    position,
                    direction: ObjectDirection::Neutral,
                }
                .emit(
                    &mut active.player.objects,
                    pvf,
                    source,
                    hit.attacker,
                    net,
                    now,
                )?;
                pet.attack
                    .install(&mut active.player.objects, id, pvf, now)?;
            }
        } else {
            pet.attack.expect(60008, 0)
        }
    }
    Ok(())
}

/// 889175、894505 及 8891EE、89457E 的 +BC 为 4A61A0，方向 -1、步长 3、搜索上限 100。
pub(super) fn claw_point(
    map: &dnf_game::world::CNRDMap,
    pet: &Pet,
    [x, y, z]: [i32; 3],
) -> [i32; 3] {
    use dnf_game::world::{CNRDMap, CollisionFootprint};
    let [u, v] = CNRDMap::find_position([x, y], 100, |x, y| {
        map.can_place(&CollisionFootprint {
            position: [x, y, z],
            width: pet.info.width[0],
            depth: pet.info.width[1],
            team: 0,
            bounded_by_map: true,
        })
    })
    .unwrap_or([x, y]);
    [u, v, z]
}

/// 8908B0 直接从旧位置的特效对象取三轴。双爪另外按当前地图重新核实脚底位置。
pub(super) fn restore(map: &dnf_game::world::CNRDMap, pet: &mut Pet, right: bool, now: i32) {
    let Some(mut pos) = pet.take_attack_origin() else {
        return;
    };
    if matches!(pet.species, 7 | 9) {
        pos[2] = pet.info.floating_height;
        pos = claw_point(map, pet, pos);
    }
    pet.follow = dnf_game::creature::Follow::new(pos, right, pos[2], now);
}
