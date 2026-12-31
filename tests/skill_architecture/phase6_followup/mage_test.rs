//! 光电鳗的角色施法、15h 创建及观察席收包。复用两版均有的角色与物件入口。
use crate::{
    character::{
        StateRequest, casting::Casting, movement::MovementDirection, state::CharacterState,
    },
    jobs::player::PlayerCharacter,
};
use anyhow::{Context, Result};
use dnf_protocol::peer::{
    CREATE_PASSIVE_OBJECT, ParticleMovement, PassiveObjectPacket, passive_network,
};
use dnf_pvf::Archive;

const OWNER: [u16; 2] = [0x111, 7];
const SEAT: u8 = 1;
const FLUORESCENT: i32 = 17;
const OBJECT: u16 = 23010;
const CHARGE_MS: i32 = 800;

/// 复用 mage_elemental_weapon_casts 的施法向量，两席都经过准备和出手，三发仅由控制席创建。
fn cast(pvf: &Archive, remote: bool, right: bool, elapsed: i32) -> Result<PlayerCharacter> {
    let mut p = PlayerCharacter::load_job(pvf, 3, [400., 230., 0.], 4, 0, 60, 1)?;
    p.install_skills(pvf, &[[FLUORESCENT as u8, 1]])?;
    p.runtime.network_identity = Some(OWNER);
    p.runtime.controlling = !remote;
    p.runtime.physics.locally_controlled = !remote;
    p.skill_environment.controlling = !remote;
    p.skill_environment.network_identity = Some(OWNER);
    p.runtime.resources.facing = if right {
        MovementDirection::Right
    } else {
        MovementDirection::Left
    };
    p.objects.install_scene(OWNER, remote, [].into());
    let skill = &p.runtime.skills.skills[&FLUORESCENT];
    let prepare = skill.casting_time(&mut p.skill_environment);
    let mut arguments =
        Casting::arguments(FLUORESCENT, prepare, skill.static_data(0, None), 2).to_vec();
    arguments.extend([1000, 1000, -1, CHARGE_MS]);
    p.runtime.resources.attributes.cast_speed = 1250;
    p.receive_state(&StateRequest {
        state: CharacterState::Casting,
        arguments,
        priority: 1,
        sent: true,
    })?;
    p.runtime.resources.now_ms += prepare * 1000 / 1250 + elapsed;
    p.receive_state(&StateRequest {
        state: CharacterState::Casting,
        arguments: vec![1, elapsed],
        priority: 1,
        sent: true,
    })?;
    Ok(p)
}

/// 每发先尝试错来源、错席和畸形参数，再交付原包及重放，避免已占用的身份掩盖其他拒绝条件。
#[test]
fn phase6_followup_mage17_fluorescent_control_and_peer() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (right, elapsed, fraction) in [
        (true, 0, 0u16),
        (false, CHARGE_MS / 2, 500),
        (true, CHARGE_MS, 1000),
    ] {
        let mut control = cast(&pvf, false, right, elapsed)?;
        let mut peer = cast(&pvf, true, right, elapsed)?;
        let now = peer.runtime.resources.now_ms;
        let mut messages = Vec::new();
        control.objects.publish_creations(SEAT, &mut messages)?;
        assert_eq!(messages.len(), 3);
        assert_eq!(control.objects.instances.len(), 3);
        assert!(peer.objects.instances.is_empty());
        println!(
            "PROBE mage17 charge={fraction} right={right} sent={} peer_before={}",
            messages.len(),
            peer.objects.instances.len()
        );
        let mut angles = Vec::new();
        for (shot, m) in messages.iter().enumerate() {
            assert_eq!(m.opcode, CREATE_PASSIVE_OBJECT);
            let packet = PassiveObjectPacket::<ParticleMovement>::decode_particle(&m.body)?;
            assert_eq!(packet.owner, OWNER);
            assert_eq!(packet.identity[0], passive_network(SEAT));
            assert_eq!(packet.secondary, [u16::MAX, 0]);
            assert_eq!((packet.index, packet.parameter), (OBJECT, 1));
            assert_eq!(packet.motion.right, right);
            assert_eq!(packet.data, fraction.to_le_bytes());
            angles.push(packet.motion.rotation[0]);
            let mut bad = packet.clone();
            bad.owner[1] += 1;
            let wrong_owner = peer.receive_mage_moving(bad, SEAT, now)?;
            let wrong_seat = peer.receive_mage_moving(packet.clone(), SEAT ^ 1, now)?;
            let mut bad = packet.clone();
            bad.data.pop();
            let short = peer.receive_mage_moving(bad, SEAT, now)?;
            let mut bad = packet.clone();
            bad.motion.rotation[0] += 1;
            let wrong_angle = peer.receive_mage_moving(bad, SEAT, now)?;
            let mut bad = packet.clone();
            bad.motion.life += 1;
            let wrong_life = peer.receive_mage_moving(bad, SEAT, now)?;
            assert!(!wrong_owner && !wrong_seat && !short && !wrong_angle && !wrong_life);
            assert_eq!(peer.objects.instances.len(), shot);
            println!(
                "PROBE mage17 charge={fraction} shot={shot} wrong_owner={wrong_owner} wrong_seat={wrong_seat} short={short} wrong_angle={wrong_angle} wrong_life={wrong_life}"
            );
            let accepted = peer.receive_mage_moving(packet.clone(), SEAT, now)?;
            assert!(accepted);
            let replay = peer.receive_mage_moving(packet.clone(), SEAT, now)?;
            assert!(!replay);
            assert_eq!(peer.objects.instances.len(), shot + 1);
            let src = control
                .objects
                .instances
                .iter()
                .find(|o| o.network_identity() == Some(packet.identity))
                .context("控制席缺少该发光电鳗")?;
            let dst = &peer.objects.instances[shot];
            assert_eq!(dst.network_identity(), Some(packet.identity));
            assert!(src.isMyControlObject() && !dst.isMyControlObject());
            assert_eq!(dst.definition.index, u32::from(OBJECT));
            let a = src.attack.as_ref().context("控制席缺少光电鳗攻击数据")?;
            let b = dst.attack.as_ref().context("观察席缺少光电鳗攻击数据")?;
            assert_eq!(
                (a.damage_bonus, a.damage.to_bits()),
                (b.damage_bonus, b.damage.to_bits())
            );
            println!(
                "PROBE mage17 charge={fraction} shot={shot} angle={} life={} accepted={accepted} replay={replay} count={} bonus={} damage_bits={}",
                packet.motion.rotation[0],
                packet.motion.life,
                peer.objects.instances.len(),
                b.damage_bonus,
                b.damage.to_bits()
            );
        }
        angles.sort_unstable();
        assert_eq!(angles, [0, 120, 240]);
        let mut extra = Vec::new();
        control.objects.publish_creations(SEAT, &mut extra)?;
        peer.objects.publish_creations(SEAT, &mut extra)?;
        assert!(extra.is_empty());
        println!(
            "PROBE mage17 charge={fraction} angles={angles:?} extra={}",
            extra.len()
        );
    }
    Ok(())
}
