impl ActorView {
    /// 离屏绘制单个角色时没有地图排序循环，仍复用相同的显示粒子消费者。
    pub fn draw(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        world: &MapScene,
        actor: &PlayerCharacter,
        local: bool,
    ) -> Result<()> {
        self.draw_in_map(scene, assets, world, actor, local)?;
        for (index, p) in actor.particles.particles.iter().enumerate() {
            world.draw_particle(
                scene,
                assets,
                format!("action-test-particle-{}-{index}", self.character.slot),
                p,
                p.layer()?,
            )?;
        }
        Ok(())
    }
}
