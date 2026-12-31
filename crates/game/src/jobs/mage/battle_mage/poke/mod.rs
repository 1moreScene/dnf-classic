//! CNPokeThrown 和 CNDragonSpearAppendage 绑定实际受击者，控制席负责确认，接收席只复现对应阶段。
use crate::jobs::constants::mage::{self as skill_id, POKE_THROW};

use crate::global::animation::{GetCurrentFrameIndex, GetCustomAni, SetCustomRotate};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCustomDamageType};
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::GetAttackBonusRate;
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::{
    character::grab::{Grab, GrabPose},
    collision::CollisionBox,
};
use std::collections::BTreeMap;

#[cfg(test)]
#[path = "../poke_weapon_test.rs"]
mod poke_weapon_test;

/// 7486FB 的状态参数，确认时第二项才是选中的抓取目标。
pub(super) const TRY_GRAB: i32 = 0;
pub(in crate::jobs::mage) const CONFIRM_GRAB: i32 = 1;

struct Resources {
    try_attack: u32,
    attack: u32,
    layer: usize,
    hit: EffectClip,
    smash: EffectClip,
}
#[derive(Default)]
pub(in crate::jobs) struct Poke {
    data: Option<Resources>,
    trying: bool,
    selected: Option<u32>,
    grabbed: Option<u32>,
    distance: i32,
    sounded: bool,
    impact: bool,
    struck: bool,
    grips: BTreeMap<u32, Grab>,
}

/// 73583E 直击取施放者身前 73 像素，落地点与冲击波共用这一基准。
fn landing(r: &CharacterRuntime) -> [i32; 3] {
    let [x, y, _] = r.position();
    [
        x + if GetDirection(&r.resources) == MovementDirection::Right {
            73
        } else {
            -73
        },
        y,
        0,
    ]
}

impl Poke {
    /// 748719、748AAA 的试探层和确认后的两份独立图形。
    pub(super) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if self.data.is_some() || !learned(r, skill_id::POKE_THROW) {
            return Ok(());
        }
        let now = r.resources.now_ms;
        let trying = r.resources.motions.load_extra(a, 6, now)?;
        r.resources.motions.request_weapon_right(trying, 5);
        r.resources.motions.load_extra(a, 7, now)?;
        self.data = Some(Resources {
            try_attack: load_attack(a, r, 7)?,
            attack: load_attack(a, r, 8)?,
            layer: layer(a, fx, now, "pokethrow/try", 1, true)?,
            hit: EffectClip::load(a, "character/mage/effect/animation/pokethrow/hit.ani")?,
            smash: EffectClip::load(a, "character/mage/effect/animation/pokethrow/smash.ani")?,
        });
        Ok(())
    }
    /// 736F15 要求当前没有待发状态，组合身份和试探命中一致。
    pub(in crate::jobs) fn contact(&mut self, r: &mut CharacterRuntime, key: u32) {
        if self.trying
            && self.selected.is_none()
            && (!IsMyControlObject(r)
                || r.pending_request().is_none()
                    && AddSetStatePacketActiveObject(
                        &mut r.queue,
                        GetState(&r.action),
                        vec![CONFIRM_GRAB, key as i32],
                        4,
                        true,
                    ))
        {
            self.selected = Some(key);
        }
    }
    /// 接收端已在场景验证原始命中时才允许绑定第一名目标。
    pub(in crate::jobs) fn bind(&mut self, key: u32) -> bool {
        self.trying && *self.selected.get_or_insert(key) == key
    }
    /// 7486FB 按阶段选不同的动作和 ATK。命中冲击波的排除对象与抓取确认共用身份。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        e: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        impacts: &mut impact::Impacts,
    ) -> Result<()> {
        let data = self.data.as_ref().context("missing PokeThrow")?;
        ensure!(learned(r, skill_id::POKE_THROW), "PokeThrow not learned");
        let now = r.resources.now_ms;
        match e.arguments.as_slice() {
            [TRY_GRAB] => {
                ensure!(!self.trying && self.grabbed.is_none(), "repeated PokeThrow");
                impacts.clear();
                basic::begin_motion(r, 6, data.try_attack)?;
                super::super::melee::Melee::stop(r, 2, speed(r, POKE_THROW, m))?;
                basic::finish_motion(r, e)?;
                let body = GetCustomAni(&r.resources.motions, 6).context("missing PokeThrowTry")?;
                self.distance = r.resources.motions.weapon_image_right(body, 5);
                fx.animations[data.layer].offset = [self.distance, -41];
                show(r, fx, data.layer)?;
                self.selected = None;
                self.trying = true;
                self.impact = false;
                self.struck = false;
                r.resources.play("WZ_CIRCLED_01");
            }
            &[CONFIRM_GRAB, key] if self.trying && self.selected == Some(key as u32) => {
                basic::begin_motion(r, 7, data.attack)?;
                super::super::melee::Melee::stop(r, 2, 1.)?;
                SetCurrentAttackBonusRate(
                    &mut r.resources.motions.attack,
                    GetAttackBonusRate(&r.skills.skills[&POKE_THROW], 0, Some(m)) - 100,
                );
                basic::finish_motion(r, e)?;
                self.trying = false;
                self.grabbed = self.selected.take();
                impacts.expect(Some([((key as u32) >> 16) as u16, key as u16]), 0);
                fx.animations[data.layer].attached = false;
                let right = GetDirection(&r.resources) == MovementDirection::Right;
                let mut p = r.position();
                p[0] += if right { self.distance } else { -self.distance };
                p[2] += 43;
                w.effects.push(data.hit.CreateDrawOnlyObject(now, p, right)?);
                let mut smash = data.smash.AddDrawOnlyAniFromParent(now, r.position(), [0; 3], right)?;
                smash
                    .animation
                    .setSpeedRate(r.resources.animation_percent, now)?;
                w.effects.push(smash);
                r.resources.play("WZ_CIRCLED_02");
            }
            _ => anyhow::bail!("invalid PokeThrow confirmation"),
        }
        self.sounded = false;
        Ok(())
    }
    /// 73C726 试探第四帧，73C8D3 翻转第二帧，73C7CF 砸地第八帧。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        impacts: &mut impact::Impacts,
    ) -> Result<()> {
        if GetState(&r.action).job::<MageState>() != Some(MageState::PokeThrow) {
            return Ok(());
        }
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        if !self.sounded && GetCurrentFrameIndex(&body) >= if self.trying { 4 } else { 2 } {
            r.resources.play(if self.trying {
                "R_CIRCLED_PUSH"
            } else {
                "CIRCLED_ROLL"
            });
            self.sounded = true;
        }
        if !self.trying && !self.impact && GetCurrentFrameIndex(&body) >= 8 {
            self.impact = true;
            if self.grabbed.is_some() && IsMyControlObject(r) {
                impacts.create(r, m, w, impact::POKE_THROW_SUB, landing(r), None)?;
            }
            r.resources.play("NANK_CRASH");
            if let Some(shake) = r.skills.skills[&POKE_THROW].shake_screen(-1) {
                w.outputs.push((
                    0,
                    r.position(),
                    GetDirection(&r.resources) == MovementDirection::Right,
                    crate::action::Command::Shake(shake),
                ));
            }
        }
        if body.finished {
            phase(r, CharacterState::Standing, vec![]);
        }
        if self.impact && self.struck {
            self.grabbed = None;
        }
        if !self.trying
            && let Some(data) = &self.data
        {
            fx.animations[data.layer].attached = false;
        }
        Ok(())
    }
    /// 5D79BE 至 5D7CBD。前四帧的距离来自武器，翻转的正弦和余弦均使用受体身高的一半。
    fn offset(&self, r: &CharacterRuntime, key: u32, height: i32) -> Option<[i32; 3]> {
        if self.grabbed != Some(key) {
            return None;
        }
        let f = r.resources.motions.motion_snapshot()?.frame;
        let h = height / 2;
        let cos = (crate::global::math::Cos(crate::global::math::ToRadian(30f64)) as f32 * h as f32) as i32;
        let (x, z) = match f {
            ..=3 => (self.distance, (43 - height * 2 / 3).max(0)),
            4 => (self.distance - 22, (43 - height * 2 / 3).max(0)),
            5 => (-34, (98 - h).max(0)),
            6 => (24 + cos, 20 + h / 2),
            7 => (cos - 85, (15 - h / 2).max(0)),
            _ => (73, 0),
        };
        Some([x, 1, z])
    }
    /// 73589D 直击限制为一次，接收席与本地相同地记录核销。
    pub(in crate::jobs) fn strike(&mut self, key: u32, receiving: bool) -> bool {
        if self.grabbed != Some(key) || self.struck || !receiving && !self.impact {
            return false;
        }
        self.struck = true;
        true
    }
    /// 直击调用不重复查询攻击框，也不打到冲击波覆盖的其他敌人。
    pub(in crate::jobs) fn direct(
        &mut self,
        r: &CharacterRuntime,
        key: u32,
    ) -> Option<CollisionBox> {
        if !IsMyControlObject(r) || !self.strike(key, false) {
            return None;
        }
        let [x, y, z] = landing(r);
        Some(crate::global::attack::GetBoundRect(x, y, z))
    }
    /// 仅保留尚待受体解抓的记录，清掉本次动作的引用和允许位。
    pub(super) fn clear(&mut self, fx: &mut PlayerEffects) {
        self.trying = false;
        self.selected = None;
        self.grabbed = None;
        if let Some(data) = &self.data {
            fx.animations[data.layer].attached = false;
        }
    }
}

impl BattleMage {
    /// 试探和枪击两者均要在角色命中管线检查抓取资格。
    pub(in crate::jobs) fn checking(&self) -> bool {
        self.poke.trying || self.spear.trying()
    }
    /// 身份在命中回调登记，不能用下次遍历时排在前面的其他目标替换。
    pub(in crate::jobs) fn grab(&mut self, r: &mut CharacterRuntime, id: [u16; 2]) {
        let key = crate::global::network::GetObjectId(id);
        if self.poke.trying {
            self.poke.contact(r, key);
        } else {
            self.spear.bind(r, key);
        }
    }
    /// 7370A8 在当前命中结算前附着，保留受体起点，确保当帧中断也能解除致死延迟。
    pub(in crate::jobs) fn attach_spear(&mut self, id: u32, target: &mut CharacterRuntime) {
        self.spear.grips.entry(id).or_insert_with(|| Grab {
            target: id,
            origin: target.position(),
        });
        target.common_skills.deferred_death.get_or_insert_default();
    }
    /// 场景移除受体时撤销身份，避免稍后对复用同一 UID 的对象触发旧直击。
    pub(in crate::jobs) fn retain_targets(&mut self, scene: &[crate::action::Candidate]) {
        if self.poke.grabbed.is_none() && !self.spear.has_targets() {
            return;
        }
        let present = |key: u32| {
            scene
                .iter()
                .any(|c| c.network == Some([(key >> 16) as u16, key as u16]) && c.alive)
        };
        if self.poke.grabbed.is_some_and(|key| !present(key)) {
            self.poke.grabbed = None;
        }
        self.spear.retain(present);
    }
    /// 当前圆舞棍的唯一确认目标。
    pub(in crate::jobs) fn target(&self) -> Option<u32> {
        self.poke.grabbed
    }
    /// 怪物循环按身份检查多目标抓取，避免只处理第一名被刺中的目标。
    pub(in crate::jobs) fn holds(&self, r: &CharacterRuntime, key: u32) -> bool {
        self.target() == Some(key) || self.spear.offset(r, key, 0).is_some()
    }
    /// 供怪物和角色共用的偏移计算。
    fn offset(&self, r: &CharacterRuntime, key: u32, height: i32) -> Option<[i32; 3]> {
        self.poke
            .offset(r, key, height)
            .or_else(|| self.spear.offset(r, key, height))
    }
    /// 镜像水平距离，位置按实际物理坐标结算。
    pub(in crate::jobs) fn position(
        &self,
        r: &CharacterRuntime,
        key: u32,
        height: i32,
    ) -> Option<[i32; 3]> {
        let [dx, dy, dz] = self.offset(r, key, height)?;
        let [x, y, z] = r.position();
        Some([
            x + if GetDirection(&r.resources) == MovementDirection::Right {
                dx
            } else {
                -dx
            },
            y + dy,
            z + dz,
        ])
    }
    /// 两段翻转角度取 5D7BBA、5D7CB2 写入的浮点数。
    pub(in crate::jobs) fn pose(&self, r: &CharacterRuntime) -> Option<GrabPose> {
        let frame = r.resources.motions.motion_snapshot()?.frame;
        let rotation = match frame {
            6 => 2.1,
            7 => 1.04,
            _ => 0.,
        };
        self.poke.grabbed.map(|_| GrabPose {
            rotation,
            down: frame >= 6,
            landing: landing(r),
            release_facing: Some(GetDirection(&r.resources)),
            clear_status: None,
        })
    }
    /// 与怪物同步路径共用身份、偏移和释放参数，受体控制席负责状态九和落地通知。
    pub(in crate::jobs) fn sync(
        &mut self,
        r: &CharacterRuntime,
        target: &mut (impl crate::character::grab::GrabTarget + ?Sized),
        id: u32,
        map: &crate::world::CNRDMap,
        mut out: Option<&mut Vec<dnf_protocol::nudp::PeerMessage>>,
    ) -> Result<Option<CollisionBox>> {
        if !r.hp.dead
            && !target.runtime().hp.dead
            && let Some(offset) = self.offset(r, id, target.runtime().height)
        {
            let poke = self.poke.grabbed == Some(id);
            if !poke {
                self.attach_spear(id, target.runtime_mut());
            }
            let grips = if poke {
                &mut self.poke.grips
            } else {
                &mut self.spear.grips
            };
            let mut grip = grips.get(&id).copied();
            let arguments: &[i32] = if poke { &[] } else { &[0, 0] };
            Grab::maintain_with(&mut grip, target, id, arguments, out.as_deref_mut())?;
            if let Some(g) = grip {
                grips.insert(id, g);
            }
            if GetState(&target.runtime().action) == CharacterState::Down {
                Grab::follow(r, target.runtime_mut(), offset)?;
                if let Some(p) = self.pose(r) {
                    SetCustomRotate(&mut target.runtime_mut().resources.motions, p.rotation);
                    if p.down {
                        Grab::overturn(target.runtime_mut())?;
                    }
                }
            }
            return Ok(self.poke.direct(r, id));
        }
        let poke = self.poke.grips.remove(&id);
        let landing_point = poke.map(|_| landing(r));
        if let Some(g) = poke.or_else(|| self.spear.grips.remove(&id)) {
            SetCustomRotate(&mut target.runtime_mut().resources.motions, 0.);
            if poke.is_none()
                && target
                    .runtime_mut()
                    .common_skills
                    .deferred_death
                    .take()
                    .is_some_and(|d| d.pending)
                && IsMyControlObject(target.runtime())
            {
                target.runtime_mut().request_hp(0, true)?;
            }
            let dir = if landing_point.is_some() {
                GetDirection(&r.resources)
            } else {
                MovementDirection::Stopped
            };
            let release = Self::release_speed(landing_point.is_some());
            // 5D822B 没有攻击者。若职业仍拒绝抓取，5D82E8 只请求站立。
            let t = target.runtime_mut();
            if poke.is_none()
                && IsMyControlObject(t)
                && !t.hp.dead
                && GetState(&t.action) == CharacterState::Down
                && !Grab::eligible(t)
            {
                SetCustomDamageType(&mut t.resources.motions, None, t.resources.now_ms)?;
                AddSetStatePacketActiveObject(
                    &mut t.queue,
                    CharacterState::Standing,
                    vec![],
                    0,
                    true,
                );
            } else {
                g.release_at(map, dir, t, release, 1, landing_point)?;
            }
            if IsMyControlObject(target.runtime()) {
                target.apply_state_notification(out)?;
            }
        }
        Ok(None)
    }
    /// 本房间结束后旧组合身份不再有效。
    pub(super) fn drop_grips(&mut self) {
        self.poke.grips.clear();
        self.spear.grips.clear();
    }
}

impl BattleMage {
    /// 仅已确认的圆舞棍状态交给本次试探，技能内部继续核查是否仍能绑定。
    pub(in crate::jobs) fn bind_poke(&mut self, action: CharacterState, key: u32) -> Option<bool> {
        (action.job::<MageState>() == Some(MageState::PokeThrow)).then(|| self.poke.bind(key))
    }
    /// 5D80E0 仅煌龙偃月按受体暂存的致死请求等待解除。
    pub(in crate::jobs) fn holds_until_release(&self, r: &CharacterRuntime) -> bool {
        GetState(&r.action).job::<MageState>() == Some(MageState::DragonSpear)
    }
    /// 5D822B 角色和怪物同步路径使用相同的地面释放或长矛释放参数。
    fn release_speed(poke: bool) -> [i32; 3] {
        if poke { [1, 0, 100] } else { [1, 300, 300] }
    }
    /// 怪物场景根据当前单体圆舞棍目标选择释放参数。
    pub(in crate::jobs) fn grab_release(&self) -> [i32; 3] {
        Self::release_speed(self.target().is_some())
    }
}
