//! 洛兰怪物和场上两个角色均走真实命中与保护入口。
use super::*;
use crate::character::{StateRequest, state::CharacterState};

/// 覆盖临界平面距离、高度、队伍、真实攻击框、物件耐久及破罩事件的独立时钟。
#[test]
fn fighter_nen_guard_room_protection() -> Result<()> {
    let (pvf, _, mut b, party) = fixture()?;
    b.install_control(11, Some(party), 0);
    let mut owner = PlayerCharacter::load_job(&pvf, 1, [400., 230., 0.], 0, 0, 60, 1)?;
    owner.runtime.network_identity = Some([0x111, 11]);
    owner.objects.install_scene([0x111, 11], false, [].into());
    owner.install_skills(&pvf, &[[42, 1]])?;
    for args in [vec![0, 0, 42, 700, 700, 2, 4, 4], vec![1]] {
        owner.receive_state(&StateRequest {
            state: CharacterState::Casting,
            arguments: args,
            priority: 1,
            sent: false,
        })?;
    }
    for t in (0..=800).step_by(10) {
        owner.objects.advance(t, [400, 230, 0], true)?;
    }
    let mut created = vec![];
    owner.objects.publish_creations(0, &mut created)?;
    let mut ally = actor(&pvf, 22, [400, 230, 0])?;
    for (x, z, team, protected) in [
        (510, 165, 0, true),
        (511, 0, 0, false),
        (400, 166, 0, false),
        (400, 0, 1, false),
        (400, 0, 0, true),
    ] {
        ally.runtime.physics.axes[0].position = x as f32;
        ally.runtime.physics.axes[2].position = z as f32;
        ally.runtime.pvp_group = Some(team);
        b.refresh_player_guards(&mut ally, &[&owner])?;
        assert_eq!(
            ally.runtime.common_skills.nen_guard, protected,
            "{x} {z} {team}"
        );
        if protected {
            assert_eq!(ally.runtime.hit_damage_type(), 2);
        }
    }
    b.refresh_player_guards(&mut owner, &[&ally])?;
    assert!(owner.runtime.common_skills.nen_guard);
    // 哥布林 30001 的原 [piercing power] 为零。与罩相交时登记受体、处理贯穿，不能穿罩后再击中人物。
    let m = &mut b.monsters[0];
    let origin = m.instance_candidate().key;
    let stats = m.attack_values();
    let identity = m.identity();
    m.objects.stationary_with_binding(
        crate::passive_object::ObjectSpawn {
            definition: std::sync::Arc::new(crate::passive_object::ObjectDefinition::load(
                &pvf, 30001,
            )?),
            level: 1,
            master: Some(origin),
        },
        [400, 230, 65],
        true,
        800,
        None,
    )?;
    let stone = m.objects.instances.last_mut().unwrap();
    stone.inherit_monster(&stats);
    stone.set_monster_creator(identity);
    assert!(!stone.attack_box_slice().is_empty());
    owner.runtime.resources.now_ms = 800;
    b.attack_player_guards(&mut owner, false, 800)?;
    assert!(b.monsters[0].objects.instances.last().unwrap().dead);
    assert!(
        owner.objects.instances[0]
            .hp
            .is_some_and(|hp| hp > 0 && hp < 700)
    );
    let monster = &mut b.monsters[0];
    monster.position = [360., 230., 0.];
    monster.right = true;
    let slot = monster
        .data
        .attack_slot(0)
        .context("missing original monster attack")?;
    monster.switch(State::Attack(slot), 800)?;
    for t in (810..=2500).step_by(10) {
        b.monsters[0].animation.advance(t)?;
        b.attack_player_guards(&mut owner, true, t)?;
        if !b.hits.is_empty() {
            break;
        }
    }
    assert_eq!(b.hits.len(), 1);
    assert_eq!(
        b.hits[0].target,
        owner.objects.instances[0].local_identity()
    );
    assert!(owner.objects.instances[0].hp.is_some_and(|v| v < 700));
    owner.objects.instances[0].damage(700, true, 2600)?;
    for t in (2600..=2700).step_by(10) {
        owner.objects.advance(t, [400, 230, 0], true)?;
    }
    ally.runtime.resources.now_ms = 2700;
    b.refresh_player_guards(&mut ally, &[&owner])?;
    assert!(!ally.runtime.common_skills.nen_guard);
    assert!(!ally.runtime.damage_box_active());
    ally.runtime.resources.now_ms = 3699;
    ally.runtime.advance_defense_events(false)?;
    assert!(!ally.runtime.damage_box_active());
    ally.runtime.resources.now_ms = 3700;
    ally.runtime.advance_defense_events(false)?;
    assert!(ally.runtime.damage_box_active());
    Ok(())
}

/// 51D914 只允许受体席判交。远端角色的实际攻击框命中敌队罩后，攻击席回放一次 13。
#[test]
fn fighter_nen_guard_duel_ownership() -> Result<()> {
    use crate::character::movement::MovementDirection;
    use dnf_protocol::peer::StationaryObjectPacket;
    let (pvf, _, b, _) = fixture()?;
    let make = |id: u16, remote: bool, x: f32| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&pvf, 1, [x, 230., 0.], 0, 0, 60, 1)?;
        p.runtime.network_identity = Some([0x111, id]);
        p.runtime.pvp_group = Some(if id == 11 { 1 } else { 2 });
        p.runtime.controlling = !remote;
        p.runtime.physics.locally_controlled = !remote;
        p.runtime.resources.facing = MovementDirection::Right;
        p.objects.install_scene([0x111, id], remote, [].into());
        p.install_skills(&pvf, &[[42, 1]])?;
        Ok(p)
    };
    let mut owner = make(11, false, 400.)?;
    let mut observer = make(11, true, 400.)?;
    let mut source = make(22, true, 350.)?;
    let mut local = make(22, false, 350.)?;
    for p in [&mut owner, &mut observer] {
        for args in [vec![0, 0, 42, 700, 700, 2, 4, 4], vec![1]] {
            p.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments: args,
                priority: 1,
                sent: false,
            })?;
        }
    }
    let mut messages = vec![];
    owner.objects.publish_creations(0, &mut messages)?;
    let packet = StationaryObjectPacket::<0>::decode_body(&messages[0].body)?;
    assert!(observer.receive_fighter_stationary(packet, 0)?);
    for t in (0..=800).step_by(10) {
        for p in [&mut owner, &mut observer] {
            p.objects.advance(t, [400, 230, 0], true)?;
        }
    }
    // Attack1.ani 人体只有受击框，攻击框来自武器 LAY。两席均按实际穿戴路径装配 29001 手套。
    let catalog = dnf_pvf::equipment::Catalog::load_runtime(&pvf)?;
    let rules = crate::character::equipment::EquipmentRules::load(&pvf)?;
    let (_, document) = dnf_pvf::character::Document::for_job(&pvf, 1)?;
    let weapon = dnf_protocol::player::EquippedItem {
        slot: 9,
        id: 29001,
        additional: 0,
        attribute: 0,
        durability: 1,
        look: 0,
        enchant: 0,
        enhance_type: 0,
        enhance_value: 0,
        avatar_sockets: vec![],
    };
    for p in [&mut source, &mut local] {
        let mut eq = rules.collect(&pvf, &catalog, 1, std::slice::from_ref(&weapon))?;
        p.change_weapon(&pvf, &document, eq.weapon_index()?)?;
        eq.install_modifiers(&mut p.skill_environment.modifier);
        eq.install_motion_layers(&pvf, &catalog, &mut p.runtime.resources)?;
        eq.refresh_mastery(p)?;
        eq.install_attacks(&mut p.runtime.resources);
        eq.apply(&mut p.runtime.attributes)?;
        p.on_attributes_changed(true, false)?;
        p.runtime.resources.now_ms = 800;
        p.receive_state(&StateRequest {
            state: CharacterState::NormalAttack,
            arguments: vec![0],
            priority: 1,
            sent: false,
        })?;
    }
    let mut hits = vec![];
    let mut armed = false;
    for t in (810..=1400).step_by(10) {
        for p in [&mut source, &mut local] {
            p.runtime.resources.now_ms = t;
            p.runtime.resources.motions.advance(t)?;
        }
        armed |= !source
            .runtime
            .resources
            .motions
            .current_attack_boxes()
            .is_empty();
        source.runtime.pvp_group = Some(1);
        b.attack_duel_guards(&mut source, &mut owner, &mut hits)?;
        assert!(hits.is_empty());
        source.runtime.pvp_group = Some(2);
        b.attack_duel_guards(&mut source, &mut owner, &mut hits)?;
        if !hits.is_empty() {
            break;
        }
    }
    assert!(armed);
    assert_eq!(hits.len(), 1);
    assert!(owner.owns_guard(hits[0].target));
    assert!(owner.objects.instances[0].hp.is_some_and(|hp| hp < 700));
    assert!(b.receive_duel_guard_hit(&mut local, &mut observer, &hits[0])?);
    assert!(!b.receive_duel_guard_hit(&mut local, &mut observer, &hits[0])?);
    assert_eq!(observer.objects.instances[0].hp, Some(700));
    Ok(())
}
