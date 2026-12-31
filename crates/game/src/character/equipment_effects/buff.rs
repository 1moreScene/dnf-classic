//! 46D227..46D318 读取三种增益，复用已有的受击覆盖、防御响应和跟随动画。
use crate::global::animation::{CreateAnimation, ProcAnimation};
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState};
use super::super::{movement::MovementDirection, state::CharacterState};
use crate::{
    animation::AnimationClip,
    jobs::player::{FollowingEffect, PlayerCharacter},
};
use anyhow::Result;
use dnf_pvf::{Archive, ani::Animation};

pub const CAMOUFLAGE: &str = "common/commoneffect/animation/camouflage.ani";
pub const DECAMOUFLAGE: &str = "common/commoneffect/animation/decamouflage.ani";
/// 4BEDCE..4BEE71 的角色、怪物共同透明度消费者，同队和自身保留至少一百二十八。
pub(crate) fn camouflage_alpha(start: i32, now: i32, ally: bool) -> u8 {
    let value = GetUniformVelocity(255., 0., now.wrapping_sub(start), 1000) as u8;
    if ally { value.max(128) } else { value }
}
/// 4BE267 的消息 1 同时用于装备和技能。4BE277 以 FF000000 覆盖颜色 64FFFFFF。
pub(crate) const PROTECTION_ALPHA: u8 = 0x64;

#[derive(Default, Debug)]
pub struct EquipmentBuffs {
    super_armor: Vec<(i32, i32)>,
    unbreakable: Option<i32>,
    camouflage: Option<i32>,
    visible_since: Option<i32>,
}

impl EquipmentBuffs {
    /// 8D0CE0 的第三条在 EQU 中拼作 camoflage，保留文件原文。
    pub fn supports(key: &str) -> bool {
        matches!(key, "superarmor" | "unbreakable" | "camoflage")
    }

    /// 每次霸体保留独立附加实例；保护位由 B48B70 投递的第一次清除消息撤销。
    pub fn apply(&mut self, key: &str, now: i32, duration: i32) {
        if key == "superarmor" {
            // 578EA0 仅将原期限零视作永久，不能用同步时剩余的毫秒数重建期限。
            self.super_armor.push((now, duration));
            return;
        }
        let end = now.wrapping_add(duration);
        let deadline = match key {
            "camoflage" => &mut self.camouflage,
            "unbreakable" => &mut self.unbreakable,
            _ => return,
        };
        if deadline.is_none_or(|old| (end.wrapping_sub(old) > 0) != (key == "unbreakable")) {
            *deadline = Some(end);
        }
    }

    /// AF0E87 和 AF0E95 通过同一个 +524 启用或解除伪装。
    pub fn set_camouflage(&mut self, on: bool, duration: i32, now: i32) {
        self.camouflage = on.then(|| now.wrapping_add(duration));
    }

    /// 472AE0 只在站立、跳跃和角色的跑动状态开启伪装，动作切换不延长效果寿命。
    pub fn advance(&mut self, now: i32, state: CharacterState) -> Option<&'static str> {
        self.advance_camouflage(now, state, false)
    }
    /// 843F17 对投掷附加效果直接调用 +520，不经过装备的站立、跳跃、跑动限制。
    fn advance_camouflage(&mut self, now: i32, state: CharacterState, thrown: bool) -> Option<&'static str> {
        for end in [
            &mut self.unbreakable,
            &mut self.camouflage,
        ] {
            if end.is_some_and(|t| now.wrapping_sub(t) >= 0) {
                *end = None;
            }
        }
        let on = thrown || self.camouflage.is_some()
            && matches!(
                state,
                CharacterState::Standing | CharacterState::Jump | CharacterState::Running
            );
        if on == self.visible_since.is_some() {
            return None;
        }
        self.visible_since = on.then_some(now);
        Some(if on { CAMOUFLAGE } else { DECAMOUFLAGE })
    }

    /// 4BEDCE..4BEE71 将伪装主体的透明度从 255 插值到零，自身及同队保留至少 128。
    pub fn alpha(&self, now: i32, ally: bool) -> Option<u8> {
        if let Some(start) = self.visible_since {
            Some(camouflage_alpha(start,now,ally))
        } else if self.unbreakable.is_some() {
            Some(PROTECTION_ALPHA)
        } else {
            None
        }
    }
    /// 4BCF50 的 +211C 门先于所有防御附加对象。
    pub fn protected(&self) -> bool {
        self.unbreakable.is_some()
    }

    /// 5BB7B0 持续检查霸体覆盖，4C2C75、4C2DA6 仅在状态切换时创建动画。
    pub fn sync(&mut self, player: &mut PlayerCharacter, pvf: &Archive, now: i32) -> Result<()> {
        for (started, duration) in self.super_armor.drain(..) {
            player.runtime.common_skills.super_armor.equipment(started, duration);
        }
        player.flush_super_armor()?;
        player.advance_super_armor_at(now)?;
        // 6D8D50 与 472AE0 复用 +520。毒雾退出时不能清除仍有效的装备计时。
        let c = &mut player.runtime.common_skills;
        if player.runtime.hp.dead
            || c.camouflage_until
                .is_some_and(|end| now.wrapping_sub(end) >= 0)
        {
            c.camouflage_until = None;
        }
        let mist = (c.camouflage_until.is_some() || player.mist_hidden())
            && matches!(
                GetState(&player.runtime.action),
                CharacterState::Standing | CharacterState::Jump | CharacterState::Running
            );
        let r = &mut player.runtime;
        let path = self.advance_camouflage(now, GetState(&r.action), r.throw_hidden || mist);
        r.defense.protected = self.protected();
        player.effects.camouflaged = self.visible_since.is_some();
        player.effects.equipment_alpha = self.alpha(now, true);
        if let Some(path) = path {
            let clip = AnimationClip::from_animation(&Animation::parse(&pvf.read(path)?)?)?;
            let mut animation = CreateAnimation(clip.into(), now)?;
            ProcAnimation(&mut animation, now)?;
            player.effects.following.push(FollowingEffect {
                path: path.to_owned(),
                animation,
                variation: [0; 2],
                offset: [0; 3],
                mirrored: GetDirection(&r.resources) == MovementDirection::Left,
            });
        }
        Ok(())
    }
}
