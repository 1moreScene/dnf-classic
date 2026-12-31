/// 封存版 APC 的装置入口只返回是否接受。
fn route_apc(peer: &mut Battle, sender: u16, body: &[u8], _: bool) -> Result<bool> {
    let (header, _) = SkillEffectPacket::decode_data(body)?;
    peer.receive_apc_device_effect(sender, header.identity, body)
}
