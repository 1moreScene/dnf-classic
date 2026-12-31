impl Apc {
    /// 94524C..945324 以网络号建立实际角色，沿用地图 APC 的 AI、职业动作、装备和血蓝。
    pub(super) fn from_summon(
        pvf: &Archive, catalog: &Catalog, rules: &EquipmentRules, room: &Room,
        path: &str, packet: dnf_protocol::peer::SummonActorPacket, now: i32,
    ) -> Result<Self> {
        Self::from_summon_in_mode(pvf, catalog, rules, room, path, packet, now, room.skill_mode())
    }
}
