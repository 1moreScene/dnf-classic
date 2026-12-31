//! 角色公共入口只交出原 05 预检通过的组合身份。定点物件的错误载荷不能进入其它对象。
use crate::{
    character::state::CharacterState,
    global::network::GetObjectId,
    jobs::{mage::MageState, player::PlayerCharacter, priest::PriestState},
};
use anyhow::Result;
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket, passive_network};
use dnf_pvf::Archive;

/// 预检只读取已装载职业、当前状态号和原始参数。负数形式的组合身份应保留两个 WORD。
#[test]
fn caster_grab_request_width_and_identity() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut priest = PlayerCharacter::load_job(&a, 4, [300., 300., 0.], 0, 0, 60, 3)?;
    let mut mage = PlayerCharacter::load_job(&a, 3, [300., 300., 0.], 0, 0, 60, 3)?;
    priest.install_skills(&a, &[[41, 2], [88, 1], [8, 1]])?;
    mage.install_skills(&a, &[[65, 1]])?;
    let home = CharacterState::for_job(PriestState::HomeRun).native_code() as u8;
    let dash = CharacterState::for_job(PriestState::Smasher).native_code() as u8;
    let poke = CharacterState::for_job(MageState::PokeThrow).native_code() as u8;
    let identity = [0x8111, 23];
    let key = GetObjectId(identity) as i32;
    assert_eq!(priest.peer_grab_request(home, &[1, key, 0]), Some(identity));
    for args in [&[1, key, -1][..], &[0, key, 0], &[1, key], &[1, key, 0, 1]] {
        assert_eq!(priest.peer_grab_request(home, args), None);
    }
    for (actor, state) in [(&mage, poke), (&priest, dash)] {
        assert_eq!(actor.peer_grab_request(state, &[1, key]), Some(identity));
        for args in [&[0, key][..], &[1], &[1, key, 0]] {
            assert_eq!(actor.peer_grab_request(state, args), None);
        }
    }
    Ok(())
}

/// 已有意念驱动时也不可接收其它职业物件的错席、错宽与错误归属。只走正式接收口。
#[test]
fn priest_rejects_malformed_stationary_objects() -> Result<()> {
    use crate::passive_object::{
        exorcist_mastery::{AXE, SCYTHE},
        priest_monk::{CORKSCREW, HURRICANE, SHADOW},
    };
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let mut p = PlayerCharacter::load_job(&a, 4, [300., 300., 0.], 0, 0, 60, 2)?;
    p.install_skills(
        &a,
        &[
            [13, 1],
            [35, 1],
            [36, 1],
            [37, 1],
            [76, 1],
            [82, 1],
            [83, 1],
        ],
    )?;
    p.runtime.controlling = false;
    p.runtime.network_identity = Some([0x111, 22]);
    p.objects.install_scene([0x111, 22], true, [].into());
    for index in [
        SCYTHE, AXE, CORKSCREW, HURRICANE, SHADOW, 24003, 24032, 24004, 24005, 24023, 24026, 24006,
        24024,
    ] {
        let packet = StationaryObjectPacket {
            owner: Some([0x111, 23]),
            identity: [passive_network(1), 19],
            index,
            parameter: 0,
            direction: ObjectDirection::Neutral,
            position: [0; 3],
            data: [0; 1],
        };
        assert!(!p.receive_skill_object(packet.clone(), 2, 0)?);
        assert!(!p.receive_skill_object(packet.clone(), 1, 0)?);
        assert!(!p.receive_skill_object(packet.clone(), 1, 0)?);
        // 再提供正确归属，保留同一字节的非法附加区。分别检验错席和正常接收席。
        let owned = StationaryObjectPacket {
            owner: p.runtime.network_identity,
            ..packet
        };
        assert!(!p.receive_skill_object(owned.clone(), 2, 0)?);
        assert!(!p.receive_skill_object(owned.clone(), 1, 0)?);
        assert!(!p.receive_skill_object(owned, 1, 0)?);
        assert!(p.objects.instances.is_empty());
    }
    Ok(())
}
