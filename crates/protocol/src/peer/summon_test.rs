use super::*;
/// 7AC61F 在目标标志为零时绝不读取后面的两个字。
#[test]
fn mob_etc_command() -> Result<()> {
    for focus in [None, Some([0x111, 8])] {
        let p = SummonCommandPacket {
            target: [0x211, 123],
            controller: 7,
            command: SummonCommand::Etc {
                command: -1,
                duration: 5000,
                focus,
            },
        };
        let mut b = p.message().body;
        assert_eq!(&b[..8], &[17, 2, 123, 0, 7, 0, 3, 0]);
        assert_eq!(b.len(), if focus.is_none() { 17 } else { 21 });
        assert_eq!(SummonCommandPacket::decode(&b)?, p);
        for i in 0..b.len() {
            assert!(SummonCommandPacket::decode(&b[..i]).is_err());
        }
        b[16] = 2;
        assert!(SummonCommandPacket::decode(&b).is_err());
    }
    Ok(())
}
