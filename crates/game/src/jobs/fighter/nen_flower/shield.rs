//! 乱舞千叶花 6D9320、6E1BF0、6E1FD0。护盾计时和本击减伤相互独立。
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetLevelData, GetSkill};
use super::*;
use crate::character::runtime_resources::ActionOutput;

pub(in crate::jobs) const ID: i32 = 72;

pub(in crate::jobs) struct Shield {
    layer: usize,
    bombs: [EffectClip; 2],
    start: Option<i32>,
    visual: i32,
    blocked: bool,
    shorten: bool,
}

/// 6DD956 失去被动时停用护盾，重新装备和等级变化重新读取有效技能列。
fn interval(r: &CharacterRuntime, m: &mut SkillModifierChain) -> i32 {
    GetSkill(&r.skills, ID)
        .filter(|s| s.level > 0)
        .map_or(0, |s| GetLevelData(s, 0, s.level, Some(m)))
}

impl Shield {
    /// 6D9473…6D95C5 和 6E1CBD…6E1D99 分别缓存角色附层和不随动作离场的碎裂图形。
    pub(super) fn load(
        pvf: &Archive,
        effects: &mut Vec<EffectAnimation>,
        start: usize,
        now: i32,
    ) -> Result<Self> {
        let layer = effects.len() - start;
        load_pair(
            pvf,
            effects,
            [
                "character/fighter/effect/animation/nenshield/bloom1.ani",
                "character/fighter/effect/animation/nenshield/bloom2.ani",
            ],
            now,
        )?;
        load_pair(
            pvf,
            effects,
            [
                "character/fighter/effect/animation/nenshield/stay1.ani",
                "character/fighter/effect/animation/nenshield/stay2.ani",
            ],
            now,
        )?;
        Ok(Self {
            layer,
            bombs: [
                EffectClip::load(
                    pvf,
                    "character/fighter/effect/animation/nenshield/bomb1.ani",
                )?,
                EffectClip::load(
                    pvf,
                    "character/fighter/effect/animation/nenshield/bomb2.ani",
                )?,
            ],
            start: None,
            visual: 0,
            blocked: false,
            shorten: false,
        })
    }
    /// 离开地图只释放旧场景附层标记与本击记录；下一帧按剩余回复时间重建视觉。
    pub(super) fn reset(&mut self) {
        self.blocked = false;
        self.shorten = false;
        self.visual = -1;
    }

    /// 6D93D4 只有阶段改变才重建前后层和 23 号声道，独立动画速度固定为 100。
    fn draw(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects, stage: i32) -> Result<()> {
        if stage == self.visual {
            return Ok(());
        }
        for i in self.layer..self.layer + 4 {
            if let Some(layer) = fx.melee_layer_mut(i) {
                layer.attached = false;
            }
        }
        if self.visual == 2 {
            r.resources.outputs.push(ActionOutput::StopSoundGroup(23));
        }
        self.visual = stage;
        if stage > 0 {
            let first = self.layer + 2 * (stage as usize - 1);
            for i in first..first + 2 {
                fx.attach_persistent_melee(r, i)?;
                fx.melee_layer_mut(i)
                    .context("missing NenShield layer")?
                    .animation
                    .setSpeedRate(100., r.resources.now_ms)?;
            }
            if stage == 2 {
                r.resources
                    .outputs
                    .push(ActionOutput::StatusLoop("NEN_SHIELD_LOOP".into(), 23));
            }
        }
        Ok(())
    }

    /// 6D935B 仅角色控制端发出恢复事件；观察席在 1A 到达前保留最后一百毫秒的阶段。
    pub(super) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        fx: &mut PlayerEffects,
        queue: &mut Vec<PeerMessage>,
    ) -> Result<()> {
        let cd = interval(r, m);
        if cd <= 0 || r.hp.dead {
            return self.draw(r, fx, 0);
        }
        let now = r.resources.now_ms;
        if IsMyControlObject(r) && self.start.is_some_and(|t| now.wrapping_sub(t) >= cd) {
            self.start = None;
            if let Some(identity) = r.network_identity {
                queue.push(
                    SkillEffectPacket {
                        identity,
                        skill: ID as u8,
                        data: [1],
                    }
                    .message(),
                );
            }
        }
        let stage = match self.start {
            None => 2,
            Some(t) if now.wrapping_sub(t) >= cd - 100 => 1,
            _ => 0,
        };
        self.draw(r, fx, stage)
    }

    /// 6E1C55 重复碎裂通知不能重启冷却或重复生成两份独立图形。
    fn break_shield(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        self.start = Some(r.resources.now_ms);
        self.draw(r, fx, 0)?;
        for clip in &self.bombs {
            w.effects.push(clip.CreateDrawOnlyObject(
                r.resources.now_ms,
                r.position(),
                GetDirection(&r.resources) == MovementDirection::Right,
            )?);
        }
        r.resources.play("NEN_SHIELD_DMG");
        r.resources.play("NEN_SHIELD_SCATTER");
        Ok(())
    }

    /// 6D8B30 保留原防御类别，仅将本击的百分比置零，之后的普通命中不继承。
    pub(in crate::jobs) fn blocked(&self) -> bool {
        self.blocked
    }
    /// 6D8B00 仅对应本次状态三的受击请求设置恢复修正。
    pub(in crate::jobs) fn after_hit(&mut self, r: &CharacterRuntime) {
        if std::mem::take(&mut self.blocked) {
            self.shorten = r
                .queue
                .pending
                .as_ref()
                .is_some_and(|p| p.state == CharacterState::Damage)
        }
    }
    /// 6F6129 在 4CA562 生成基础硬直之后按第二列千分比缩短一次。
    pub(in crate::jobs) fn after_entry(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
    ) {
        if std::mem::take(&mut self.shorten)
            && GetState(&r.action) == CharacterState::Damage
            && let Some(s) = GetSkill(&r.skills, ID)
        {
            let reduce = GetLevelData(s, 1, s.level, Some(m)) as f32 * 0.001;
            r.damage.knockback_duration_ms =
                truncate_i32(f64::from(r.damage.knockback_duration_ms) * (1. - f64::from(reduce)));
        }
    }
}

impl PlayerCharacter {
    /// 6E200D…6E21FC 对非 STUCK、有实际攻击且可受击的首次接触，在防御取样前建立临时能力。
    pub(in crate::jobs) fn try_nen_shield(
        &mut self,
        hit: crate::combat::character_hit::DefenseHit<'_>,
    ) -> Result<()> {
        let Some(f) = &mut self.fighter else {
            return Ok(());
        };
        let f = &mut f.flower;
        let r = &mut self.runtime;
        let m = &mut self.skill_environment.modifier;
        f.shield.blocked = false;
        if hit.stuck
            || !hit.attack.has_damage()
            || f.shield.start.is_some()
            || !r.can_receive_checked_hit()
            || interval(r, m) <= 0
        {
            return Ok(());
        }
        f.shield
            .break_shield(r, &mut self.effects, &mut self.objects)?;
        f.shield.blocked = true;
        if IsMyControlObject(r)
            && let Some(identity) = r.network_identity
        {
            f.notifications.push(
                SkillEffectPacket {
                    identity,
                    skill: ID as u8,
                    data: [0],
                }
                .message(),
            );
        }
        let s = &r.skills.skills[&ID];
        let duration = GetLevelData(s, 2, s.level, Some(m));
        let changes = [(3, 1, false), (4, 12, true), (5, 11, true)]
            .into_iter()
            .map(|(column, kind, percent)| crate::global::status::CreateChangeStatus(
                kind,
                percent,
                GetLevelData(s, column, s.level, Some(m)) as f32
                    * if percent { 0.1 } else { 1. },
            ))
            .collect();
        r.common_skills
            .timed_changes(ID, r.resources.now_ms, duration, changes);
        Ok(())
    }

    /// 6E22F2 只改变破裂与就绪状态；远端增益由原 13 受击回调安装。
    pub(in crate::jobs) fn receive_nen_shield(&mut self, p: SkillEffectPacket<1>) -> Result<bool> {
        let Some(f) = &mut self.fighter else {
            return Ok(false);
        };
        let shield = &mut f.flower.shield;
        let r = &mut self.runtime;
        if IsMyControlObject(r)
            || r.hp.dead
            || Some(p.identity) != r.network_identity
            || i32::from(p.skill) != ID
            || p.data[0] > 1
            || interval(r, &mut self.skill_environment.modifier) <= 0
        {
            return Ok(false);
        }
        if p.data[0] == 1 {
            if shield.start.take().is_some() {
                shield.draw(r, &mut self.effects, 2)?;
            }
        } else if shield.start.is_none() {
            shield.break_shield(r, &mut self.effects, &mut self.objects)?;
        }
        Ok(true)
    }
}
