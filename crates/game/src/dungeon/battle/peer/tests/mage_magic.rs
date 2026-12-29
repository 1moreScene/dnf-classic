//! 1A 驱散目标按身份只投递一次，不允许远端任意指定同队角色。
use super::*;
use crate::action::{Candidate, Key, Kind};
use crate::character::{StateRequest, state::CharacterState};
use dnf_protocol::peer::SkillTargetPacket;
use dnf_pvf::equipment::ChangeStatus;

/// 近处一名敌人、同队队员和圈外对象。敌人带两份增益，一级技能仅解除一份。
#[test]
fn mage_dispel_receive_and_limit() -> Result<()> {
    let (pvf, _, mut battle, party) = fixture()?;
    battle.install_control(11, Some(party), 0);
    let owner = [0x111, 11];
    let ally = [0x111, 22];
    let mob = &mut battle.monsters[0];
    mob.position = [280., 60., 0.];
    for kind in [0, 1] {
        mob.attach_stat_group(
            vec![ChangeStatus {
                kind,
                percent: false,
                value: 30.,
            }],
            5000,
            0,
            true,
            None,
        );
    }
    let enemy = mob.object_candidate().context("monster missing")?;
    let me = Candidate {
        key: Key::Character(owner),
        network: Some(owner),
        team: Some(0),
        kind: Kind::Character(3),
        position: [180, 60, 0],
        ..enemy
    };
    let friend = Candidate {
        key: Key::Character(ally),
        network: Some(ally),
        position: [190, 60, 0],
        ..me
    };
    let far = Candidate {
        key: Key::Monster([0x211, 55]),
        network: Some([0x211, 55]),
        position: [381, 60, 0],
        ..enemy
    };
    let scene: Arc<[_]> = Arc::from([me, friend, enemy, far]);
    let cast = |local| -> Result<PlayerCharacter> {
        let mut p = PlayerCharacter::load_job(&pvf, 3, [180., 60., 0.], 4, 0, 60, 0)?;
        p.install_skills(&pvf, &[[28, 1]])?;
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = local;
        p.objects.install_scene(owner, !local, scene.clone());
        for arguments in [vec![0, 0, 28, 1000, 500, 2, 4, 4], vec![1]] {
            p.receive_state(&StateRequest {
                state: CharacterState::Casting,
                arguments,
                priority: 1,
                sent: true,
            })?;
        }
        Ok(p)
    };
    let mut host = cast(true)?;
    let mut remote = cast(false)?;
    let msg = host
        .runtime
        .common_skills
        .area_packet
        .take()
        .unwrap()
        .message()?;
    let packet = SkillTargetPacket::decode_body(&msg.body)?;
    assert_eq!(packet.targets, vec![mob.identity()]);
    let mut bad = packet.clone();
    bad.targets.push(ally);
    assert!(!remote.receive_skill_targets(bad)?);
    assert!(remote.receive_skill_targets(packet.clone())?);
    assert!(!remote.receive_skill_targets(packet)?);
    battle.deliver_area_changes(std::iter::once(&mut host))?;
    assert!(battle.monsters[0].has_dispellable());
    assert_eq!(
        host.runtime
            .common_skills
            .changes()
            .filter(|v| v.kind <= 1 && v.value == 11.)
            .count(),
        2
    );
    // 第二次命中仍能驱散另一份。第三次无物可驱散，不应刷新或替换前两次奖励。
    for now in [500, 1000] {
        host.runtime.resources.now_ms = now;
        for (state, arguments) in [
            (CharacterState::Standing, vec![]),
            (CharacterState::Casting, vec![0, 0, 28, 1000, 500, 2, 4, 4]),
            (CharacterState::Casting, vec![1]),
        ] {
            host.receive_state(&StateRequest { state, arguments, priority: 1, sent: true })?;
        }
        let msg = host.runtime.common_skills.area_packet.take().unwrap().message()?;
        assert_eq!(SkillTargetPacket::decode_body(&msg.body)?.targets, vec![battle.monsters[0].identity()]);
        battle.deliver_area_changes(std::iter::once(&mut host))?;
    }
    assert!(!battle.monsters[0].has_dispellable());
    host.disenchant()?;
    for (now, rows) in [(1000, 4), (20000, 2), (20500, 0)] {
        let registered = host.runtime.status_changes(now)
            .filter(|(v, _, skill)| *skill == Some(28) && v.kind <= 1 && v.value == 11.)
            .count();
        assert_eq!(registered, rows);
    }
    Ok(())
}
