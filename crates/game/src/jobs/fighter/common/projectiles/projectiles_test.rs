impl Projectiles {
    /// 6D9650 普通念气波的蓄力比例为零。字节流由 64E5F0 读取，伤害百分比走创建参数。
    pub(in crate::jobs) fn energy_packet(
        &self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        position: [i32; 3],
        right: bool,
    ) -> Result<(Arc<ParticleDocument>, PassiveObjectPacket<ParticleMovement>)> {
        self.charged_packet(r, modifier, position, right, 0)
    }
}
