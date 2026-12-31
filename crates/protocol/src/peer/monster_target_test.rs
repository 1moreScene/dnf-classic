use super::*;

/// 对照原 500840 实际四次写入的 64 组案例；控制及空目标门由 Game 生产者另验。
#[test]
fn noirpera_targeting_original_packet() -> Result<()> {
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"), "/../../docs/pvf-script/evidence/monster-targeting.json"))?)?;
    for row in data["original_target_sends"].as_array().unwrap() {
        if row["words"].as_array().unwrap().is_empty() {continue;}
        let pair = |name: &str| [row[name][0].as_u64().unwrap() as u16, row[name][1].as_u64().unwrap() as u16];
        let packet = MonsterTargetPacket {identity: pair("identity"), target: pair("target")};
        let message = packet.message();
        assert_eq!((message.kind, message.opcode), (2, 0x20));
        assert_eq!(message.body.iter().map(|v|format!("{v:02x}")).collect::<String>(), row["body"].as_str().unwrap());
        assert_eq!(MonsterTargetPacket::decode_body(&message.body)?, packet);
    }
    for length in (0..=10).filter(|&n|n != 8) {
        assert!(MonsterTargetPacket::decode_body(&vec![0; length]).is_err());
    }
    Ok(())
}
