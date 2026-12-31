//! 6DFF98 抓轰炮只从背摔或抛投转入，使用普通施放时钟，无第二份消耗。
use crate::global::animation::{CurrentAnimationProc, GetCustomAni};
use crate::global::motion::GetOppositeDirection;
use crate::global::object::{GetDirection, GetState, GetXPos, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetPower, GetSkill};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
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
        let Some(s) = GetSkill(&r.skills, 55).filter(|s| s.level > 0) else {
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
            0,
            0,
            55,
            GetIntData(s, 0, Some(m)) + GetIntData(s, 1, Some(m)),
            GetIntData(s, 2, Some(m)),
            1,
            3,
            3,
            1000,
            1000,
            -1,
            k as i32,
            r.action.getCurrentSkillIndex(),
            GetOppositeDirection(toward) as i32,
        ];
        AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Casting, args, 4, true);
    }

    /// 6F6C7A 的扩展只在格斗家抓轰炮的 05 分派，不扩大其他普通施法的接收范围。
    pub(in crate::jobs) fn cannon_cast(
        &self,
        r: &CharacterRuntime,
        e: &ActionEntryRequest,
    ) -> bool {
        e.state == CharacterState::Casting
            && (matches!(e.arguments.as_slice(), [0, 0, 55, ..])
                || e.arguments == [1]
                    && r.casting
                        .is_some_and(|v| v.skill == 55 && v.item_style == 0))
    }

    /// 6F6D3C…6F6E36 分开读取背摔百分比与抛投固定伤害。6F6ECC 从公共准备进入释放。
    pub(in crate::jobs) fn enter_cannon(
        &mut self,
        r: &mut CharacterRuntime,
        mut e: ActionEntryRequest,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if e.arguments == [1] {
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
            Casting::enter_with_rate(r, e, 3, 1)?;
            let c = self.cannon.as_mut().unwrap();
            c.impact = true;
            r.action.current_attack_skill = 55;
            r.resources.motions.attack = c.attack.clone();
            self.wave(r, m, w, 21012, None)?;
            return Ok(());
        }
        let &[
            0,
            0,
            55,
            prepare,
            release,
            1,
            3,
            3,
            1000,
            1000,
            -1,
            k,
            source @ (ID | THROW),
            face @ (0 | 1),
        ] = e.arguments.as_slice()
        else {
            anyhow::bail!("invalid GrabCannon preparation")
        };
        let skill = GetSkill(&r.skills, 55)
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
        let size = grappler::level(r, m, 55, if source == ID { 0 } else { 1 }).unwrap_or_default()
            * grappler::level(r, m, 22, 0).unwrap_or(100)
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
        Casting::enter_with_rate(r, e, 3, 1)?;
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
                || r.casting.is_none_or(|s| s.skill != 55)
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
        let Some(f) = &self.fighter else { return false };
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
                && self.run.phase == 2
                && self.run.impact
                && self.run.selected == Some(key)
    }
}
