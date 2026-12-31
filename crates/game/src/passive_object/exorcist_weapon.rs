//! 615BC3…615CE0 五个原生物件。同一个 15h 初始化入口与实例时钟供玩家、伙伴和观察席共用。
use crate::global::animation::IsEnd;
use crate::global::attack::SetCurrentAttackBonusRate;
use super::*;
use crate::interval_timer::IntervalTimer;

/// 5EC100 对同一个冲击波的七张附层分别调用 +104，主体和前五张附层另经 4BA080 水平翻转。
pub(super) fn repeated_layers(
    a: &Archive,
    owner: &str,
    d: &PassiveObjectDocument,
) -> Result<Vec<AttachedClip>> {
    ensure!(d.motions.len() == 7, "invalid CNRepeatedSmashSub layers");
    d.motions
        .iter()
        .zip([0, 1, 2, 0, 1, -3, -2])
        .map(|(name, layer)| AttachedClip::load(a, owner, name, 0, layer))
        .collect()
}

/// 6B28D0、6B29B0 的投掷物独立于角色状态，切换动作和跨帧仍保留物件自己的截止时间。
pub(super) struct Throw {
    flight: i32,
    stay: i32,
    timer: IntervalTimer,
    stationary: Option<AttackInfo>,
    disappear: Arc<EffectClip>,
    end_x: f32,
    equipment: Option<(u32, u8, u8, usize)>,
}

impl PassiveObject {
    /// 5F8300 和 5FA800 分别按两种 ANI 的原半径调用 ADDAC0，命中框和显示读取同一实例倍率。
    pub(crate) fn priest_wave(&mut self, radius: i32, now: i32) -> Result<()> {
        use factory::Class::*;
        let original = match self.definition.class {
            CNRepeatedSmashSub(_) => 340.,
            CNChargeWeaponSub | CNAntiairUpperQuake => 298.,
            _ => anyhow::bail!("invalid priest shockwave"),
        };
        let scale = radius as f32 * (1. / original);
        self.scale_motion(scale)?;
        if let CNRepeatedSmashSub(clips) = &self.definition.class {
            self.animation
                .as_mut()
                .context("missing CNRepeatedSmashSub animation")?
                .set_flip_type(1);
            for (i, clip) in clips.iter().enumerate() {
                let mut layer = clip.start(now, 0.)?;
                if i < 5 {
                    layer.clock.set_flip_type(1);
                }
                if i >= 3 {
                    layer.ground = true;
                }
                if matches!(i, 3 | 4) {
                    layer.offset[1] = 5;
                }
                layer.scale = scale;
                self.attached.push(layer);
            }
        }
        Ok(())
    }

    /// 6B2A80…6B2BED 先取飞行、停留、再次命中期限，再按装备子类缩放主体和消失动作。
    pub(crate) fn init_priest_throw(
        &mut self,
        times: [i32; 3],
        flight_range: i32,
        mut still: AttackInfo,
        disappear: Arc<EffectClip>,
        equipment: Option<(u32, u8, u8, usize)>,
    ) -> Result<()> {
        let [flight, stay, period] = times;
        ensure!(
            flight > 0 && stay >= 0 && period > 0,
            "invalid CNThrowWeapon clock"
        );
        if let Some((_, _, _, i)) = equipment {
            let rate = [0.9, 0.75, 0.94, 1.1, 1.][i];
            self.scale_motion(rate)?;
        }
        self.attack
            .as_mut()
            .context("missing CNThrowWeapon move attack")?
            .damage_bonus = self.level;
        SetCurrentAttackBonusRate(&mut still, self.level);
        let end_x = self.motion.spawn.position[0]
            + flight_range as f32 * if self.motion.right { 1. } else { -1. };
        self.additional.thrown_weapon = Some(Box::new(Throw {
            flight,
            stay,
            timer: IntervalTimer::new(period, -1, false, false),
            stationary: Some(still),
            disappear,
            end_x,
            equipment,
        }));
        self.play_motion_sound(10000, "WIND_MOVE_LOOP");
        Ok(())
    }

    /// 6B2B5A 只读投掷帧实际装备。物件进入消失阶段后不再绘制武器，途中换装不能改变已飞出的外观。
    pub fn thrown_weapon(&self) -> Option<(u32, u8, u8, usize)> {
        if self.dead || !self.attack_enabled {
            return None;
        }
        self.additional.thrown_weapon.as_deref()?.equipment
    }

    /// 6B2760→B2FAA0 在两个攻击阶段均重开命中。状态四拆掉附层，消失帧结束后由普通 17h 回收。
    pub(super) fn advance_priest_throw(&mut self) -> Result<()> {
        let Some(mut t) = self.additional.thrown_weapon.take() else {
            return Ok(());
        };
        let age = self.last.wrapping_sub(self.motion.spawn.at);
        if self.attack_enabled && t.timer.isOnEvent(self.last) {
            self.history.reset_for_attack();
        }
        if age >= t.flight && t.stationary.is_some() {
            self.motion.position[0] = t.end_x;
            self.particle = None;
            self.motion.velocity = [0.; 3];
            self.attack = t.stationary.take();
        }
        if age >= t.flight + t.stay {
            if self.attack_enabled {
                self.attack_enabled = false;
                self.attached.clear();
                self.play_effect_motion(&t.disappear, self.last)?;
            } else if self.animation.as_ref().is_none_or(|a| IsEnd(a)) {
                self.stop_motion_sound();
                return self.request_native_removal();
            }
        }
        self.additional.thrown_weapon = Some(t);
        Ok(())
    }
}
