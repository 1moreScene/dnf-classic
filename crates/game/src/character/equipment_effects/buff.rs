//! 46D227..46D318 读取三种增益，复用已有的受击覆盖、防御响应和跟随动画。
use super::super::{movement::MovementDirection, state::CharacterState};
use crate::{
    animation::{AnimationClip, CNRDAnimation},
    jobs::player::{FollowingEffect, PlayerCharacter},
    numeric::truncate_i32,
    particle_scene::GraphicSource,
    random::interpolate_range,
};
use anyhow::Result;
use dnf_pvf::{Archive, ani::Animation};

pub const CAMOUFLAGE: &str = "common/commoneffect/animation/camouflage.ani";
pub const DECAMOUFLAGE: &str = "common/commoneffect/animation/decamouflage.ani";
/// 4BE267 的消息 1 同时用于装备和技能。4BE277 以 FF000000 覆盖颜色 64FFFFFF。
pub(crate) const PROTECTION_ALPHA: u8 = 0x64;

#[derive(Default, Debug)]
pub struct EquipmentBuffs {
    super_armor: Option<i32>,
    unbreakable: Option<i32>,
    camouflage: Option<i32>,
    visible_since: Option<i32>,
}

impl EquipmentBuffs {
    /// 8D0CE0 的第三条在 EQU 中拼作 camoflage，保留文件原文。
    pub fn supports(key: &str) -> bool {
        matches!(key, "superarmor" | "unbreakable" | "camoflage")
    }

    /// 霸体与伪装各有独立的持续对象。保护位由 B48B70 投递的第一次清除消息撤销。
    pub fn apply(&mut self, key: &str, end: i32) {
        let deadline = match key {
            "superarmor" => &mut self.super_armor,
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
        for end in [
            &mut self.super_armor,
            &mut self.unbreakable,
            &mut self.camouflage,
        ] {
            if end.is_some_and(|t| now.wrapping_sub(t) >= 0) {
                *end = None;
            }
        }
        let on = self.camouflage.is_some()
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
            let value =
                truncate_i32(interpolate_range(255., 0., now.wrapping_sub(start), 1000)) as u8;
            Some(if ally { value.max(128) } else { value })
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
        let r = &mut player.runtime;
        let path = self.advance(now, r.action.state);
        let was_armored = r.resources.motions.equipment_super_armor.is_some();
        r.resources
            .motions
            .set_equipment_super_armor(self.super_armor.is_some(), now)?;
        if !was_armored && self.super_armor.is_some() {
            r.resources.play("SUPERARMOR");
        } else if was_armored && self.super_armor.is_none() && !r.hp.dead {
            // 5BBBA0、5BBAF4..5BBB73 以半身高为原点，破碎粒子保留角色跟随。
            let source = GraphicSource::load(
                pvf,
                "common/commoneffect/particle/superarmor_damage_break.ptl",
            )?;
            let position = r.position();
            let mut anchor = position;
            anchor[2] += r.height / 2;
            let parent = r.resources.statuses.particle_parent(position);
            let mut clock = player.particles.emitter(now);
            player
                .particles
                .emit_attached(&source, &mut clock, anchor, now, parent)?;
        }
        r.defense.protected = self.protected();
        player.effects.camouflaged = self.visible_since.is_some();
        player.effects.equipment_alpha = self.alpha(now, true);
        if let Some(path) = path {
            let clip = AnimationClip::from_animation(&Animation::parse(&pvf.read(path)?)?)?;
            let mut animation = CNRDAnimation::new(clip.into(), now)?;
            animation.advance(now)?;
            player.effects.following.push(FollowingEffect {
                path: path.to_owned(),
                animation,
                variation: [0; 2],
                offset: [0; 3],
                mirrored: r.resources.facing == MovementDirection::Left,
            });
        }
        Ok(())
    }
}
