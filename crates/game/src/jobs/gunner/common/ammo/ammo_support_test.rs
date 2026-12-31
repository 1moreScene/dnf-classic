impl BulletBuff {
    /// 旧的银弹单元回放以施放者的技能表装弹，与状态十使用相同入口。
    fn read(r: &CharacterRuntime, env: &mut PlayerSkillEnvironment) -> Self {
        Self::from_skill(r, env, SILVER)
    }
}
