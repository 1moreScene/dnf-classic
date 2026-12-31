use super::*;
use crate::player::CharacterStats;

/// 四抗逐栏封顶，跨负数时保留有效增量。新石必须四栏全部可用才生效。
#[test]
fn stone_resistance_bounds() -> Result<()> {
    let mut stats = CharacterStats::new(vec![0; 83])?;
    stats.raw[16..18].copy_from_slice(&i16::MIN.to_le_bytes());
    stats.raw[18..20].copy_from_slice(&(i16::MAX - 1).to_le_bytes());
    let before = stats.clone();
    let effect = IncreaseEffect::AllResistance;
    assert!(effect.add_to_stats(&mut stats, 2).is_err());
    assert_eq!(stats, before);
    effect.add_to_stats(&mut stats, 1)?;
    assert_eq!(stats.i16(18)?, i16::MAX);
    assert!(!effect.restore_stones(&mut stats, 32768)?);
    assert_eq!(stats.i16(16)?, 1);
    for offset in [18, 20, 22] {
        assert_eq!(stats.i16(offset)?, i16::MAX);
    }
    Ok(())
}

/// 从数据库恢复的合计值可能比单件增量宽，不能提前缩窄或溢出回绕。
#[test]
fn stone_scalar_bounds() -> Result<()> {
    use IncreaseEffect::*;
    let mut stats = CharacterStats::new(vec![0; 83])?;
    for (effect, offset, limit) in [
        (MaxHp, 0, u32::MAX),
        (MaxMp, 4, u32::MAX),
        (MoveSpeed, 0x42, u32::from(u16::MAX)),
    ] {
        assert!(!effect.restore_stones(&mut stats, u64::MAX)?);
        assert_eq!(stats.u32(offset)?, limit);
        assert!(effect.add_to_stats(&mut stats, 1).is_err());
    }
    for (effect, offset) in [(Strength, 8), (Vitality, 10), (Intelligence, 12), (Spirit, 14)] {
        assert!(!effect.restore_stones(&mut stats, u64::MAX)?);
        assert_eq!(stats.i16(offset)?, i16::MAX);
        assert!(effect.add_to_stats(&mut stats, 1).is_err());
    }
    Ok(())
}
