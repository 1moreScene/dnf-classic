//! 610710 → 5F3950，5F39C0 的 Ex-S 子弹仅主体判交，ETC 0 挂在第一层。
use super::*;
impl PassiveObject {
    /// 5F3A24、5F3A57 同时设置子弹和附层旋转，不修改 OBJ 声明的贯穿力。
    pub(crate) fn configure_viper(&mut self, bonus: i32, angle: f32, now: i32) -> Result<()> {
        let factory::Class::CNExsViperBullet(glow) = &self.definition.class else {
            anyhow::bail!("invalid Ex-S factory")
        };
        self.attack
            .as_mut()
            .context("missing Ex-S ATK")?
            .damage_bonus = bonus;
        self.animation
            .as_mut()
            .context("missing Ex-S ANI")?
            .rotation = angle;
        self.attached.push(glow.start(now, angle)?);
        Ok(())
    }
}
