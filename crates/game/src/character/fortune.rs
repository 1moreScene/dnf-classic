//! 5924D0、593650：世界坐标上的硬币先独立播放，角色的定时附着在结束时间之后结算一次。
use crate::character::damage::FallKind;
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::state::AddSetStatePacketActiveObject;
use super::{equipment_effects::EquipmentEffects, grab::Grab, state::CharacterState};
use crate::{jobs::player::PlayerCharacter, numeric::truncate_i32, passive_object::EffectClip};
use anyhow::Result;
use dnf_pvf::{Archive, equipment::FortuneCoin};

#[derive(Debug, Clone, Copy)]
pub(super) struct PendingCoin {
    rule: FortuneCoin,
    good: bool,
    until: i32,
}

impl EquipmentEffects {
    /// 593757..5937D6 按使用时坐标创建独立动画，AD8720(0) 读取该动画的原速时长。
    pub fn start_fortune_coin(
        &mut self,
        player: &mut PlayerCharacter,
        pvf: &Archive,
        rule: FortuneCoin,
        time: u32,
        now: i32,
    ) -> Result<()> {
        let good = rule.good(time);
        let clip = EffectClip::load(
            pvf,
            if good {
                "common/etc/animation/fortunecoingood.ani"
            } else {
                "common/etc/animation/fortunecoinbad.ani"
            },
        )?;
        let r = &mut player.runtime;
        let [x, y, z] = r.position();
        let top = truncate_i32(f64::from(z) + f64::from((r.height as f32) * 1.2));
        clip.emit(&mut player.particles, [x, y + 1, top], true, None, now)?;
        self.fortune_coins.push(PendingCoin {
            rule,
            good,
            until: now.wrapping_add(clip.duration()),
        });
        r.resources.play("COIN_BOUND");
        Ok(())
    }

    /// 5926C0→578F14 严格超过时限才回调 +88。结算时重新读取 HP 上限及位置，死亡不能延后到复活。
    pub fn advance_fortune_coins(
        &mut self,
        player: &mut PlayerCharacter,
        pvf: &Archive,
        now: i32,
    ) -> Result<()> {
        if player.runtime.hp.dead {
            self.fortune_coins.clear();
            return Ok(());
        }
        while let Some(index) = self
            .fortune_coins
            .iter()
            .position(|c| now.wrapping_sub(c.until) > 0)
        {
            let coin = self.fortune_coins.remove(index);
            player.runtime.resources.play("COIN_TURN");
            if coin.good {
                // 592843、593998 由 472690 恢复，另在回调末尾立即播放一次 HP_RECOVERED。
                self.recover(player, true, coin.rule.recovery, pvf, now)?;
                player.runtime.resources.play("HP_RECOVERED");
            } else {
                Self::fortune_strike(player, pvf, coin.rule.loss, now)?;
                if player.runtime.hp.dead {
                    self.fortune_coins.clear();
                    break;
                }
            }
        }
        Ok(())
    }

    /// 5928BF、593BEA 直接经 +40C 按最大 HP 扣除。+30C(0,1) 只限制受击动作，资源由控制端同步。
    fn fortune_strike(
        player: &mut PlayerCharacter,
        pvf: &Archive,
        loss: f64,
        now: i32,
    ) -> Result<()> {
        let r = &mut player.runtime;
        if IsMyControlObject(r) {
            let amount = truncate_i32(f64::from(r.attributes.integer("[hp max]")?) * loss);
            r.request_hp(r.hp.value.wrapping_sub(amount), true)?;
        }
        let [x, y, _] = r.position();
        EffectClip::load(pvf, "passiveobject/common/animation/thunderbolt.ani")?.emit(
            &mut player.particles,
            [x, y, 0],
            true,
            None,
            now,
        )?;
        if IsMyControlObject(r) && Grab::eligible(r) {
            let (state, args) =
                if r.airborne_for_hit() || GetState(&r.action) == CharacterState::Damage {
                    (CharacterState::Damage, FallKind::Power.impact(200, 200))
                } else {
                    (
                        CharacterState::Knockback,
                        vec![4, 100, (r.damage.random_value() % 2) as i32],
                    )
                };
            AddSetStatePacketActiveObject(&mut r.queue, state, args, 3, r.controlling);
        }
        r.resources.play("THUNDER_STRIKE");
        Ok(())
    }
}
