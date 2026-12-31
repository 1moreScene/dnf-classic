/// 同一输入增加生产身份和形态分派，形态错误的包按正式解包器的拒绝结果记录。
pub(super) fn deliver(p: &mut PlayerCharacter, body: &[u8], seat: u8, now: i32) -> Result<bool> {
    let accepted =
        if let Ok((packet, data)) = dnf_protocol::peer::SkillEffectPacket::decode_data(body) {
            p.receive_object_effect(body, packet, data, seat, now, false)? == Some(true)
        } else {
            false
        };
    println!("P7 device_notice {seat} {now} {body:?} {accepted}");
    Ok(accepted)
}
