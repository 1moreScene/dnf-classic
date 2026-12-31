//! 6DFF98 抓轰炮只从背摔或抛投转入，使用普通施放时钟，无第二份消耗。
use crate::character::casting::args as cast_arg;
use crate::jobs::constants::fighter as skill_id;
use crate::global::animation::{CurrentAnimationProc, GetCustomAni};
use crate::global::motion::GetOppositeDirection;
use crate::global::object::{GetDirection, GetState, GetXPos, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetPower, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::jobs::fighter::GRAB_CANNON;
use crate::character::{
    action_entry::ActionEntryEnvironment, casting::Casting, state::CastingPhase,
};
use anyhow::ensure;

pub(super) struct Cannon {
    pub(super) target: u32,
    pub(super) size: i32,
    pub(super) wave: i32,
    pub(super) impact: bool,
    pub(super) spawned: bool,
    attack: crate::attack::AttackInfo,
    prepared: i32,
    switched: bool,
    hit: bool,
}

impl Holds {
    /// 6DFFD6…6E010D 依次写入普通施放参数、目标、来源技能与目标相对方向。
    pub(super) fn try_cannon(
        &self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        k: u32,
        position: [i32; 3],
    ) {
        let Some(s) = GetSkill(&r.skills, GRAB_CANNON).filter(|s| s.level > 0) else {
            return;
        };
        if !IsMyControlObject(r) || r.queue.pending.is_some() {
            return;
        }
        let x = GetXPos(r);
        let toward = if position[0] == x {
            GetDirection(&r.resources)
        } else if position[0] > x {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        };
        let args = vec![
            cast_arg::PREPARING,
            cast_arg::NORMAL,
            GRAB_CANNON,
            GetIntData(s, 0, Some(m)) + GetIntData(s, 1, Some(m)),
            GetIntData(s, 2, Some(m)),
            1,
            cast_arg::JUMP_ATTACK,
            cast_arg::JUMP_ATTACK,
            1000,
            1000,
            -1,
            k as i32,
            r.action.getCurrentSkillIndex(),
            GetOppositeDirection(toward) as i32,
        ];
        AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Casting, args, 4, true);
    }

    /// 6F6C7A 抓轰炮先确认背摔或抛投的来源、目标和方向，公共入口只接收前八项。
    pub(in crate::jobs::fighter) fn resolve_cannon(
        &self, r: &CharacterRuntime, args: &[i32], m: &mut SkillModifierChain,
    ) -> Result<Casting> {
        if args == [cast_arg::CASTING] {
            let c = self
                .cannon
                .as_ref()
                .context("missing GrabCannon preparation")?;
            ensure!(
                !c.impact
                    && r.casting
                        .is_some_and(|v| v.phase == CastingPhase::Preparing),
                "repeated GrabCannon release"
            );
            return Casting::resolve_job(r, args);
        }
        let &[
            cast_arg::PREPARING,
            cast_arg::NORMAL,
            GRAB_CANNON,
            prepare,
            release,
            1,
            cast_arg::JUMP_ATTACK,
            cast_arg::JUMP_ATTACK,
            1000,
            1000,
            -1,
            _,
            source @ (ID | THROW),
            0 | 1,
        ] = args
        else {
            anyhow::bail!("invalid GrabCannon preparation")
        };
        let skill = GetSkill(&r.skills, GRAB_CANNON)
            .filter(|s| s.level > 0)
            .context("missing GrabCannon")?;
        let delay = GetIntData(skill, 0, Some(m));
        ensure!(
            r.action.state.job::<FighterState>() == Some(TryGrab)
                && r.action.getCurrentSkillIndex() == source
                && prepare == delay + crate::global::skill::GetIntData(skill, 1, Some(m))
                && release == crate::global::skill::GetIntData(skill, 2, Some(m)),
            "invalid GrabCannon source"
        );
        ensure!(r.skills.skills.contains_key(&source), "missing GrabCannon source");
        Casting::resolve_job(r, &args[..8])
    }

    /// 6F6D3C…6F6E36 按原来源取技能列，提交时才切换朝向和实际主体。
    pub(in crate::jobs::fighter) fn enter_cannon(
        &mut self, r: &mut CharacterRuntime, mut e: ActionEntryRequest, resolved: Casting,
        m: &mut SkillModifierChain, w: &mut ObjectWorld,
    ) -> Result<()> {
        if resolved.phase == CastingPhase::Casting {
            resolved.apply(r, e)?;
            let c = self.cannon.as_mut().context("missing GrabCannon preparation")?;
            c.impact = true;
            r.action.current_attack_skill = GRAB_CANNON;
            r.resources.motions.attack = c.attack.clone();
            self.wave(r, m, w, 21012, None)?;
            return Ok(());
        }
        let [k, source, face] = e.arguments[11..].try_into()?;
        let delay = GetIntData(&r.skills.skills[&GRAB_CANNON], 0, Some(m));
        let size = grappler::level(r, m, GRAB_CANNON, if source == ID { 0 } else { 1 }).unwrap_or_default()
            * grappler::level(r, m, skill_id::SUPLEX_SUB_POWER_UP, 0).unwrap_or(100)
            / 100;
        let skill = &r.skills.skills[&source];
        let fixed = GetPower(skill, 0, Some(m));
        let percent = if source == ID {
            GetAttackBonusRate(skill, 2, Some(m))
        } else {
            100
        };
        let wave = GetPower(skill, if source == ID { 1 } else { 2 }, Some(m));
        let wave = grappler::power(r, m, wave, true, true, false);
        let fixed = grappler::power(r, m, fixed, false, true, false);
        let percent = if source == ID {
            grappler::power(r, m, percent, false, true, false)
        } else {
            percent
        };
        e.arguments.truncate(8);
        resolved.apply(r, e)?;
        crate::global::motion::SetCurrentDirection(if face == 0 {
            MovementDirection::Right
        } else {
            MovementDirection::Left
        }, &r.movement, &mut r.resources.facing);
        let res = &mut r.resources;
        res.install_attack_info(Some(self.attacks[&15]))?;
        basic::set_skill_damage(&mut res.motions.attack, percent, fixed)?;
        let body = GetCustomAni(&res.motions, 4).context("TryGrab motion")?;
        res.motions.setCurrentAnimation(Some(body))?;
        res.motions.restart(res.now_ms)?;
        CurrentAnimationProc(&mut res.motions, res.now_ms)?;
        self.cannon = Some(Cannon {
            target: k as u32,
            size,
            wave,
            impact: false,
            spawned: false,
            attack: res.motions.attack.clone(),
            prepared: delay * 1000 / r.movement.animation_rate,
            switched: false,
            hit: false,
        });
        Ok(())
    }

    /// 6E3168 仅在静态零列除以实际动画速度后切换到施法准备。
    pub(in super::super) fn cannon_tick(&mut self, r: &mut CharacterRuntime) -> Result<()> {
        if let Some(c) = &mut self.cannon {
            if r.hp.dead
                || GetState(&r.action) != CharacterState::Casting
                || r.casting.is_none_or(|s| s.skill != GRAB_CANNON)
            {
                self.cannon = None;
            } else if !c.impact && !c.switched && ChargeTime::elapsed(&r.resources) >= c.prepared {
                let res = &mut r.resources;
                let body = res
                    .motions
                    .body_motion(ActionMotion::ThrowPrepare, 1)
                    .context("GrabCannon prepare motion")?;
                res.motions.setCurrentAnimation(Some(body))?;
                res.motions.restart(res.now_ms)?;
                CurrentAnimationProc(&mut res.motions, res.now_ms)?;
                c.switched = true;
            }
        }
        Ok(())
    }

    /// 6F7052 唯一指定受体直击，禁止由被击判交重复触发。
    pub(in super::super) fn cannon_hit(&mut self, k: u32, remote: bool) -> bool {
        let Some(c) = &mut self.cannon else {
            return false;
        };
        if c.target != k || c.hit || (!c.impact && !remote) {
            return false;
        }
        c.hit = true;
        true
    }

    /// 6F6FFF、6F701F 的直击横坐标和高度与 21012 的创建点不同。
    pub(in super::super) fn cannon_point(
        &self,
        r: &CharacterRuntime,
        k: u32,
    ) -> Option<CollisionBox> {
        if self.cannon.as_ref()?.target != k {
            return None;
        }
        let [x, y, z] = point(r, [77, 0, 58]);
        Some(crate::global::attack::GetBoundRect(x, y, z))
    }
}

impl PlayerCharacter {
    /// 无需单体绑定的 4FAF50 也必须进入直接接触路径。
    pub(crate) fn fighter_direct_target(&self, id: [u16; 2]) -> bool {
        let Some(f) = self.profession.fighter() else { return false };
        f.suplex.holds.direct_target(id)
    }
}

impl Holds {
    /// 无单体绑定的抓轰炮、螺旋彗星落和地狱摇篮仍按本次命中身份判交。
    fn direct_target(&self, id: [u16; 2]) -> bool {
        let key = GetObjectId(id);
        self.cannon
            .as_ref()
            .is_some_and(|c| c.impact && c.target == key)
            || self.run.skill == SPIRE && self.run.impact && self.run.victims.contains_key(&key)
            || self.run.skill == CYCLONE
                && self.run.phase == CYCLONE_FINISH
                && self.run.impact
                && self.run.selected == Some(key)
    }
}
