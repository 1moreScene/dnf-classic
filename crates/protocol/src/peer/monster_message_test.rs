use super::*;
/// 不同宽度、负坐标和残包均按原正文验证，避免把 DWORD 目标标识截成 WORD。
#[test]
fn monster_message_words() -> Result<()> {
    for (command, arguments) in [
        (2, vec![2, 50, 5000, 0x211, 11, 0x211, 12]),
        (0x0b, vec![0x211, 0xffff]),
        (0x0d, vec![0x211, 0xffff, 0x111, 0xfffe]),
        (0x11, vec![-123, 456]),
        (0x0f, vec![0x111, 22]),
        (0x0f, vec![]),
        (0x14, vec![0xfffe, 0x111]),
        (0x10, vec![]),
        (0x12, vec![]),
        (0x13, vec![]),
        (0x0e, vec![]),
        (0x0e, vec![0x8123]),
        (0x0e, vec![0x111, 0xFFFF]),
        (0x0e, vec![0x211, 0xFFFF, 0x21, 0xFEFE]),
    ] {
        let p = MonsterMessagePacket {
            object: [0x211, 1],
            controller: 11,
            command,
            arguments,
        };
        let message = p.message()?;
        assert_eq!(MonsterMessagePacket::decode_body(&message.body)?, p);
        assert!(
            MonsterMessagePacket::decode_body(&message.body[..message.body.len() - 1]).is_err()
        );
    }
    for arguments in [vec![0, 0, 0, -1], vec![0, 0, 0, 65536], vec![0; 3]] {
        assert!(
            MonsterMessagePacket {
                object: [0x211, 1],
                controller: 11,
                command: 0x0e,
                arguments
            }
            .message()
            .is_err()
        );
    }
    Ok(())
}
