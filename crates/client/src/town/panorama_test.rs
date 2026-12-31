impl MapScene {
    /// 只替换测试场景的上沿生成方式，不重新初始化粒子与地图物件。
    pub(crate) fn audit_without_upper(&self, assets: &mut Assets, scene: &mut Scene) -> Result<()> {
        let original = self.terrain_data(assets, self.can_expand(), false)?;
        self.install_terrain_data(scene, original.as_ref());
        Ok(())
    }

    /// 对照试验沿用宽屏的投影与底图，只移除画面两侧的补列、门外减光。
    pub(super) fn install_reference_backing(&self, scene: &mut Scene) {
        if self.mobile_wide && let Some(data) = &self.mobile_town.terrain {
            let backdrop_x = data
                .backdrop
                .iter()
                .map(|(layer, _)| self.screen_position([0; 3], *layer)[0]).collect();
            scene.terrain = Some(View {
                data: Terrain {
                    backing: data.backing.clone(),
                    lower: data.lower.clone(),
                    backdrop: data.backdrop.clone(),
                    ..Default::default()
                },
                origin: [-self.mobile_camera_x() - mobile::inset(), -self.camera[1]],
                span: self.tiles.len() as i32 * TILE_WIDTH,
                backdrop_x,
            });
        }
    }
}
