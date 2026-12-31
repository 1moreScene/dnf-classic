impl MapScene {
    /// 仅用于离屏诊断保留地图，不在正式客户端启用探测性的补列。
    pub(crate) fn audit_edges(
        &mut self,
        assets: &mut crate::assets::Assets,
        reflect: bool,
    ) -> anyhow::Result<()> {
        self.mobile_wide = true;
        self.mobile_town.reflect = reflect;
        self.extend_static_rows(assets, false)
    }
}
