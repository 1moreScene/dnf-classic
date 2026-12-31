//! 7127E2、724A2E、71F3EB、7079C0。每个方向是一次独立的 05 状态进入。
use crate::character::movement_control::RateSource;
use crate::global::animation::{GetCurrentFrameIndex, SetfRotateAngle};
use crate::global::input::IsDownKey;
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::passive_object::{
    ContactHistory, GraphicObject, GraphicReference, NativeHit, projectile_direction,
};

crate::character::state::numeric_substate!(ShotPhase, Start, {
    Start = 0,
    Shoot = 1,
    End = 2
});

pub(super) struct Multi {
    phase: ShotPhase,
    dir: usize,
    count: i32,
    maximum: i32,
    radius: i32,
    delay: i32,
    fired: bool,
    pub(super) received: bool,
    history: ContactHistory,
}

/// 7127E2…712D37 起手、方向射击、收招分别选择 CHR 40、41 到 44 和 45。
pub(super) fn enter(
    current: &mut Option<Multi>,
    r: &mut CharacterRuntime,
    e: ActionEntryRequest,
    m: &mut SkillModifierChain,
    w: &mut ObjectWorld,
    gun: &Gunner,
) -> Result<()> {
    let s = GetSkill(&r.skills, MULTI)
        .filter(|s| s.level > 0)
        .context("multi head shot unlearned")?;
    let Some((&raw, args)) = e.arguments.split_first() else {
        anyhow::bail!("invalid multi head shot phase");
    };
    let slot = match (ShotPhase::from_native(raw), args) {
        (ShotPhase::Start, []) => {
            ensure!(
                crate::global::skill::GetIntData(s, super::multi_column(gun.ammo.kind), Some(m)) > 0,
                "multi head shot weapon"
            );
            *current = Some(Multi {
                phase: ShotPhase::Start,
                dir: 1,
                count: 0,
                maximum: 0,
                radius: 0,
                delay: GetIntData(s, 0, Some(m)),
                fired: false,
                received: false,
                history: ContactHistory::default(),
            });
            40
        }
        (ShotPhase::Shoot, [dir @ 0..=3]) => {
            let h = current
                .as_mut()
                .filter(|h| matches!(h.phase, ShotPhase::Start | ShotPhase::Shoot))
                .context("multi head shot sequence")?;
            if h.phase == ShotPhase::Start {
                // 712872…7128B4 首方向已经成立，按此时枪型保存上限。724B42 仅用它限制续发。
                h.maximum = GetIntData(s, super::multi_column(gun.ammo.kind), Some(m));
                h.radius = GetIntData(s, 1, Some(m)) / 2;
            } else {
                ensure!(h.count < h.maximum, "multi head shot exhausted");
            }
            h.count += 1;
            h.phase = ShotPhase::Shoot;
            h.dir = *dir as usize;
            h.fired = false;
            h.received = false;
            if IsMyControlObject(r)
                && m.ai.is_none()
                && let Some(shake) = s.shake_screen(-1)
            {
                w.outputs.push((
                    0,
                    r.position(),
                    GetDirection(&r.resources) == Direction::Right,
                    crate::action::Command::Shake(shake),
                ));
            }
            41 + h.dir
        }
        (ShotPhase::End, []) => {
            let h = current
                .as_mut()
                .filter(|h| h.phase == ShotPhase::Shoot)
                .context("multi head shot end")?;
            h.phase = ShotPhase::End;
            45
        }
        _ => anyhow::bail!("invalid multi head shot parameters"),
    };
    basic::begin_extra(r, slot, None)?;
    CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
    basic::directions(r, [Direction::Stopped; 2])?;
    r.action.SetZAccel(
        crate::character::state::GravityMode::WeightAdjusted,
        0,
        &mut r.physics,
        &mut r.resources,
    )?;
    r.movement
        .SetStaticSpeedInfo([RateSource::Attack as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
    basic::finish_motion(r, e)?;
    if slot == 40 || slot == 45 {
        r.resources.play(if gun.ammo.kind == GunnerWeapon::Bowgun {
            "BOWGUN_ROTATE"
        } else {
            "GUN_ROTATE"
        });
    }
    Ok(())
}
impl Multi {
    /// 远端动画可能晚一帧，05 的合法性只校验阶段、方向和静态弹数上限。
    pub(super) fn accepts(&self, args: &[i32]) -> bool {
        let Some((&raw, rest)) = args.split_first() else { return false };
        match (ShotPhase::from_native(raw), rest) {
            (ShotPhase::Shoot, [0..=3]) => self.phase == ShotPhase::Start || self.phase == ShotPhase::Shoot && self.count < self.maximum,
            (ShotPhase::End, []) => self.phase == ShotPhase::Shoot,
            _ => false,
        }
    }

    /// 每个射击动作只有一份 15 发射事件。接收者不重新选择目标。
    pub(super) fn can_receive(&self) -> bool {
        self.phase == ShotPhase::Shoot && !self.received
    }

    /// 6FDE90 和 724A2E…724CB4。左右优先并按面向换算；未按方向只在起手结束时默认朝前。
    pub(super) fn process(
        &self,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        res: &mut CharacterResources,
    ) -> Result<bool> {
        let motion = res
            .motions
            .motion_snapshot()
            .context("multi head shot motion")?;
        let state = CharacterState::for_job(GunnerState::MultiHeadShot);
        let direction = [2, 3, 0, 1]
            .into_iter()
            .find(|&k| IsDownKey(input.checker, k, true))
            .map(|k| match k {
                2 | 3 => i32::from((k == 3) == (GetDirection(res) == Direction::Right)),
                _ => k + 2,
            });
        match self.phase {
            ShotPhase::Start if motion.finished
                || (direction.is_some()
                    && res.attributes.attack_speed > 0
                    && ChargeTime::elapsed(res)
                        >= self.delay * 1000 / res.attributes.attack_speed) =>
            {
                Ok(AddSetStatePacketActiveObject(
                    queue,
                    state,
                    vec![ShotPhase::Shoot.native_code(), direction.unwrap_or(1)],
                    1,
                    true,
                ))
            }
            ShotPhase::Shoot if self.count < self.maximum
                && GetCurrentFrameIndex(&motion) >= 3
                && direction.is_some() =>
            {
                Ok(AddSetStatePacketActiveObject(
                    queue,
                    state,
                    vec![ShotPhase::Shoot.native_code(), direction.unwrap()],
                    1,
                    true,
                ))
            }
            ShotPhase::Shoot if motion.finished => Ok(AddSetStatePacketActiveObject(queue, state, vec![ShotPhase::End.native_code()], 0, true)),
            ShotPhase::End if motion.finished => {
                Ok(AddSetStatePacketActiveObject(queue, CharacterState::Standing, vec![], 0, true))
            }
            _ => Ok(false),
        }
    }

    /// 7079C0…707CA8。先以原生平面距离和高度取活动对象，近距跳过方向门，再按累计命中和 HP 排序。
    fn contacts(
        &self,
        r: &mut CharacterRuntime,
        w: &ObjectWorld,
        m: &mut SkillModifierChain,
    ) -> Vec<NativeHit> {
        let Some(owner) = r.network_identity else {
            return Vec::new();
        };
        let s = &r.skills.skills[&MULTI];
        let center = r.position();
        let right = GetDirection(&r.resources) == Direction::Right;
        let height = GetIntData(s, 2, Some(m));
        // 707A14…707A41 取本发的完整扇角，有符号除二后才与 707B82 的夹角比较。
        let half = GetIntData(s, 3, Some(m)) / 2;
        let axis = [180, 0, 270, 90][self.dir];
        let mut targets = w.wave_targets(owner, center, self.radius, height, false);
        targets.retain(|(c, _)| {
            if crate::global::motion::GetDistanceObject(center, c.position, false) <= 70 {
                return true;
            }
            let angle = projectile_direction(center, c.position);
            let facing = if right { angle } else { 180 - angle };
            // 707B54…707B85 左向先镜像角度，只做一次 360 减法，不能提前把镜像值归一化。
            let delta = (axis - facing).abs();
            let difference = if delta > 180 { 360 - delta } else { delta };
            difference <= half
        });
        targets.reverse();
        targets.sort_by_key(|(c, _)| {
            (
                self.history.count(c.network.unwrap()),
                std::cmp::Reverse(c.hp),
            )
        });
        let count = 1 + usize::from(
            ((r.damage.random_value() % 100) as i32) < GetLevelData(s, 1, s.level, Some(m)),
        );
        targets
            .into_iter()
            .take(count)
            .map(|(c, h)| {
                let [x, y, z] = c.position;
                NativeHit {
                    target: c.key,
                    contact: crate::collision::CollisionBox::from_bounds([
                        x + if right { 15 } else { -15 },
                        y,
                        z + h - 10,
                        0,
                        0,
                        0,
                    ]),
                    flags: [1, 1],
                }
            })
            .collect()
    }

    /// 71F458…71F8A0 按实际朝向绑定枪焰层；DD4724 与 DD4A2C 分开记录男女坐标、弧度和前后关系。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        gun: &Gunner,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if self.phase != ShotPhase::Shoot
            || self.fired
            || !r
                .resources
                .motions
                .motion_snapshot()
                .is_some_and(|v| GetCurrentFrameIndex(&v) >= 2)
        {
            return Ok(());
        }
        self.fired = true;
        let now = r.resources.now_ms;
        let pos = r.position();
        let right = GetDirection(&r.resources) == Direction::Right;
        let mut range = gun.rapid.range.CreatePooledObject(now, pos, right)?;
        range.ground = true;
        range.scale = self.radius as f32 * 0.008;
        SetfRotateAngle(&mut range.animation, [1.57, -1.57, 0., 3.14][self.dir]);
        w.effects.push(range);
        let i = self.dir;
        let (offset, angle, reverse, before) = if gun.female {
            (
                [[-57, 0, 87], [66, 0, 95], [-35, 0, 116], [40, 0, 53]][i],
                [0., 0., 0.528, -0.55][i],
                matches!(i, 0 | 2),
                false,
            )
        } else {
            (
                [[-89, 0, 107], [80, 0, 108], [15, 0, 116], [63, 0, 80]][i],
                [0.174, 0., 1.7, -0.436][i],
                i == 0,
                i == 2,
            )
        };
        let point = [
            pos[0] + if right { offset[0] } else { -offset[0] },
            pos[1] + offset[1],
            pos[2] + offset[2],
        ];
        let reference = r.network_identity.map(|id| GraphicReference {
            object: GraphicObject::Network(id),
            before,
        });
        let mut flash = gun
            .rapid
            .multi
            .referenced(now, point, right != reverse, reference)?;
        SetfRotateAngle(&mut flash.animation, angle);
        w.effects.push(flash);
        discharge(gun, fx, w, r, point, Some(i))?;
        r.resources.play("MULTI_HEADSHOT");
        if IsMyControlObject(r) {
            let start = w.instances.len();
            emit(r, w, m, gun, [pos[0], pos[1], pos[2] + 100], MULTI)?;
            if w.instances.len() > start {
                let targets = self.contacts(r, w, m);
                w.instances[start].bind_multiple_contacts(targets, self.history.clone());
            }
        }
        Ok(())
    }
}
