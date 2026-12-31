/// 核对通知 28 的难度编号顺序，非法值不能当作普通难度。
#[test]
fn localized_dungeon_titles() {
    for (level, label) in ["普通", "冒险", "勇者", "王者"].iter().enumerate() {
        assert_eq!(
            dungeon_title("洛兰", level as u8).unwrap(),
            format!("洛兰 - {label}")
        );
    }
    assert!(dungeon_title("洛兰", 4).is_err());
}

impl DungeonScene {
    /// 记录装置通知及取样时刻实际生效的武器附魔。
    fn append_fixture_snapshot(&self, snapshot: &mut serde_json::Value, r: &dnf_game::character::runtime::CharacterRuntime) {
        snapshot["device_events"] = serde_json::json!(self.device_events);
        snapshot["weapon_colors"] = serde_json::json!(r.resources.enchantments.iter()
            .filter_map(|e| e.color(r.resources.now_ms)).collect::<Vec<_>>());
    }
}
