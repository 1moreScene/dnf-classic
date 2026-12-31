//! 实际角色武器攻击框打原生耐久对象，验证防御响应没有被地图来源门绕过。
use super::*;
use crate::character::{
    action_entry::{ActionEntryEnvironment, ActionMotion},
    motion_player::AttackSelection,
    weapon::SwordmanWeapon,
};
use crate::passive_object::{NativeTarget, ObjectDefinition, ObjectSpawn};

/// 原生对象的本体控制者与其当前被拘束的角色分别保存，攻击者可以是另一名队员。
fn candidate(id: [u16; 2], kind: crate::action::Kind, team: i32) -> crate::action::Candidate {
    crate::action::Candidate {
        key: if id[0] == 0x211 {
            Key::Monster(id)
        } else {
            Key::Character(id)
        },
        network: Some(id),
        kind,
        team: Some(team),
        position: [400, 250, 0],
        right: true,
        level: 60,
        hp: Some(1000),
        max: Some(1000),
        mp: None,
        alive: true,
        confused: false,
        master: None,
        ai_target: None,
        attack: None,
        velocity: None,
    }
}

/// 六种物理/魔法与元素输入复用真实普攻和武器 ANI，不替换原攻击框及原生受击框。
#[test]
fn noirpera_vapor_player_attack_geometry() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let rules = DamageRules::load(&pvf)?;
    for (index, kind, elements, accepted) in [
        (30513, 0, vec![], false),
        (30513, 1, vec![], true),
        (30514, 0, vec![], false),
        (30514, 0, vec![0], true),
        (30514, 0, vec![1], true),
        (30514, 1, vec![3], false),
        // 6D1AA0 对物理与魔法伤害都执行 4AC520。验证真实武器框与 30517 的缩放框判交。
        (30517, 0, vec![], true),
        (30517, 1, vec![], true),
    ] {
        let mut p = PlayerCharacter::load_job(&pvf, 0, [400., 250., 0.], 0, 0, 60, 0)?;
        p.runtime.network_identity = Some([0x111, 11]);
        p.runtime.controlling = true;
        p.runtime.damage.clock = || 0;
        let (_, doc) = dnf_pvf::character::Document::for_job(&pvf, 0)?;
        p.change_weapon(&pvf, &doc, SwordmanWeapon::Katana.index())?;
        let r = &mut p.runtime;
        r.resources.facing = MovementDirection::Right;
        let handle = r.resources.load_attack(&pvf, AttackSelection::Normal(0))?;
        r.resources.install_attack_info(handle)?;
        let body = r
            .resources
            .motions
            .body_motion(ActionMotion::NormalAttack, 0)
            .context("missing normal attack")?;
        r.resources.motions.setCurrentAnimation(Some(body))?;
        let blade = dnf_pvf::ani::Animation::parse_for_playback(
            &pvf.read("equipment/character/swordman/weapon/katana/katanac/attack1.ani")?,
        )?;
        let mut clip = crate::animation::AnimationClip::from_animation(&blade)?;
        for (frame, timing) in clip
            .frames
            .iter_mut()
            .zip(&r.resources.motions.getCurrentAnimation().unwrap().1.clip.frames)
        {
            frame.delay_ms = timing.delay_ms;
        }
        r.resources
            .motions
            .install_additional_bodies(body, vec![clip.into()])?;
        let mut world = ObjectWorld::default();
        let source = candidate([0x211, 10000], crate::action::Kind::Monster(1051), 100);
        let captive = NativeTarget {
            candidate: candidate([0x111, 22], crate::action::Kind::Character(1), 0),
            state: 9,
            height: 80,
            sleeping: false,
            grabbable: true,
        };
        world.install_native_scene([0x211, 10000], Arc::from([source, captive.candidate]));
        world.install_native_targets(Arc::from([captive]));
        world.stationary_with_binding(
            ObjectSpawn {
                definition: Arc::new(ObjectDefinition::load(&pvf, index)?),
                level: 0,
                master: Some(source.key),
            },
            [400, 250, 0],
            true,
            0,
            Some((0xf000, Some(77))),
        )?;
        if index == 30517 {
            world.advance(400, [400, 250, 0], true)?;
        }
        if index == 30513 {
            world.instances[0].native_contact_target(captive, false, 0)?;
            world.advance(400, [400, 250, 0], true)?;
            assert!(!world.instances[0].damage_boxes().is_empty());
        }
        let object = &world.instances[0];
        let position = object.position();
        let [tx, ty, _, tw, td, _] = object.damage_boxes()[0];
        let motions = &mut p.runtime.resources.motions;
        let mut found = false;
        for i in 0..motions.getCurrentAnimation().unwrap().1.clip.frames.len() {
            motions.seek_frame(i.try_into()?, 0)?;
            motions.advance(0)?;
            if let Some([x, y, _, w, d, _]) = motions.current_attack_boxes().first().copied() {
                p.runtime.physics.axes[0].position = (position[0] + tx + tw / 2 - x - w / 2) as f32;
                p.runtime.physics.axes[1].position = (position[1] + ty + td / 2 - y - d / 2) as f32;
                found = true;
                break;
            }
        }
        assert!(found);
        p.runtime.attack_enabled = true;
        p.runtime.resources.motions.attack.attack_type = kind;
        p.runtime.resources.motions.attack.elemental_properties =
            elements.iter().copied().collect();
        p.runtime.resources.motions.attack.weapon_damage_apply = false;
        p.runtime.resources.motions.attack.damage = 100.;
        p.runtime.resources.now_ms = 400;
        let before = world.instances[0].hp.unwrap();
        let mut packets = Vec::new();
        Battle::attack_objects(&rules, &mut p, &mut world.instances, &mut packets)?;
        assert_eq!(
            !packets.is_empty(),
            accepted,
            "index={index} kind={kind} elements={elements:?}"
        );
        assert_eq!(
            world.instances[0].hp.unwrap() < before,
            accepted,
            "index={index} kind={kind} elements={elements:?}"
        );
        let hp = world.instances[0].hp;
        Battle::attack_objects(&rules, &mut p, &mut world.instances, &mut packets)?;
        assert_eq!(world.instances[0].hp, hp);
    }
    Ok(())
}
