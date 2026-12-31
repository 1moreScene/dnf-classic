//! 相同技能号对应两份职业表。早到、异主和重复通知不能消耗投掷资格。
use super::*;

/// 从控制者实发的 1A 解码，核对观察席没有本地投掷、扣费或重复收包。
#[test]
fn c4_effect_delivery() -> Result<()> {
    let (a, _) = super::super::antberr_archive();
    for src in [
        include_str!("input.json"),
        include_str!("../../../at_gunner/at_spitfire/c4/input.json"),
    ] {
        let cases: Vec<Case> = serde_json::from_str(src)?;
        let c = cases
            .iter()
            .find(|c| c.stage == Stage::Action && c.events.is_empty())
            .unwrap();
        let pos = [300, 300, 0];
        let mut host = c.player(a, pos, false)?;
        let mut out = vec![];
        let mut keys = BindingInputContext::default();
        for t in (0..=600).step_by(c.step) {
            tick(c, &mut host, t, &mut keys, None, &mut out)?;
        }
        let msg = out
            .iter()
            .find(|m| m.opcode == CHANGE_SKILL_EFFECT)
            .context("缺少投掷通知")?;
        let packet = SkillEffectPacket::<0>::decode_body(&msg.body)?;
        let mut peer = c.player(a, pos, true)?;
        let mp = peer.usage.mp.value;
        ensure!(!peer.receive_c4_effect(packet.clone())?);
        peer.receive_state(&request(
            CharacterState::for_job(GunnerState::C4Remote),
            vec![1],
        ))?;
        peer.update(400, &Default::default(), None)?;
        let mut wrong = packet.clone();
        wrong.identity[1] += 1;
        ensure!(!peer.receive_c4_effect(wrong)?);
        ensure!(peer.receive_c4_effect(packet.clone())?);
        ensure!(!peer.receive_c4_effect(packet.clone())?);
        ensure!(
            peer.usage.mp.value == mp && peer.skill_environment.inventory.take_request().is_none()
        );
        peer.leave_room_objects(420)?;
        ensure!(!peer.receive_c4_effect(packet)?);
    }
    Ok(())
}
