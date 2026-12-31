impl DungeonScene {
    /// 离屏测试只替换召唤入口，使用实际 16 工厂和场内地刺坐标，控制、碰撞、回放都走正式路径。
    pub(crate) fn fixture_pvp_summon(
        &mut self,
        pvf: &dnf_pvf::Archive,
        a: &mut ActiveCharacter,
    ) -> Result<()> {
        use dnf_protocol::{nudp::PeerMessage, peer::SummonPacket};
        let r = &a.player.runtime;
        let id = r.network_identity.context("missing player")?;
        let now = r.resources.now_ms;
        let bytes: Vec<u8> = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/resources/evidence/summon.json"
        )))?;
        let mut p = SummonPacket::decode_body(&PeerMessage::decode(&bytes)?.body)?;
        p.team = r.pvp_group.context("missing PVP group")?;
        p.source = id;
        let row = &mut p.monsters[0];
        row.index = 1000;
        row.level = 50;
        row.identity[1] = u16::MAX;
        row.action = 0;
        row.data.clear();
        let [x, y, _] = r.position();
        let pos = self
            .world
            .traps
            .as_ref()
            .context("missing map objects")?
            .world
            .instances
            .iter()
            .filter(|o| o.definition.index == 1014)
            .map(|o| o.position())
            .min_by_key(|[a, b, _]| (x - a).pow(2) + (y - b).pow(2))
            .context("missing floor needle")?;
        row.position = pos.map(|v| v as i16);
        self.combat
            .battle
            .summon(pvf, self.world.collision_map(), &mut a.player, p, now)?;
        Ok(())
    }
}
