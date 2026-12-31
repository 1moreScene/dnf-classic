//! 6DB0A0 选敌、6F1D67 换位与 6E0D7D 命中反馈。05 发送位移，实际接触仍走 13。
use crate::character::movement_control::RateSource;
use crate::global::animation::CurrentAnimationProc;
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, GetZPos, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill};
use super::*;
use crate::{
    character::action_entry::ActionEntryEnvironment,
    collision::CollisionBox,
    numeric::truncate_i32,
    random::next_time_random,
    world::CNRDMap,
};

type Id = [u16; 2];
const KICK: &str = "character/fighter/effect/animation/lightningdancekick1.ani";

/// 起脚后 05 的首项按追击次数递增，最大值来自技能数据。
pub(super) const INITIAL_KICK: i32 = 0;

pub(super) struct Dance {
    attack: u32,
    layer: usize,
    hit: [EffectClip; 3],
    moves: [EffectClip; 4],
    origin: [i32; 3],
    last: Option<[i32; 2]>,
    release: Option<[i32; 3]>,
    deadline: i32,
    phase: i32,
    limit: i32,
    radius: i32,
    current: Option<Id>,
    recent: Vec<Id>,
    accepted: bool,
    angle: f32,
    destination: Option<(Id, i32)>,
}

/// 6DB17F 先取按场景顺序第一次见到的对象；都已命中时选上次命中最早且非当前的对象。
fn select(
    recent: &[Id],
    current: Option<Id>,
    candidates: impl Iterator<Item = (Id, [i32; 3])>,
) -> Option<(Id, [i32; 3])> {
    let mut best = recent.len();
    let mut choice = None;
    for (id, pos) in candidates {
        if current == Some(id) {
            continue;
        }
        let Some(i) = recent.iter().position(|n| *n == id) else {
            return Some((id, pos));
        };
        if i < best {
            choice = Some((id, pos));
            best = i;
        }
    }
    choice
}

impl Dance {
    /// 6F1E48 的两个缓存都使用相同脚本。只为实际挂接的一层注册绘制槽。
    pub(super) fn load(
        pvf: &Archive,
        effects: &mut Vec<EffectAnimation>,
        first: usize,
        now: i32,
        attack: u32,
    ) -> Result<Self> {
        let clip = |name: &'static str| EffectClip::load(pvf, name);
        Ok(Self {
            attack,
            layer: layers(pvf, effects, now, first, &[KICK], &[1])?,
            hit: [
                clip("character/fighter/effect/animation/lightningdancehit1.ani")?,
                clip("character/fighter/effect/animation/lightningdancehit2.ani")?,
                clip("character/fighter/effect/animation/lightningdancehit3.ani")?,
            ],
            moves: [
                clip("character/fighter/effect/animation/lightningdancemove1.ani")?,
                clip("character/fighter/effect/animation/lightningdancemove2.ani")?,
                clip("character/fighter/effect/animation/lightningdancemove3.ani")?,
                clip("character/fighter/effect/animation/lightningdancemove4.ani")?,
            ],
            origin: [0; 3],
            last: None,
            release: None,
            deadline: 0,
            phase: INITIAL_KICK,
            limit: 0,
            radius: 0,
            current: None,
            recent: Vec::new(),
            accepted: false,
            angle: 0.,
            destination: None,
        })
    }

    /// 51CC50 从当前场景的双标识查目标，注销后按无目标分支处理。
    pub(super) fn bind(&mut self, args: &[i32], world: &ObjectWorld) {
        self.destination = if let [_, _, _, a, b] = args {
            world.action_scene().iter().find_map(|c| {
                let id = c.network?;
                (c.alive && id.map(i32::from) == [*a, *b]).then_some((id, c.position[0]))
            })
        } else {
            None
        };
    }

    /// 6E19E0 的端点修正和 DD117C 距离分档均作用于屏幕投影，角度改在动画实例上。
    fn trail(
        &mut self,
        r: &mut CharacterRuntime,
        mut start: [i32; 3],
        from_empty: bool,
        to_empty: bool,
        world: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        let mut end = r.position();
        if start == end {
            return Ok(());
        }
        let side = if start[0] < end[0] { 20 } else { -20 };
        start[0] = start[0].wrapping_sub(side);
        end[0] = end[0].wrapping_add(side);
        start[2] += if from_empty { 20 } else { 50 };
        end[2] += if to_empty { 20 } else { 50 };
        let dx = f64::from(end[0]) - f64::from(start[0]);
        let dy = f64::from(end[1]) - f64::from(end[2]) - f64::from(start[1]) + f64::from(start[2]);
        let distance = truncate_i32(dx.hypot(dy));
        let slot = [70, 150, 230].partition_point(|&d| distance >= d);
        self.angle = crate::global::math::Atan2(dy, dx) as f32;
        let mut effect = self.moves[slot].CreateDrawOnlyObject(r.resources.now_ms, start, true)?;
        effect.animation.rotation -= self.angle;
        world.push(effect);
        r.resources.play("R_LIGHTNING_DANCE");
        Ok(())
    }

    /// 6F1D67..6F2314。只在零段安装 ATK。其余段保留技能攻击，按奇偶切换脚位。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        req: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        world: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        let phase = match req.arguments.as_slice() {
            [INITIAL_KICK] => INITIAL_KICK,
            [n, _, _] | [n, _, _, _, _]
                if GetState(&r.action) == req.state && *n == self.phase + 1 && *n <= self.limit =>
            {
                *n
            }
            _ => anyhow::bail!("invalid LightningDance phase"),
        };
        let mut motion = if phase % 2 == 0 {
            ActionMotion::NormalAttack
        } else {
            ActionMotion::Extra
        };
        let mut index = 3;
        let old = r.position();
        let from_empty = self.current.is_none();
        if phase != INITIAL_KICK {
            for v in &req.arguments[3..] {
                u16::try_from(*v)?;
            }
            let x = req.arguments[1];
            self.last = Some([old[0], old[1]]);
            self.release = None;
            let bound = self.destination.take();
            self.current = bound.map(|(id, _)| id);
            let right = if let Some((_, tx)) = bound {
                x < tx
            } else {
                motion = ActionMotion::Waiting;
                index = 0;
                x >= old[0]
            };
            crate::global::motion::SetCurrentDirection(if right {
                Direction::Right
            } else {
                Direction::Left
            }, &r.movement, &mut r.resources.facing);
            for (axis, &pos) in r.physics.axes.iter_mut().zip(&req.arguments[1..3]) {
                axis.position = pos as f32;
            }
            r.physics.axes[2].position = 0.;
        }
        r.character
            .begin_common_entry(GetState(&r.action), &mut r.resources);
        r.action.begin_common_entry(&mut r.resources);
        let body = r
            .resources
            .motions
            .body_motion(motion, index)
            .context("missing LightningDance body")?;
        r.resources.motions.setCurrentAnimation(Some(body))?;
        self.phase = phase;
        self.accepted = false;
        let duration = if phase == INITIAL_KICK {
            let s = GetSkill(&r.skills, DANCE)
                .filter(|s| s.level > 0)
                .context("missing LightningDance")?;
            self.limit = GetLevelData(s, 0, s.level, Some(m));
            self.radius = GetIntData(s, 0, Some(m));
            self.recent.clear();
            self.current = None;
            self.angle = 0.;
            self.last = None;
            self.release = None;
            self.origin = old;
            r.resources.install_attack_info(Some(self.attack))?;
            SetCurrentAttackBonusRate(
                &mut r.resources.motions.attack,
                GetAttackBonusRate(s, 1, Some(m)).wrapping_sub(100),
            );
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            r.movement
                .SetStaticSpeedInfo([RateSource::Movement as i32, RateSource::Attack as i32], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
            basic::directions(r, [Direction::Stopped; 2])?;
            r.resources.play("FT_LIGHTNING_DANCE");
            r.resources.motions.body_duration(motion, index)?
        } else {
            r.setEnableAttackBox(false);
            r.resources
                .motions
                .change_speed(r.resources.animation_percent, r.resources.now_ms)?;
            r.resources.motions.hit_history.reset_for_attack();
            let n = next_time_random(None, &mut r.damage.random.borrow_mut(), &mut r.damage.clock)
                % 100;
            self.trail(r, old, from_empty, self.current.is_none(), world)?;
            r.resources.play("R_FT_KICK_LOW");
            GetUniformVelocity(30., 60., n as i32, 100)
        };
        self.deadline = duration * 1000 / r.resources.attributes.attack_speed.max(1);
        basic::finish_motion(r, req)?;
        if phase == INITIAL_KICK {
            fx.attach_melee_range(r, 1., [0; 2], self.layer..self.layer + 1)?;
        } else if self.current.is_some() {
            r.resources.motions.seek_frame(2, r.resources.now_ms)?;
            CurrentAnimationProc(&mut r.resources.motions, r.resources.now_ms)?;
        }
        Ok(())
    }

    /// 6E0D7D 首段仅首次接触生成图形。6E0EFA 每次接触（含 STUCK）都更新选敌顺序。
    pub(super) fn contact(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        id: Id,
        pos: [i32; 3],
    ) -> Result<()> {
        if GetState(&r.action).job::<State>() != Some(State::LightningDance)
            || (self.phase > INITIAL_KICK && self.current != Some(id))
        {
            return Ok(());
        }
        let show = self.phase != INITIAL_KICK || self.current.is_none();
        if self.phase == INITIAL_KICK {
            self.current = Some(id);
            self.deadline = elapsed(r) + r.resources.motions.attack.hit_integer + 30;
        }
        self.accepted = true;
        self.recent.retain(|v| *v != id);
        self.recent.push(id);
        r.setEnableDamageBox(false);
        if !show {
            return Ok(());
        }
        for (i, clip) in self.hit.iter().enumerate() {
            let mut hit = clip.CreateDrawOnlyObject(
                r.resources.now_ms,
                [pos[0], pos[1] + 1, GetZPos(r) + 32],
                true,
            )?;
            if i == 0 {
                hit.animation.set_flip_type(5);
            } else {
                hit.animation.rotation -= self.angle;
            }
            world.effects.push(hit);
        }
        Ok(())
    }

    /// 6F21F5 用两个开启的检查标志交由 4FAF50。05 只绑定目标，13 只允许对应目标一次。
    pub(super) fn pending(&self, r: &CharacterRuntime, id: Id) -> bool {
        GetState(&r.action).job::<State>() == Some(State::LightningDance)
            && self.phase > INITIAL_KICK
            && self.current == Some(id)
            && !self.accepted
    }

    /// 6F2138..6F21D0 构造点接触，普通攻击框在第二段起不再参与。
    pub(super) fn direct(&mut self, r: &CharacterRuntime, id: Id) -> Option<CollisionBox> {
        if !IsMyControlObject(r) || !self.pending(r, id) {
            return None;
        }
        self.accepted = true;
        let [x, y, z] = r.position();
        let side = if GetDirection(&r.resources) == Direction::Right {
            64
        } else {
            -64
        };
        Some(CollisionBox::from_bounds([
            x.wrapping_add(side),
            y,
            z + if self.phase % 2 == 0 { 90 } else { 31 },
            0,
            0,
            0,
        ]))
    }

    /// 接收端只确认同一段的首次直击，伤害数据由现有接触入口处理。
    pub(super) fn receive(&mut self, r: &CharacterRuntime, id: Id) -> bool {
        if IsMyControlObject(r) || !self.pending(r, id) {
            return false;
        }
        self.accepted = true;
        true
    }

    /// 6EC776..6EC8E6 只在控制者到达动作时限后扫描场景。无新目标时交替回跳与重新选取。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        world: &ObjectWorld,
        map: Option<&CNRDMap>,
    ) {
        // 6E8DBF 两端每帧重申，短时防御事件先到期也不能在途中开启普通碰撞。
        if !self.recent.is_empty() {
            r.setEnableDamageBox(false);
        }
        if self.phase > INITIAL_KICK {
            r.setEnableAttackBox(false);
        }
        if let Some(map) = map
            && self.release.is_none()
        {
            self.release = Some(crate::global::motion::MoveToNearMovablePos(map, r.collision_footprint(),
                r.floating_height,
                self.origin,
                200,
            ));
        }
        if !IsMyControlObject(r) || elapsed(r) < self.deadline {
            return;
        }
        if self.phase >= self.limit || self.phase == INITIAL_KICK && self.recent.is_empty() {
            finish(r);
            return;
        }
        let Some(owner) = r.network_identity else {
            finish(r);
            return;
        };
        let [x, y, _] = r.position();
        let candidates = world.wave_targets(owner, r.position(), self.radius, self.radius, false);
        let best = select(
            &self.recent,
            self.current,
            candidates
                .into_iter()
                .filter(|(c, _)| !world.target_camouflaged(c.key))
                .filter_map(|(c, _)| Some((c.network?, c.position))),
        );
        if let Some(([a, b], [tx, ty, _])) = best {
            let pos = tx.wrapping_add(if x < tx { -64 } else { 64 });
            next(r, vec![self.phase + 1, pos, ty, a.into(), b.into()], 0);
        } else if self.current.is_none() {
            finish(r);
        } else {
            let [tx, ty] = self.last.unwrap_or_else(|| {
                let side = if GetDirection(&r.resources) == Direction::Right {
                    -1
                } else {
                    1
                };
                let width = map.map_or(i32::MAX, |m| m.tiles.len() as i32 * 224);
                [(x + side * (self.radius / 2)).clamp(0, width), y]
            });
            next(r, vec![self.phase + 1, tx, ty], 0);
        }
    }

    /// 6ED6B9 退出技能才恢复两项开关。4A6770 修正落点后，正常待机获得静态列 2 的短时保护。
    pub(super) fn leave(
        &mut self,
        r: &mut CharacterRuntime,
        state: CharacterState,
        modifier: &mut SkillModifierChain,
        world: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        r.setEnableAttackBox(true);
        r.setEnableDamageBox(true);
        let start = r.position();
        if let Some(pos) = self.release.take() {
            for (axis, v) in r.physics.axes.iter_mut().zip(pos) {
                axis.position = v as f32;
            }
            self.trail(r, start, self.current.is_none(), false, world)?;
        }
        self.current = None;
        self.destination = None;
        self.recent.clear();
        self.accepted = false;
        self.phase = INITIAL_KICK;
        if state == CharacterState::Standing && !r.hp.dead {
            let duration = crate::global::skill::GetIntData(GetSkill(&r.skills, DANCE).context("missing LightningDance")?, 2, Some(modifier));
            r.start_defense_event(DefenseEvent::DisableDamageBox, duration)?;
        }
        Ok(())
    }
}
