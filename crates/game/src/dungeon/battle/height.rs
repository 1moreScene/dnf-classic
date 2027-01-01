//! 4CBDCB 与 5AF5C6 分别消费怪物的缓存高度和待机主体首帧。
#[cfg(test)]
#[path = "height/height_test.rs"]
mod tests;
use super::{Animation, AnimationClip, Archive, Doc, Monster, MonsterResources};
use crate::{numeric::truncate_i32, passive_object::visibility::BodySize};
use anyhow::{Context, Result};
use dnf_protocol::peer::SetStatePacket;
use dnf_pvf::{passive_object::relative};

const MANIFESTS: &[&str] = &[
    "dungeon-maps-resources.json",
    "dungeon-entry-resources.json",
    "dungeon-event-resources.json",
    "dungeon-monsters-resources.json",
    "dungeon-monster-actions-resources.json",
    "dungeon-monster-attacks-resources.json",
    "dungeon-death-actions-resources.json",
    "town-area-resources.json",
    "dungeon-monster-equipment-resources.json",
    "dungeon-summons-resources.json",
    "item-summon-resources.json",
    "equipment-effect-resources.json",
    "dungeon-monster-height-resources.json",
    "dungeon-monster-objects-resources.json",
    "dungeon-monster-sources-resources.json",
    "dungeon-devices-resources.json",
    "dungeon-sealed-resources.json",
    "dungeon-special-rooms-resources.json",
    "dungeon-vehicle-resources.json",
    "dungeon-noirpera-apc-resources.json",
    // 共用怪物物件包会排除已经由这一份清单提供的图集。
    "dungeon-screaming-cave-resources.json",
];

pub(super) struct Body {
    pub(super) down_width_left: Option<[i32;2]>,
    size: BodySize,
    guard: Option<Guard>,
}

#[derive(Clone, Copy)]
struct Guard {
    delay: i32,
    scale: f32,
    fire: Option<[i32; 2]>,
}

/// 这些字段属于实例，不能让同一模板的守卫共用入场进度、受击次数或待发送的状态。
#[derive(Default)]
pub(super) struct GuardState {
    elapsed: i32,
    awake: bool,
    pub(super) stage: u8,
    hits: i32,
    pending: Vec<u8>,
}

impl Guard {
    /// 813630 令锤王的待机动画直接进入阶段 2。813550 的守卫先等 5000 毫秒再播放额外动作 4。
    fn load(
        pvf: &Archive,
        mob: &Doc,
        path: &str,
        index: u16,
        idle_ms: i32,
    ) -> Result<Option<Self>> {
        if index == 711 {
            let percent = mob.field("[int data]")?.integer(0)?;
            return Ok(Some(Self {
                delay: idle_ms,
                scale: (f64::from(percent) * f64::from(0.01_f32)) as f32,
                fire: None,
            }));
        }
        if !matches!(index, 50064..=50068 | 60109) {
            return Ok(None);
        }
        let file = mob
            .resource(path, "[etc motion]", 4)?
            .context("missing guard wakeup")?;
        let animation = AnimationClip::from_animation(&Animation::parse(&pvf.read(&file)?)?)?;
        // 8127B8 火属性守卫清除 80D595 安装的 1.1 倍，改由状态 18h、1Ah 切换身高。
        let fire = if index == 50064 {
            let row = mob.field("[int data]")?;
            Some([row.integer(2)?, row.integer(3)?])
        } else {
            None
        };
        Ok(Some(Self {
            delay: 5000 + animation.duration_ms(),
            scale: if fire.is_some() { 1. } else { 1.1 },
            fire,
        }))
    }
}

impl Body {
    /// 6EFAD7 用受体本身的倒地末帧计算抓取双方的位置差。
    pub(super) fn mount_offset(&self)->Option<i32> {
        self.down_width_left.map(crate::character::grab::Grab::mount_offset)
    }
    /// 7A6900 优先 ACT 主体的正高度。4BB450 则先取 ANI，没有 ANI 时才返回 ACT 主体。
    pub(super) fn load(
        pvf: &Archive,
        resources: &MonsterResources,
        mob: &Doc,
        path: &str,
        idle: &super::Motion,
        index: u16,
        motion_scale: f32,
    ) -> Result<Self> {
        let first = |ani: &str| resources.frames.first(pvf, MANIFESTS, ani, motion_scale);
        let bounds = first(&idle.body)?;
        let mut top = bounds.map_or(0, |b| b.top);
        if mob.resource(path, "[waiting motion]", 0)?.is_some()
            && let Some(action) = mob.resource(path, "[basic action]", 0)?.or(mob.resource(
                path,
                "[waiting action]",
                0,
            )?)
            && let Some(ani) = crate::action::playback_document(&pvf.read(&action)?)?
                .base_animation()
                .filter(|v| !v.is_empty())
            && let Some(body) = first(&relative(&action, ani)?)?
            && body.top > 0
        {
            top = body.top;
        }
        Ok(Self {
            down_width_left:None,
            size: BodySize {
                height: top,
                idle_half_width: bounds.map(|b| b.half_width()),
            },
            guard: Guard::load(pvf, mob, path, index, idle.clip.duration_ms())?,
        })
    }

    /// 820AE6、7D5AA6 在公共首次更新前覆盖初值。其余对象只测量一次，切换姿势不重算。
    pub(super) fn initial_height(&self, index: u16) -> i32 {
        match index {
            3002 => 200,
            60012 => 104,
            _ => self.size.height,
        }
    }

    /// 811778..811A01 清空状态，只为会改变身高的派生对象分配。
    pub(super) fn guard_state(&self) -> Option<Box<GuardState>> {
        self.guard.map(|_| Box::default())
    }
}

impl Monster {
    /// 4BB3E0 的 +398(0) 选择第一受击 ANI 或对应 ACT 主体。缺失时不回退待机。
    pub fn first_damage_body(&self) -> Option<&str> {
        self.data.damage[0].as_ref().map(|motion| motion.body.as_str())
    }

    /// 4086E0 的 +15C 是对象高度。离地 Z、受击框和装备层都不计入。
    pub fn hit_height(&self) -> i32 {
        self.body_height
    }

    /// 5AF5F8..5AF650 取待机主体首帧两边较大者。无帧时保留粒子原宽度。
    pub fn idle_half_width(&self) -> Option<i32> {
        self.data.body.size.idle_half_width
    }

    /// 7D5D30 的 +620 召唤初始化在两个出口都执行 7D5F92 的第二次赋值。
    pub(super) fn apply_summon_height(&mut self) {
        if self.info.monster_index == 60012 {
            self.body_height = 65;
        }
    }

    /// 80CE50 的 +278 在六个命中通知的最后一项递增，包括 STUCK。
    pub(super) fn guard_contact(&mut self) {
        if let Some(ref mut state) = self.guard_height {
            state.hits = state.hits.wrapping_add(1);
        }
    }

    /// 80D140 仅在入场结束时乘一次倍率。80F6E6 由控制席根据受击次数请求 05。
    pub(super) fn advance_guard_height(&mut self, dt: i32, controller: bool) {
        let (Some(rule), Some(state)) = (self.data.body.guard, self.guard_height.as_mut()) else {
            return;
        };
        if self.hp <= 0 {
            return;
        }
        state.elapsed = state.elapsed.wrapping_add(dt);
        if !state.awake {
            if state.elapsed < rule.delay {
                return;
            }
            state.awake = true;
            self.body_height = truncate_i32(f64::from(self.body_height) * f64::from(rule.scale));
            state.elapsed = 0;
            if rule.fire.is_none() {
                self.guard_height = None;
                return;
            }
        } else if rule
            .fire
            .is_none_or(|[interval, _]| state.elapsed <= interval)
        {
            return;
        }
        let Some([_, threshold]) = rule.fire else {
            return;
        };
        if !controller {
            state.elapsed = 0;
            return;
        }
        let code = if state.hits < threshold && state.stage < 2 {
            0x18
        } else if state.hits >= threshold && state.stage > 0 {
            0x1a
        } else {
            0x19
        };
        state.pending.push(code);
        self.apply_guard_state(code);
    }

    /// 80CD00、80C205。18h 进入第二阶段加 20，1Ah 退回第一阶段减 20，19h 只重启计数。
    pub(super) fn apply_guard_state(&mut self, code: u8) -> bool {
        let Some(state) = self.guard_height.as_mut() else {
            return false;
        };
        if self.data.body.guard.is_none_or(|g| g.fire.is_none()) || self.hp <= 0 {
            return false;
        }
        let previous = state.stage;
        state.stage = match code {
            0x18 => (previous + 1).min(2),
            0x19 => previous,
            0x1a => previous.saturating_sub(1),
            _ => return false,
        };
        match (previous, state.stage) {
            (1, 2) => self.body_height = self.body_height.wrapping_add(20),
            (2, 1) => self.body_height = self.body_height.wrapping_sub(20),
            _ => {}
        }
        state.hits = 0;
        state.elapsed = 0;
        state.awake = true;
        let stage=state.stage;
        self.set_knight_fire_stage(stage, code);
        true
    }

    /// 守卫通知不换主体动作，不允许覆盖同帧的普通状态。收取时按原请求顺序写出。
    pub(super) fn take_guard_states(&mut self) -> impl Iterator<Item = SetStatePacket> {
        let [network_id, object_id] = self.identity();
        self.guard_height
            .iter_mut()
            .flat_map(|g| g.pending.drain(..))
            .map(move |state| SetStatePacket {
                network_id,
                object_id,
                state,
                arguments: Vec::new(),
            })
    }
}
