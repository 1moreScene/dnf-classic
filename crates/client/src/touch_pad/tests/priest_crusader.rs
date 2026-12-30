//! 个人祝福经手机技能环和摇杆、状态通知选择实际席位。
use super::at_spitfire_support::Support;
use super::*;
use anyhow::Context;
use dnf_game::jobs::player::PlayerCharacter;
use dnf_protocol::peer::SetStatePacket;

/// 分别以五种武器起手，确认四个方向、距离边界、摇杆取消与同一席位重新进入。
#[test]
fn priest_crusader_touch() -> Result<()> {
    let a = dnf_pvf::Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    for (weapon, id) in [19, 20, 21, 22, 23].into_iter().enumerate() {
        let slot = weapon % 4;
        let mut p = PlayerCharacter::load_job(&a, 4, [300., 300., 0.], weapon, 0, 60, 1)?;
        let owner = [0x111, 11];
        let target = [0x111, 12];
        p.runtime.network_identity = Some(owner);
        p.runtime.controlling = true;
        p.runtime.physics.locally_controlled = true;
        p.install_skills(&a, &[[id as u8, 1]])?;
        p.skill_environment
            .inventory
            .observe(&dnf_protocol::inventory::Item {
                slot: 73,
                id: 3037,
                additional: 20,
                ..Default::default()
            });
        p.update(0, &Default::default(), None)?;
        let radius = p.runtime.skills.skills[&id].static_data(0, None) / 2;
        let mut members = [
            (owner, [300, 300, 0], 4),
            ([0x111, 13], [300, 300, 0], 2),
            ([0x111, 14], [300, 300, 0], 5),
            (target, [300 + radius, 300, 0], 0),
        ];
        members.swap(slot, 3);
        p.set_party_members(members);
        let mut pad = Support::default();
        pad.start(&mut p, id);
        let mut out = vec![];
        let mut now = 0;
        while p.runtime.personal_cast().is_none() && now < 3000 {
            now += 10;
            pad.frame(&mut p, now, &mut out)?;
        }
        let info = p
            .runtime
            .personal_cast()
            .with_context(|| format!("missing selection {id}"))?;
        assert_eq!(info.targets[[2, 1, 3, 0][slot]], Some((target, radius)));
        let delta = [[0, -60], [60, 0], [0, 60], [-60, 0]][slot];
        pad.direction(Moved, delta);
        pad.frame(&mut p, now + 10, &mut out)?;
        assert!(p.runtime.personal_cast().is_some());
        pad.direction(Cancelled, [0; 2]);
        pad.frame(&mut p, now + 20, &mut out)?;
        members[slot].1[0] -= 1;
        p.set_party_members(members);
        pad.direction(Moved, delta);
        pad.frame(&mut p, now + 30, &mut out)?;
        pad.direction(Ended, [0; 2]);
        assert!(p.runtime.personal_cast().is_none());
        let actions = out
            .iter()
            .filter(|m| m.opcode == 5)
            .map(|m| SetStatePacket::decode_body(&m.body))
            .collect::<Result<Vec<_>>>()?;
        assert_eq!(
            actions
                .iter()
                .filter(|s| s.arguments == [1, i32::from(target[1])])
                .count(),
            1,
            "{id} {actions:?}"
        );
    }
    Ok(())
}
