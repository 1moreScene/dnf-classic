//! 4B3037…4B3353 只给城镇虚拟角色换主体。装备、技能、移动和碰撞仍属于原角色。
use super::{Assets, TownScene};
use crate::appearance::AppearanceMotion;
use anyhow::{Context, Result};
use dnf_protocol::town::Disguise;
use dnf_pvf::{
    npc::Npc,
    summon::{Kind, SummonDocument},
};

pub(super) struct Costume {
    pub target: Disguise,
    pub motions: [AppearanceMotion; 2],
}

impl Costume {
    /// 4A4BA0 取 NPC 场景动画；514DF0、514BB0 只取 MOB 主动画，不运行怪物 AI。
    pub(super) fn load(assets: &mut Assets, target: Disguise) -> Result<Option<Self>> {
        let (idle, moving) = match target {
            Disguise::None => return Ok(None),
            Disguise::Npc(id) => {
                let npc = Npc::load(&assets.pvf, id.into())?;
                (npc.animation, None)
            }
            Disguise::Monster(id) => {
                let mob = SummonDocument::load(&assets.pvf, Kind::Monster, id.into())?;
                let moving = mob.moving_animation(&assets.pvf)?;
                (mob.waiting, Some(moving))
            }
        };
        assets.mount("town-disguise-resources.json")?;
        let clip = assets.animation(&idle)?;
        let height = clip
            .frames
            .first()
            .context("empty disguise animation")?
            .bounds(assets, 1.)?
            .top;
        let body = |path| {
            let mut motion = AppearanceMotion::independent(&[path]);
            motion.caption_height = height;
            motion
        };
        let rest = body(idle);
        let walk = moving.map(body).unwrap_or_else(|| rest.clone());
        Ok(Some(Self {
            target,
            motions: [rest, walk],
        }))
    }
}

impl TownScene {
    /// 当前已绑定的主体来自身份通知，回放等待它生效后才取帧。
    pub(crate) fn disguise(&self) -> Disguise {
        self.effects
            .costume
            .as_ref()
            .map_or(Disguise::None, |c| c.target)
    }

    /// 58A1F2 已经变身时禁止再次使用。判断不依赖背包当前页和职业。
    pub(crate) fn disguised(&self) -> bool {
        self.effects.costume.is_some()
    }

    /// 4B1B50 在本机使用成功后启动，跨街道使用会话时钟，不能让重复身份延长时间。
    pub(crate) fn start_disguise_timer(&mut self, session_ms: u64, seconds: u32) {
        self.disguise_until = Some(session_ms + 1000 * u64::from(seconds));
    }

    /// 4B2F4A、4B3265 仅由本人提交 E1。键盘、触屏摇杆和点击移动共用两轴状态。
    pub(crate) fn cancel_disguise(
        &mut self,
        assets: &mut Assets,
        now: u64,
        session_ms: u64,
    ) -> Result<bool> {
        let Some(costume) = &self.effects.costume else {
            return Ok(false);
        };
        if self.disguise_until.is_some_and(|end| session_ms >= end)
            || (matches!(costume.target, Disguise::Npc(_)) && self.motion.moving)
        {
            self.disguise_until = None;
            return self.effects.set_disguise(assets, Disguise::None, now);
        }
        Ok(false)
    }
}

#[cfg(test)]
include!("disguise_test.rs");
