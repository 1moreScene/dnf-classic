use super::*;

/// 验证角色、怪物、缺位和额外位，避免把全包含判断写成交集非空。
#[test]
fn object_type_masks() {
    let monster = ObjectFlags(0x211);
    assert!(ObjectFlags::CHARACTER.isObjectType(ObjectFlags::ACTIVE));
    assert!(monster.isObjectType(ObjectFlags::ACTIVE));
    assert!(!monster.isObjectType(ObjectFlags::CHARACTER));
    assert!(!ObjectFlags(0x110).isObjectType(ObjectFlags::ACTIVE));
    assert!(ObjectFlags(u32::MAX).isObjectType(ObjectFlags::CHARACTER));
    assert!(ObjectFlags(0).isObjectType(ObjectFlags(0)));
}

/// 对照原 422DC0、4A9920 的全部通知字节，另查精英分档和仅限 MOB 的入口。
#[test]
fn monster_type_predicates() {
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../docs/resources/evidence/monster-overhead.json"
    ))
    .unwrap();
    for kind in 0..=u8::MAX {
        let in_group = |key: &str| {
            data["types"][key]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == &kind)
        };
        assert_eq!(is_boss(kind), in_group("boss"));
        assert_eq!(is_champion(kind), in_group("champion"));
        assert_eq!(is_common_champion(kind), matches!(kind, 1 | 6));
        assert_eq!(is_super_champion(kind), matches!(kind, 2 | 7));
        assert_eq!(is_mob_champion(kind), matches!(kind, 1 | 2));
    }
}

/// 43E3D0 默认查询区分真实攻击者与拥有角色的被动对象，冰墙仅过滤非活动来源。
#[test]
fn actual_attacker_and_ice_wall() {
    use crate::combat::defense_response::DefenseResponse;
    let normal = DefenseResponse { kind: 0, damage_percent: 100 };
    for source in [ObjectFlags::CHARACTER, ObjectFlags::MONSTER] {
        assert!(source.isMeleeAttack());
        assert_eq!(normal.with_ice_wall(true, source.isMeleeAttack()).damage_percent, 100);
    }
    let projectile = ObjectFlags(0x21);
    assert!(!projectile.isMeleeAttack());
    assert_eq!(normal.with_ice_wall(false, projectile.isMeleeAttack()).damage_percent, 100);
    let blocked = normal.with_ice_wall(true, projectile.isMeleeAttack());
    assert_eq!((blocked.kind, blocked.damage_percent), (2, 0));
    let immune = DefenseResponse { kind: 3, damage_percent: 0 };
    assert_eq!(immune.with_ice_wall(true, projectile.isMeleeAttack()).kind, 3);
}
