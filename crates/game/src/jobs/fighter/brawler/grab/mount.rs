//! 6EF67A 的状态 27。普通连击通过重入状态换拳，狂 · 霸王拳在同一状态内切换动作。
use crate::character::movement_control::RateSource;
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackPower};
use crate::global::motion::GetOppositeDirection;
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetPower};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;

impl BrawlerGrab {
    /// 直击与倒地姿势只属于已确认的伏虎，擒月炎有独立爆炸对象。
    pub(super) fn mounted(&self) -> bool {
        matches!(
            self.run.stage,
            Stage::Ride
                | Stage::Punch
                | Stage::Finish
                | Stage::CrazyStart
                | Stage::CrazyPunch
                | Stage::CrazyFinish
        )
    }

    /// 6EFAFA 按被抓者倒地末帧的图像定位，左向镜像横坐标。空图像跳过定位。
    fn seat(&mut self, r: &mut CharacterRuntime) {
        if let Some((position, facing, dx)) = self.run.initial {
            self.run.mounted_dx = dx;
            crate::global::motion::SetCurrentDirection(GetOppositeDirection(facing), &r.movement, &mut r.resources.facing);
            self.track_target(r, position);
        }
    }

    /// 6E8197…6E81CB 按当前受体坐标加首次算出的有符号偏移。受体被推移时施放者仍坐在其上。
    pub(in crate::jobs) fn track_target(&self, r: &mut CharacterRuntime, [x, y, _]: [i32; 3]) {
        if self.target().is_none() || !self.mounted() {
            return;
        }
        let dx = self.run.initial.map_or(0, |(_, facing, dx)| {
            if facing == MovementDirection::Right {
                dx
            } else {
                -dx
            }
        });
        for (axis, v) in r.physics.axes.iter_mut().zip([x + dx, y + 1, 0]) {
            axis.position = v as f32;
        }
    }

    /// 旁观端可能先收到另一角色的确认，待双方活动对象齐备再取一次实际倒地测量。
    pub(in crate::jobs::fighter::throw) fn track_character(
        &mut self,
        r: &mut CharacterRuntime,
        key: u32,
        target: &CharacterRuntime,
    ) {
        if self.target() != Some(key) || !self.needs_living_target() {
            return;
        }
        if target.hp.dead {
            self.lost(key);
            return;
        }
        if self.mounted()
            && self.run.initial.is_none()
            && let Some(dx) = target.resources.motions.mount_offset()
        {
            self.run.initial = Some((target.position(), GetDirection(&target.resources), dx));
            self.seat(r);
        } else {
            self.track_target(r, target.position());
        }
    }

    /// 6EF67A、6EFCAA 的状态参数分别指定起手、受体身份和派生。拳数和保护时间由 SKL 静态列决定。
    pub(super) fn enter_mount(
        &mut self,
        r: &mut CharacterRuntime,
        req: ActionEntryRequest,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        let start = req.arguments[0] == 0;
        let crazy = req.arguments[2] == 1;
        let skill = if crazy { CRAZY } else { RIDE };
        let motion = if start {
            self.run.crazy = Some(crazy);
            self.run.limit = GetIntData(&r.skills.skills[&skill], 0, Some(m));
            self.run.protect = GetIntData(&r.skills.skills[&RIDE], 1, Some(m));
            if crazy {
                self.run.stage = Stage::CrazyStart;
                31
            } else {
                self.run.stage = Stage::Ride;
                8
            }
        } else {
            self.run.punches += 1;
            self.run.next_punch = true;
            if self.run.punches == self.run.limit {
                self.run.stage = Stage::Finish;
                40
            } else {
                self.run.stage = Stage::Punch;
                self.run.pending = IsMyControlObject(r);
                if self.run.punches % 2 == 1 { 9 } else { 10 }
            }
        };
        basic::begin_motion(r, motion, if crazy { self.crazy } else { self.mount })?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo([RateSource::Attack as i32, RateSource::Attack as i32], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [MovementDirection::Stopped; 2])?;
        if start {
            self.run.origin = r.position();
            self.seat(r);
        }
        r.action.current_attack_skill = skill;
        if !crazy {
            r.resources.motions.attack.hit_wav = r.resources.weapon_sound(3);
        }
        SetCurrentAttackBonusRate(
            &mut r.resources.motions.attack,
            GetAttackBonusRate(&r.skills.skills[&skill], 0, Some(m)) - 100,
        );
        if start {
            if crazy {
                r.resources.play("FT_CRAZY_VOLCAN");
            }
            r.resources.play("RIDE");
            r.resources.play("FT_MOUNTAIN");
        } else {
            r.resources.play("R_FT_MOUNTAIN_ATK");
        }
        basic::finish_motion(r, req)?;
        if crazy {
            fx.attach_melee_range(r, 1., [0; 2], self.layer + 4..self.layer + 5)?;
        }
        Ok(())
    }

    /// 6E7A0E 每拳先重装攻击副本。终结拳只写入两项固定攻击，反算出的百分比另供 21025。
    pub(super) fn crazy_hit(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let last = self.run.stage == Stage::CrazyFinish;
        let shake = if self.run.stage == Stage::CrazyPunch {
            [3, 100]
        } else {
            [10, 300]
        };
        r.resources.play(if last { "CV_GET" } else { "CV_HIT" });
        w.outputs.push((
            0,
            r.position(),
            GetDirection(&r.resources) == MovementDirection::Right,
            Command::Shake(shake),
        ));
        r.resources.play("R_FT_MOUNTAIN_ATK");
        r.resources.install_attack_info(Some(self.crazy))?;
        if last {
            SetCurrentAttackPower(
                &mut r.resources.motions.attack,
                (GetPower(&r.skills.skills[&RIDE], 1, Some(m))
                    + GetPower(&r.skills.skills[&CRAZY], 2, Some(m))) as f32,
            );
        } else {
            let power = self.crazy_power(r, m, false).0;
            SetCurrentAttackBonusRate(&mut r.resources.motions.attack, power);
        }
        if IsMyControlObject(r) {
            self.create(
                r,
                m,
                w,
                Self::punch_object(self.run.punches, self.run.limit),
            )?;
            self.run.pending = true;
        }
        self.run.punches += 1;
        self.run.next_punch = false;
        Ok(())
    }

    /// 6E791E…6E8197 以主体帧和一次性出拳标记推进，6EA391…6EA737 的普通终结拳单独等待第三帧。
    pub(super) fn advance_mount(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        frame: i32,
        finished: bool,
    ) -> Result<bool> {
        if self.run.selected.is_none() {
            return Ok(true);
        }
        match self.run.stage {
            Stage::Ride | Stage::Punch => {
                if std::mem::take(&mut self.run.next_punch) {
                    self.shake(r, w, RIDE);
                }
                if finished && IsMyControlObject(r) {
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        CharacterState::for_job(Mount),
                        vec![1, 65535, 0],
                        0,
                        true,
                    );
                }
            }
            Stage::Finish => {
                if !self.run.ending_effect {
                    self.run.ending_effect = true;
                    w.effects.push(self.ending.CreateDrawOnlyObject(
                        r.resources.now_ms,
                        r.position(),
                        GetDirection(&r.resources) == MovementDirection::Right,
                    )?);
                }
                if !finished && frame >= 3 && std::mem::take(&mut self.run.next_punch) {
                    self.shake(r, w, RIDE);
                    if IsMyControlObject(r) {
                        self.create(r, m, w, 21024)?;
                        self.run.pending = true;
                    }
                }
                return Ok(finished);
            }
            Stage::CrazyStart => {
                if frame >= 6 && self.run.punches == 0 {
                    self.crazy_hit(r, m, w)?;
                } else if finished {
                    fx.clear_phase();
                    self.run.stage = Stage::CrazyPunch;
                    self.run.next_punch = true;
                    r.resources.play("CV_ATK");
                    basic::select_extra_motion(r, 32)?;
                }
            }
            Stage::CrazyPunch => {
                if self.run.punches + 1 >= self.run.limit {
                    self.run.stage = Stage::CrazyFinish;
                    basic::select_extra_motion(r, 34)?;
                    fx.attach_melee_range(r, 1., [0; 2], self.layer + 5..self.layer + 6)?;
                } else if self.run.next_punch && frame >= 0 {
                    self.crazy_hit(r, m, w)?;
                } else if finished {
                    r.resources.play("CV_ATK");
                    self.run.next_punch = true;
                    basic::select_extra_motion(r, if self.run.punches % 2 == 1 { 32 } else { 33 })?;
                }
            }
            Stage::CrazyFinish => {
                if frame >= 4 && self.run.punches + 1 == self.run.limit {
                    self.crazy_hit(r, m, w)?;
                } else if finished {
                    fx.clear_phase();
                    return Ok(true);
                }
            }
            _ => {}
        }
        Ok(false)
    }
}
