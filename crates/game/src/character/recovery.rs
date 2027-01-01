//! 47F700 分派恢复结果。HP、MP 经公共恢复时钟，指定异常经控制端请求，全部异常直接结束。
use crate::global::animation::{GetAnimationFrameIndex, ProcAnimation};
use crate::global::object::IsMyControlObject;
use crate::global::status::{IsValidActiveStatus, ReleaseActiveStatus, sendSetActiveStatusPacket};
use super::{
    active_status::{ActiveStatus, ActiveStatusSource},
    equipment_effects::EquipmentEffects,
    runtime::CharacterRuntime,
};
use crate::{
    attack::AttackActiveStatus,
    jobs::player::{FollowingEffect, PlayerCharacter},
    particle_scene::ParticleScene,
    passive_object::EffectClip,
};
use anyhow::Result;
use dnf_pvf::{
    Archive,
    equipment::{ItemActiveStatus, RecoveryAmount, RecoveryItem, RecoveryValue, StatusRecovery},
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
        let clip = Self::clip(pvf, hp)?;
        player.effects.recovery.push(Self::from_clip(
            &clip,
            hp,
            player.runtime.height as i32,
            now,
        )?);
        Ok(())
    }

    /// 角色及怪物使用相同恢复资源和锚点规则。
    pub(crate) fn clip(pvf: &Archive, hp: bool) -> Result<EffectClip> {
        EffectClip::load(
            pvf,
            if hp {
                "common/commoneffect/animation/heal.ani"
            } else {
                "common/commoneffect/animation/mpup.ani"
            },
        )
    }

    /// 5AE965 在创建时采样一次高度。时钟独立于受体的当前动作。
    pub(crate) fn from_clip(clip: &EffectClip, hp: bool, height: i32, now: i32) -> Result<Self> {
        Ok(Self {
            effect: FollowingEffect {
                variation: [0; 2],
                path: clip.path.into(),
                animation: clip.start(now)?,
                mirrored: false,
                offset: [0, 0, if hp { (height as f32 * 0.6) as i32 } else { 60 }],
            },
            hp,
            played: false,
        })
    }

    /// 5AF1BF、5AFCAC 只交付一次声音及 HP 粒子事件。
    pub(crate) fn advance_frame(&mut self, now: i32) -> Result<Option<&'static str>> {
        let clock = &mut self.effect.animation;
        ProcAnimation(clock, now)?;
        if !self.played && GetAnimationFrameIndex(clock).is_some_and(|index| index >= 4) {
            self.played = true;
            return Ok(Some(if self.hp {
                "HP_RECOVERED"
            } else {
                "MP_RECOVERED"
            }));
        }
        Ok(None)
    }

    /// 5AF1BF、5AFCAC 以动画帧号为准。HP 的单批粒子在该帧的实际位置发出。
    pub(crate) fn advance(
        &mut self,
        pvf: &Archive,
        runtime: &mut CharacterRuntime,
        particles: &mut ParticleScene,
    ) -> Result<()> {
        let now = runtime.resources.now_ms;
        if let Some(sound) = self.advance_frame(now)? {
            if self.hp {
                let mut position = runtime.position();
                position[2] += 60;
                let source =
                    crate::global::particle::CreateParticleCreater(pvf, "common/commoneffect/particle/healparticle.ptl")?;
                particles.emit_at_position(&source, position, true, now);
            }
            runtime.resources.play(sound);
        }
        Ok(())
    }
}

/// 47F51B 在控制角色请求自身异常前按物品的概率判定一次。
fn item_status(r: &mut CharacterRuntime, rule: ItemActiveStatus) -> Result<()> {
    // 47F55F 在 +428 的控制权检查前抽一次。远端的请求不会安装或重发状态。
    if r.damage.random_value() % 100 < rule.chance {
        let source = ActiveStatusSource::character(r)?;
        sendSetActiveStatusPacket(
            r,
            &AttackActiveStatus {
                status: rule.status as i32,
                probability: rule.chance as f32,
                level: rule.level,
                duration: rule.duration_ms,
                parameters: rule.parameter.into_iter().collect(),
            },
            source,
        )?;
    }
    Ok(())
}

/// D20634 保存本次选中的异常编号。模式 1 的解药和模式 2 的净化共用 +428。
pub(crate) struct CNRemoveActiveStatus {
    selected: Vec<ActiveStatus>,
}

impl CNRemoveActiveStatus {
    /// 75D2E2…75D33E 读取槽内最高等级，只有选中的异常才占本受体的名额。
    pub(crate) fn select(
        actor: &CharacterRuntime,
        kinds: Vec<ActiveStatus>,
        limit: i32,
        maximum: i32,
    ) -> Self {
        let selected = kinds.into_iter()
            .filter(|&kind| IsValidActiveStatus(actor, kind)
                && actor.resources.statuses.get(kind).level(None) <= maximum)
            .take(limit.max(0) as usize)
            .collect();
        Self { selected }
    }

    /// 5BAD95…5BADDA 只在首次更新时复查已选编号，跳过其他来源提前解除的槽。
    pub(crate) fn apply(self, actor: &mut CharacterRuntime) -> Result<()> {
        for kind in self.selected {
            Self::request(actor, kind)?;
        }
        Ok(())
    }

    /// 5BADC4 将实际受体自身作为第三个参数，4BF9E0 在控制端送出等级零的 0E。
    fn request(actor: &mut CharacterRuntime, kind: ActiveStatus) -> Result<()> {
        if IsMyControlObject(actor) && IsValidActiveStatus(actor, kind) {
            let source = ActiveStatusSource::character(actor)?;
            if actor.network_identity.is_some() {
                sendSetActiveStatusPacket(
                    actor,
                    &AttackActiveStatus {
                        status: kind as i32,
                        ..Default::default()
                    },
                    source,
                )?;
            } else {
                actor.set_active_status(kind, 0, 0, &[], source)?;
            }
        }
        Ok(())
    }
}

/// 47EDBD、47F4D5 取活动槽的最高等级，指定状态的 -1 跳过等级比较。
fn remove_specific(r: &mut CharacterRuntime, index: usize, level: i32) -> Result<bool> {
    let kind = ActiveStatus::from_id(index as i32)?;
    if !IsMyControlObject(r)
        || r.hp.dead
        || (level != -1 && r.resources.statuses.get(kind).level(None) > level)
    {
        return Ok(false);
    }
    CNRemoveActiveStatus::request(r, kind)?;
    Ok(true)
}

/// APC 没有玩家的背包表现层，仍沿用同一指定解除与自身异常分派。
pub(crate) fn apc_item_status(r: &mut CharacterRuntime, item: RecoveryItem) -> Result<()> {
    if let Some(cure) = item.cure
        && let Some(index) = cure.status
    {
        remove_specific(r, index, cure.level)?;
    } else if let Some(rule) = item.my_status {
        item_status(r, rule)?;
    }
    Ok(())
}

/// 5AAEF0 的自身全解除。先结束全部活动槽，再按 +74 逐个解除附加，最后统一刷新角色。
pub fn dispel_all(player: &mut PlayerCharacter) -> Result<()> {
    let r = &mut player.runtime;
    r.clear_active_statuses(false)?;
    if r.common_skills.remove_one_dispellable(&mut r.resources.enchantments) {
        while r.common_skills.remove_one_dispellable(&mut r.resources.enchantments) {}
        player.flush_dispel()?;
    }
    Ok(())
}

/// 594965 每次成功使用只抽一次。5AA900 的清除不走有等级上限的普通解药。
pub fn select_stats(
    actor: &mut CharacterRuntime,
    mut stats: dnf_pvf::equipment::ItemStats,
) -> Result<dnf_pvf::equipment::ItemStats> {
    if let Some((limit, changes)) = stats.alternative.take()
        && actor.damage.random_value() % 100 > limit
    {
        stats.changes = changes;
    }
    if stats.remove_harmful {
        for kind in ActiveStatus::ALL {
            if !matches!(kind, ActiveStatus::Haste | ActiveStatus::Bless)
                && IsValidActiveStatus(actor, kind)
            {
                ReleaseActiveStatus(actor, kind, false)?;
            }
        }
    }
    Ok(stats)
}

/// 5BADAE 仅在状态仍存在时发出等级零请求，粒子本身不依赖状态存在。
pub fn cure(
    player: &mut PlayerCharacter,
    rule: StatusRecovery,
    pvf: &Archive,
    now: i32,
) -> Result<()> {
    let r = &mut player.runtime;
    if let Some(index) = rule.status {
        if !remove_specific(r, index, rule.level)? {
            return Ok(());
        }
        let [x, y, z] = r.position();
        let source =
            crate::global::particle::CreateParticleCreater(pvf, "common/commoneffect/particle/removeactivestatus.ptl")?;
        player
            .particles
            .emit_at_position(&source, [x, y + 30, z + 90], true, now);
    } else {
        for kind in ActiveStatus::ALL {
            // 8D128B 的 all 是 19；47ED72 只在 18（any）时跳过加速和祝福。
            if IsValidActiveStatus(r, kind)
                && r.resources.statuses.get(kind).level(None) <= rule.level
            {
                ReleaseActiveStatus(r, kind, false)?;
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
        amount: RecoveryAmount,
        now: i32,
        player: &PlayerCharacter,
    ) -> Result<()> {
        let maximum = || {
            if hp {
                player.runtime.attributes.integer("[hp max]")
            } else {
                Ok(player.skill_environment.maximum_mp)
            }
        };
        let total = match amount.value {
            RecoveryValue::Fixed(value) => value,
            RecoveryValue::Percent(value) => crate::numeric::truncate_i32(
                f64::from(value) * f64::from(0.01_f32) * f64::from(maximum()?),
            ),
            RecoveryValue::DoubleRatio(ratio) => {
                crate::numeric::truncate_i32(f64::from(maximum()?) * ratio)
            }
            RecoveryValue::Ratio(ratio) => {
                crate::numeric::truncate_i32(f64::from(maximum()?) * f64::from(ratio))
            }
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

    /// 636440、6364F0 和 47F8CE 共用普通恢复表现，数值仅由受体控制端提交。
    pub fn recover(
        &mut self,
        player: &mut PlayerCharacter,
        hp: bool,
        amount: RecoveryAmount,
        pvf: &Archive,
        now: i32,
    ) -> Result<()> {
        if IsMyControlObject(&player.runtime) {
            self.restore_item(hp, amount, now, player)?;
        }
        let positive = match amount.value {
            RecoveryValue::Fixed(v) | RecoveryValue::Percent(v) => v > 0,
            RecoveryValue::Ratio(v) => v > 0.0,
            RecoveryValue::DoubleRatio(v) => v > 0.0,
        };
        if positive {
            RecoveryVisual::start(pvf, player, hp, now)?;
        }
        Ok(())
    }

    /// 47F8CE 依次安装 HP、MP 及异常解除。远端只回放动画，数值由 0C、0D 同步。
    pub fn use_recovery(
        &mut self,
        player: &mut PlayerCharacter,
        item: RecoveryItem,
        basis_level: Option<i32>,
        pvf: &Archive,
        now: i32,
    ) -> Result<()> {
        for (hp, amount) in item
            .select(|| player.runtime.damage.random_value())
            .amounts()
        {
            self.recover(player, hp, amount, pvf, now)?;
        }
        // 47F080 只在地下城模式取 DGN +B8，药剂等级与基准等级比较，不取角色等级。
        if let Some((kind, level)) = item.except
            && IsMyControlObject(&player.runtime)
            && (level == -1 || basis_level.is_some_and(|basis| basis != 0 && basis <= level))
        {
            use dnf_pvf::equipment::ExceptStatus;
            use super::action_entry::ActionEntryEnvironment;
            match kind {
                ExceptStatus::Silence => player.end_limit_control(),
                ExceptStatus::MindControl => {
                    if player.runtime.appendages.end_mind_control() {
                        player.runtime.resources.stop_sound_group(0);
                    }
                }
                ExceptStatus::Disease => {}
            }
        }
        if let Some(rule) = item.cure {
            cure(player, rule, pvf, now)?;
            // 47F415..47F499 自身指定解除分支直接返回，跳过后续自身异常。
            if rule.status.is_some() && !rule.party {
                return Ok(());
            }
            // 47EF23..47EF46 只清理使用者本人的控制限制。
            if rule.status.is_none() && IsMyControlObject(&player.runtime) {
                player.end_limit_control();
            }
        }
        if let Some(rule) = item.my_status {
            item_status(&mut player.runtime, rule)?;
        }
        Ok(())
    }
}
