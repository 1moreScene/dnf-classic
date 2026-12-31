/// 原测试的观察席直接调用装置接收器，记录每个结果与传入字节。
pub(super) fn deliver(p: &mut PlayerCharacter, body: &[u8], seat: u8, now: i32) -> Result<bool> {
    let accepted = p.receive_device_effect(body)?;
    println!("P7 device_notice {seat} {now} {body:?} {accepted}");
    Ok(accepted)
}
