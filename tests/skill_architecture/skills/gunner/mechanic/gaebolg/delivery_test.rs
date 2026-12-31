use super::*;
/// 假参数和重复请求不破坏开关。观察席提前或延迟交付同一份真实对象通知仍只创建一次。
#[test]
fn gaebolg_delivery() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let cases: Vec<Case> = serde_json::from_str(include_str!("input.json"))?;
    let c = cases
        .iter()
        .find(|c| c.stage == Stage::Action && c.events.is_empty())
        .unwrap();
    let pos = [450, 300, 0];
    let mut p = c.player(&a, pos, false)?;
    let mut out = vec![];
    let mut keys = BindingInputContext::default();
    for t in (0..=1200).step_by(c.step) {
        tick(c, &mut p, t, &mut keys, None, &mut out)?;
        p.objects.publish_creations(CONTROL_SEAT, &mut out)?;
    }
    let msg = out
        .iter()
        .find(|m| m.opcode == CREATE_PASSIVE_OBJECT)
        .context("缺少 15h")?;
    let packet = StationaryObjectPacket::<5>::decode_body(&msg.body)?;
    let punch = CharacterState::for_job(GunnerState::GaebolgPunch);
    for t in [40, 1200] {
        let mut observer = c.player(&a, pos, true)?;
        ensure!(!observer.receive_skill_object(packet.clone(), CONTROL_SEAT, t)?);
        observer.receive_state(&request(punch, vec![]))?;
        observer.update(t, &Default::default(), None)?;
        let before = snapshot(c, &mut observer, t);
        for args in [vec![], vec![1]] {
            ensure!(observer.receive_state(&request(punch, args)).is_err());
        }
        ensure!(before == snapshot(c, &mut observer, t));
        let mut bad = packet.clone();
        bad.owner = None;
        ensure!(!observer.receive_skill_object(bad, CONTROL_SEAT, t)?);
        ensure!(!observer.receive_skill_object(packet.clone(), CONTROL_SEAT + 1, t)?);
        ensure!(observer.receive_skill_object(packet.clone(), CONTROL_SEAT, t)?);
        ensure!(!observer.receive_skill_object(packet.clone(), CONTROL_SEAT, t)?);
        observer.receive_state(&request(CharacterState::Standing, vec![]))?;
        ensure!(observer.objects.instances.len() == 1);
        ensure!(!observer.receive_skill_object(packet.clone(), CONTROL_SEAT, t)?);
    }
    Ok(())
}
