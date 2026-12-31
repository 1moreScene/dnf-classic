//! 6E33A3、6E36ED 和 659D70。雷本身是场景 ANI，只有捶中时生成的 21028 带 ATK。
use crate::global::animation::{
    GetCurrentFrameIndex, GetFrameStartTime, SetAnimationCurrentTimeByFrame,
};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill};
use super::*;
use crate::random::interpolate_curve;

/// 6E3421 的首参区分抛雷和捶地，捶地次数另计。
pub(super) const THROW_MINES: i32 = 0;
const POUND: i32 = 1;

struct Shell {
    registration: u64,
    start: i32,
    from: [i32; 3],
    to: [i32; 3],
    landed: bool,
    right: bool,
}

pub(super) struct Mine {
    explosion: Arc<ObjectDefinition>,
    mine: EffectClip,
    dust: EffectClip,
    pound: EffectClip,
    shells: Vec<Shell>,
    origin: [i32; 3],
    right: bool,
    count: i32,
    pounds: usize,
    fired: bool,
    received: i32,
    abort: bool,
}

impl Mine {
    /// 6D9F02 抛出时向前移动镜头，捶地阶段固定偏移。
    pub(super) fn camera(&self, r: &CharacterRuntime) -> [i32; 3] {
        let ms = r.resources.GetStateTimer();
        let dx = if self.pounds == 0 {
            GetUniformVelocity(0., 200., ms, 500)
        } else {
            200
        };
        let mut position = r.position();
        position[0] += if self.right { dx } else { -dx };
        position
    }
    /// 6FC640 的抛物线主体和 6FC913、6E377B 的两份独立尘土。
    pub(super) fn load(pvf: &Archive) -> Result<Self> {
        Ok(Self {
            explosion: Arc::new(ObjectDefinition::load(pvf, VENOM.into())?),
            mine: EffectClip::load(
                pvf,
                "character/fighter/effect/animation/venommine/venommine.ani",
            )?,
            dust: EffectClip::load(
                pvf,
                "character/fighter/effect/animation/venommine/venomminedust.ani",
            )?,
            pound: EffectClip::load(
                pvf,
                "character/fighter/effect/animation/venommine/venomminepounddust.ani",
            )?,
            shells: Vec::new(),
            origin: [0; 3],
            right: false,
            count: 0,
            pounds: 0,
            fired: false,
            received: 0,
            abort: false,
        })
    }

    /// 6F7F7B 首段的第二个 DWORD 是次数，6F8052 重复捶地只带一个 DWORD。
    pub(super) fn enter(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        entry: &ActionEntryRequest,
    ) -> Result<usize> {
        let s = GetSkill(&r.skills, MINE)
            .filter(|s| s.level > 0)
            .context("unlearned VenomMine")?;
        self.fired = false;
        match entry.arguments.as_slice() {
            // 6E3421、6E3650 对零次仍播放抛投，跳过雷体和后续捶地。
            &[THROW_MINES, n] if n >= 0 && n == GetLevelData(s, 1, s.level, Some(m)) => {
                self.count = n;
                self.pounds = 0;
                self.origin = r.position();
                self.right = GetDirection(&r.resources) == Direction::Right;
                self.received = 0;
                Ok(37)
            }
            [POUND] if GetState(&r.action) == entry.state && self.pounds < self.count as usize => {
                self.pounds += 1;
                Ok(38)
            }
            _ => anyhow::bail!("invalid VenomMine phase"),
        }
    }

    /// 6E3499 先按面向加第一枚的距离，再逐枚加静态列 1。
    fn point(&self, r: &CharacterRuntime, m: &mut SkillModifierChain, i: i32) -> [i32; 3] {
        let s = &r.skills.skills[&MINE];
        let dx = GetIntData(s, 0, Some(m)) + GetIntData(s, 1, Some(m)) * i;
        [
            self.origin[0] + if self.right { dx } else { -dx },
            self.origin[1],
            self.origin[2],
        ]
    }

    /// 6FC740 前两帧从第 1 帧起点作水平线性插值。高度分为减速上升和加速落下两段。
    pub(super) fn flight(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        quality: usize,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        for shell in &mut self.shells {
            let Some(effect) = w
                .effects
                .iter_mut()
                .find(|a| a.registration == shell.registration)
            else {
                continue;
            };
            if self.abort {
                SetAnimationCurrentTimeByFrame(&mut effect.animation, 2, now)?;
                continue;
            }
            if shell.landed {
                continue;
            }
            let age =
                (now.wrapping_sub(shell.start) - GetFrameStartTime(&effect.animation, 1)).max(0);
            for k in 0..2 {
                effect.position[k] =
                    GetUniformVelocity(shell.from[k] as f32, shell.to[k] as f32, age, 240 + 320);
            }
            let top = shell.from[2] as f32 + 32.;
            effect.position[2] = truncate_i32(if age < 240 {
                interpolate_curve(shell.from[2] as f32, top, age, 240, true)
            } else {
                interpolate_curve(top, shell.to[2] as f32, age - 240, 320, false)
            });
            if effect.position[2] <= 0 {
                shell.landed = true;
                let pos = effect.position;
                r.resources.play("VM_MINE");
                if quality > 1 {
                    w.effects
                        .push(self.dust.CreateDrawOnlyObject(now, pos, shell.right)?);
                }
            }
        }
        if self.abort {
            self.shells.clear();
            self.abort = false;
        }
        Ok(())
    }

    /// 6E33CD 在第 3 帧一次抛出所有雷。6E36FB 各次只使一枚 ANI 跳至帧 2，跳帧不能重复生成 OBJ。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let Some(body) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        if !self.fired && self.pounds == 0 && GetCurrentFrameIndex(&body) >= 3 {
            self.fired = true;
            self.origin = r.position();
            let [x, y, z] = self.origin;
            let from = [x + if self.right { 29 } else { -29 }, y, z + 67];
            r.resources.play("VM_THROW");
            for i in 0..self.count {
                let to = self.point(r, m, i);
                let fx = self.mine.CreateDrawOnlyObject(now, from, self.right)?;
                self.shells.push(Shell {
                    registration: fx.registration,
                    start: now,
                    from,
                    to,
                    landed: false,
                    right: self.right,
                });
                w.effects.push(fx);
            }
        }
        if self.pounds != 0 && !self.fired && GetCurrentFrameIndex(&body) >= 2 {
            self.fired = true;
            r.resources.play("VM_PUNCH");
            let i = self.pounds - 1;
            if let Some(shell) = self.shells.get(i)
                && let Some(fx) = w
                    .effects
                    .iter_mut()
                    .find(|a| a.registration == shell.registration)
            {
                SetAnimationCurrentTimeByFrame(&mut fx.animation, 2, now)?;
                let pos = fx.position;
                let [x, y, z] = r.position();
                let pound = [x + if self.right { 56 } else { -56 }, y, z];
                w.effects
                    .push(self.pound.CreateDrawOnlyObject(now, pound, self.right)?);
                if let Some(shake) = r.skills.skills[&MINE].shake_screen(-1) {
                    w.outputs
                        .push((0, pound, self.right, Command::Shake(shake)));
                }
                if IsMyControlObject(r)
                    && w.permits_creation(r.network_identity.map(Key::Character), VENOM.into())
                {
                    let p = packet(r, VENOM, 0, [pos[0], pos[1], 0], self.right);
                    self.spawn(r, w, m, p, false)?;
                }
            }
        }
        if body.finished {
            if self.pounds < self.count as usize {
                next(r, GetState(&r.action), vec![POUND]);
            } else {
                next(r, CharacterState::Standing, vec![]);
            }
        }
        Ok(())
    }

    /// 659D70 在来源绑定时按当前有效等级生成独立 ATK，技能 65 只作用于中毒量。
    pub(super) fn spawn(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: StationaryObjectPacket<0>,
        peer: bool,
    ) -> Result<bool> {
        if GetState(&r.action).job::<State>() != Some(State::VenomMine)
            || self.pounds == 0
            || p.parameter != 0
            || p.direction.initial_right() != self.right
            || p.position[2] != 0
            || self.received >= self.pounds as i32
            || self.received >= self.count
        {
            return Ok(false);
        }
        let Some(s) = GetSkill(&r.skills, MINE).filter(|s| s.level > 0) else {
            return Ok(false);
        };
        // 动画速度很高时第一枚可能仍在飞行，不能要求 X 已经到达落点。
        let goal = self.point(r, m, self.received);
        let start = self.origin[0] + if self.right { 29 } else { -29 };
        if i32::from(p.position[1]) != goal[1]
            || !(start.min(goal[0])..=start.max(goal[0])).contains(&i32::from(p.position[0]))
        {
            return Ok(false);
        }
        let mut attack = self
            .explosion
            .attack
            .clone()
            .context("missing VenomExplosion ATK")?;
        SetCurrentAttackBonusRate(&mut attack, GetAttackBonusRate(s, 0, Some(m)) - 100);
        let power = GetPower(s, 4, Some(m));
        attack.active_status[0] = poison(
            GetAttackBonusRate(s, 2, Some(m)) as f32,
            GetAttackBonusRate(s, 5, Some(m)),
            GetAttackBonusRate(s, 3, Some(m)),
            poison_damage(r, m, power),
        );
        let obj = stationary(r, w, &self.explosion, p, Vec::new(), peer)?;
        obj.attack = Some(attack);
        self.received += 1;
        Ok(true)
    }

    /// 离开状态时只撤销本次雷，其他来源的独立动画由各自时钟推进。
    pub(super) fn clear(&mut self) {
        self.abort = true;
        self.count = 0;
        self.pounds = 0;
    }

    /// 旧房间的动画注册号不能被下一个场景复用。
    pub(super) fn reset(&mut self) {
        self.shells.clear();
        self.clear();
        self.abort = false;
    }
}
