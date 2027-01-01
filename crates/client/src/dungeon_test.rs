/// 无选档副本只显示名称。核对可选副本的四档顺序，非法值不能当作普通难度。
#[test]
fn localized_dungeon_titles() {
    assert_eq!(dungeon_title("死亡之塔", None).unwrap(), "死亡之塔");
    for (level, label) in ["普通", "冒险", "勇者", "王者"].iter().enumerate() {
        assert_eq!(
            dungeon_title("洛兰", Some(level as u8)).unwrap(),
            format!("洛兰 - {label}")
        );
    }
    assert!(dungeon_title("洛兰", Some(4)).is_err());
}

impl DungeonScene {
    /// 记录装置通知及取样时刻实际生效的武器附魔。
    fn append_fixture_snapshot(&self, snapshot: &mut serde_json::Value, r: &dnf_game::character::runtime::CharacterRuntime) {
        snapshot["device_events"] = serde_json::json!(self.device_events);
        snapshot["weapon_colors"] = serde_json::json!(r.resources.enchantments.iter()
            .filter_map(|e| e.color(r.resources.now_ms)).collect::<Vec<_>>());
    }
}
