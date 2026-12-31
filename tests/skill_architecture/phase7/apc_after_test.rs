/// 新入口还区分拒绝和未认领，不能将已拒绝的 104、105、106 继续发给其他职业。
fn route_apc(peer: &mut Battle, sender: u16, body: &[u8], claimed: bool) -> Result<bool> {
    let effect = dnf_protocol::peer::ReadSkillEffect::read_skill_effect(body)?;
    let reply = peer.receive_apc_object_effect(sender, effect, 0)?;
    assert_eq!(reply, claimed.then_some(false));
    Ok(reply == Some(true))
}
