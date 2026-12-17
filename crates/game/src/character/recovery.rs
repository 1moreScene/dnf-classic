//! 47F700 分派恢复结果。HP、MP 经公共恢复时钟，指定异常经控制端请求，全部异常直接结束。
use super::{
    active_status::ActiveStatus, equipment_effects::EquipmentEffects, runtime::CharacterRuntime,
};
use crate::{
    jobs::player::{FollowingEffect, PlayerCharacter},
    particle_scene::{GraphicSource, ParticleScene},
    passive_object::EffectClip,
};
use anyhow::Result;
use dnf_pvf::{
    Archive,
    equipment::{RecoveryItem, StatusRecovery},
};

/// 5AE965、5AF8F0 的动画时钟与恢复总时长独立，跳帧越过第四帧也只播放一次。
pub struct RecoveryVisual {
    pub effect: FollowingEffect,
    hp: bool,
    played: bool,
}

impl RecoveryVisual {
    /// 5AEB64、5AFEAA 挂接普通恢复动画，锚点分别使用身高比例和固定高度。
    fn start(pvf: &Archive, player: &mut PlayerCharacter, hp: bool, now: i32) -> Result<()> {
        let (path, height) = if hp {
            (
                "common/commoneffect/animation/heal.ani",
                (player.runtime.height as f32 * 0.6) as i32,
            )
        } else {
            ("common/commoneffect/animation/mpup.ani", 60)
        };
        let clip = EffectClip::load(pvf, path)?;
        player.effects.recovery.push(Self {
            effect: FollowingEffect {
                variation: [0; 2],
                path: path.into(),
                animation: clip.start(now)?,
                mirrored: false,
                offset: [0, 0, height],
            },
            hp,
            played: false,
        });
        Ok(())
    }

    /// 5AF1BF、5AFCAC 以动画帧号为准。HP 的单批粒子在该帧的实际位置发出。
    pub(crate) fn advance(
        &mut self,
        pvf: &Archive,
        runtime: &mut CharacterRuntime,
        particles: &mut ParticleScene,
    ) -> Result<()> {
        let now = runtime.resources.now_ms;
        let clock = &mut self.effect.animation;
        clock.advance(now)?;
        if !self.played && clock.frame.is_some_and(|index| index >= 4) {
            self.played = true;
            if self.hp {
                let mut position = runtime.position();
                position[2] += 60;
                let source =
                    GraphicSource::load(pvf, "common/commoneffect/particle/healparticle.ptl")?;
                particles.emit_at_position(&source, position, true, now);
            }
            runtime.resources.play(if self.hp {
                "HP_RECOVERED"
            } else {
                "MP_RECOVERED"
            });
        }
        Ok(())
    }
}

/// 47EDBD、47F4D5 取活动槽的最高等级，指定状态的 -1 跳过等级比较。
pub fn cure(
    player: &mut PlayerCharacter,
    rule: StatusRecovery,
    pvf: &Archive,
    now: i32,
) -> Result<()> {
    let r = &mut player.runtime;
    if let Some(index) = rule.status {
        let kind = ActiveStatus::from_id(index as i32)?;
        if !r.controlling
            || r.hp.dead
            || (rule.level != -1 && r.resources.statuses.get(kind).level(None) > rule.level)
        {
            return Ok(());
        }
        // 5BADAE 仅在状态仍存在时发出等级零请求，粒子本身不依赖状态存在。
        if r.has_active_status(kind) {
            r.remove_active_status(kind, true)?;
        }
        let [x, y, z] = r.position();
        let source =
            GraphicSource::load(pvf, "common/commoneffect/particle/removeactivestatus.ptl")?;
        player
            .particles
            .emit_at_position(&source, [x, y + 30, z + 90], true, now);
    } else {
        for kind in ActiveStatus::ALL {
            // 8D128B 的 all 是 19；47ED72 只在 18（any）时跳过加速和祝福。
            if r.has_active_status(kind) && r.resources.statuses.get(kind).level(None) <= rule.level
            {
                r.remove_active_status(kind, false)?;
            }
        }
    }
    Ok(())
}

impl EquipmentEffects {
    /// 47E1CD、47E2CD 在写入单精度之前执行 C5C294，区别于装备的 [restore]。
    pub fn restore_item(
        &mut self,
        hp: bool,
        amount: dnf_pvf::equipment::RecoveryAmount,
        now: i32,
        player: &PlayerCharacter,
    ) -> Result<()> {
        let total = if amount.percent {
            let maximum = if hp {
                player.runtime.attributes.integer("[hp max]")?
            } else {
                player.skill_environment.maximum_mp
            };
            crate::numeric::truncate_i32(
                f64::from(amount.value) * f64::from(0.01_f32) * f64::from(maximum),
            )
        } else {
            amount.value
        };
        self.restore(
            if hp { "hp" } else { "mp" },
            "+",
            total,
            amount.duration_ms,
            now,
            player,
        )
    }

    /// 5956A0 的派生恢复类先调用通用 47F700，再按自身的构造参数追加独立的恢复实例。
    pub(crate) fn restore_stackable(
        &mut self,
        id: u32,
        now: i32,
        player: &PlayerCharacter,
    ) -> Result<()> {
        match id {
            // D366E4 + C0 → 592C10。这里直接乘 D20138，不能用 STK 的百分数换算代替。
            8 => {
                let hp = player.runtime.attributes.integer("[hp max]")?;
                let mp = player.skill_environment.maximum_mp;
                for (stat, maximum) in [("hp", hp), ("mp", mp)] {
                    let total = crate::numeric::truncate_i32(f64::from(maximum) * f64::from(0.3_f32));
                    self.restore(stat, "+", total, 1000, now, player)?;
                }
            }
            // 595A58 → 592DD0。类别一取 MP，592F42 使用 D15FF4 的单精度 0.01。
            1085 => self.restore_item(
                false,
                dnf_pvf::equipment::RecoveryAmount { percent: true, value: 30, duration_ms: 100 },
                now,
                player,
            )?,
            _ => {}
        }
        Ok(())
    }

    /// 636440、6364F0 和 47F8CE 共用普通恢复表现，数值仅由受体控制端提交。
    pub fn recover(
        &mut self,
        player: &mut PlayerCharacter,
        hp: bool,
        amount: dnf_pvf::equipment::RecoveryAmount,
        pvf: &Archive,
        now: i32,
    ) -> Result<()> {
        if player.runtime.controlling {
            self.restore_item(hp, amount, now, player)?;
        }
        if amount.value > 0 {
            RecoveryVisual::start(pvf, player, hp, now)?;
        }
        Ok(())
    }

    /// 47F8CE 依次安装 HP、MP 及异常解除。远端只回放动画，数值由 0C、0D 同步。
    pub fn use_recovery(
        &mut self,
        player: &mut PlayerCharacter,
        item: RecoveryItem,
        pvf: &Archive,
        now: i32,
    ) -> Result<()> {
        for (hp, amount) in [(true, item.hp), (false, item.mp)] {
            let Some(amount) = amount else { continue };
            self.recover(player, hp, amount, pvf, now)?;
        }
        if let Some(rule) = item.cure {
            cure(player, rule, pvf, now)?;
            // 47EF23..47EF46 只清理使用者本人的控制限制。
            if rule.status.is_none() && player.runtime.controlling {
                player.end_limit_control();
            }
        }
        Ok(())
    }
}
