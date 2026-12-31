//! 694BD0、6948F0、6949D0。命中与落地共用 +87C 的一次性破碎粒子。
use super::*;

const DESTROY: &str = "passiveobject/character/mage/particle/frostspinobjectdestroy.ptl";

impl PassiveObject {
    /// 694C1D 从同一 BYTE 选择主体和附层，仅槽 4、5 的冰块保留发射资格。
    pub(super) fn install_frost_spin(
        &mut self,
        state: &mut Device,
        def: &DeviceDefinition,
        variant: u8,
        now: i32,
    ) -> Result<()> {
        ensure!(variant <= 2, "invalid FrostSpin variant");
        let first = usize::from(variant) * 2;
        self.machine_motion(def, Some(first), &[(first + 1, 1)], now)?;
        state.grade = i32::from(variant);
        self.attack_enabled = true;
        Ok(())
    }

    /// 694986 与 694A85 都在 520160 后清空同一指针。双方以本实例坐标发射，不跟随或发包。
    pub(in crate::passive_object) fn frost_spin_impact(&mut self, landed: bool) {
        let Some(d) = self.mage_device.as_mut() else {
            return;
        };
        if d.grade != 2 || d.signalled {
            return;
        }
        d.signalled = true;
        let mut at = self.position();
        if landed {
            at[2] += 30;
        }
        self.outputs.push((
            self.id,
            at,
            self.motion.right,
            Command::ParticleAt(DESTROY.into()),
        ));
    }
}

#[cfg(test)]
include!("frost_spin_test.rs");
