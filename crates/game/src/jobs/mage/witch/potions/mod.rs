//! 7409F1、740ECD、740EF7 的实验结果跟随初次施法通知。出手及后继读取同一档位。
use crate::character::casting::args::{CAST, NORMAL, PREPARING};
use crate::jobs::constants::mage::{self as skill_id, FRIENDLY_JACK_FROST, ACID_CLOUD_SKILL};

use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel};
use crate::{
    character::{
        casting::Casting,
        movement::MovementDirection,
        runtime::CharacterRuntime,
        state::{CastingPhase, CharacterState},
    },
    jobs::{
        mage::{
            caster::Caster,
            spells::{Spells, Template},
        },
        player::{PlayerCharacter, PlayerEffects},
    },
    passive_object::{ObjectDefinition, ObjectWorld},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket, passive_network};
use dnf_pvf::Archive;
use std::{collections::BTreeMap, ops::Range};

/// 740BEA…740C7E 仅首次本机请求需要把实验结果追加到向量末尾，重试和观察席不消耗随机数。
pub(crate) fn prepare(r: &mut CharacterRuntime, modifier: &mut SkillModifierChain) -> Result<()> {
    let Some(q) = r
        .queue
        .unsent()
        .filter(|q| IsMyControlObject(r) && q.state == CharacterState::Casting)
    else {
        return Ok(());
    };
    let &[PREPARING, NORMAL, id, _, _, _, CAST, CAST] = q.arguments.as_slice() else {
        return Ok(());
    };
    let selected = match id {
        skill_id::PROVOCATION_DOLL if GetSkillLevel(&r.skills, skill_id::IMPROVED_SHURURU) > 0 => skill_id::IMPROVED_SHURURU,
        skill_id::ACID_CLOUD_SKILL | skill_id::LAVA_POTION => id,
        _ => return Ok(()),
    };
    let grade = super::experiment(r, selected, modifier)?;
    r.queue
        .pending
        .as_mut()
        .unwrap()
        .arguments
        .extend([1000, 1000, -1, 0, 0, grade]);
    Ok(())
}

pub(in crate::jobs::mage) const DOLL_GREAT_SUCCESS: u16 = 23038;
pub(in crate::jobs::mage) const DOLL_SUCCESS: u16 = 23039;

#[derive(Default)]
pub(in crate::jobs) struct Potions {
    grade: Option<(i32, u8)>,
    received: std::cell::Cell<bool>,
    layers: BTreeMap<(i32, u8), Range<usize>>,
    explosions: BTreeMap<u16, Template>,
}

impl Potions {
    /// 换房或开始下一次实验时清出上次 05 结果。已经生成的投掷物仍在各自实例中保留档位。
    pub(in crate::jobs) fn reset(&mut self) {
        self.grade = None;
        self.received.set(false);
    }

    /// 每次实验只有一份首对象。迟到的释放动作仍能读取档位，重复 15 即使换号也不再创建。
    pub(in crate::jobs::mage) fn can_receive(&self, skill: i32) -> bool {
        !self.received.get() && self.grade.is_some_and(|(id, _)| id == skill)
    }

    /// 仅在完整的对象工厂成功后核销。普通档位三沿用原 43 的声明流程。
    pub(in crate::jobs::mage) fn received(&self) {
        self.received.set(true);
    }
    /// 752390、752CCE 的空槽保留层序。贴图和动画由普通施法附层接口载入。
    pub(in crate::jobs) fn load(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        if self.explosions.is_empty() && GetSkillLevel(&r.skills, skill_id::IMPROVED_SHURURU) > 0 {
            for index in [DOLL_SUCCESS, DOLL_GREAT_SUCCESS] {
                self.explosions.insert(
                    index,
                    Template {
                        definition: ObjectDefinition::load(a, index.into())?.into(),
                        particle: None,
                    },
                );
            }
        }
        for (id, dir) in [(skill_id::ACID_CLOUD_SKILL, "acidcloud"), (skill_id::LAVA_POTION, "lavapotion")] {
            if GetSkillLevel(&r.skills, id) <= 0 {
                continue;
            }
            for (grade, kind) in [(0, "fail"), (1, "success"), (2, "great")] {
                if self.layers.contains_key(&(id, grade)) {
                    continue;
                }
                let first = effects.animations.len();
                let mut layers = if grade == 0 {
                    vec![format!("familiar/flash{kind}"), String::new()]
                } else {
                    vec![
                        format!("familiar/flash{kind}1"),
                        format!("familiar/flash{kind}2"),
                    ]
                };
                if id == skill_id::LAVA_POTION && grade == 0 {
                    layers.pop();
                }
                layers.push(format!("{dir}/{kind}_n"));
                layers.push(format!("{dir}/{kind}_d"));
                if id == skill_id::LAVA_POTION && grade != 1 {
                    if grade == 2 {
                        layers.push(format!("{dir}/great_n+"));
                    }
                    layers.push(format!("{dir}/{kind}1"));
                    layers.push(format!("{dir}/{kind}2"));
                }
                for (i, path) in layers.iter().enumerate().filter(|(_, n)| !n.is_empty()) {
                    Caster::load_layer(a, r, effects, path)?;
                    effects.animations.last_mut().unwrap().layer = i as i32 + 1;
                }
                self.layers
                    .insert((id, grade), first..effects.animations.len());
            }
        }
        Ok(())
    }

    /// 74E34D 的第十四项写入 +3970，752712 和 7531CB 仅对首个闪光层写入双轴翻转。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &CharacterRuntime,
        cast: Casting,
        args: &[i32],
        effects: &mut PlayerEffects,
    ) -> Result<()> {
        let id = cast.skill;
        let ready = cast.phase == CastingPhase::Preparing;
        if ready {
            self.reset();
            if id == skill_id::PROVOCATION_DOLL && GetSkillLevel(&r.skills, skill_id::IMPROVED_SHURURU) <= 0 {
                ensure!(args.len() == 8, "unexpected improved doll result");
                return Ok(());
            }
            ensure!(
                args.len() == 14
                    && args[8..13] == [1000, 1000, -1, 0, 0]
                    && (0..=2).contains(&args[13]),
                "invalid experiment cast"
            );
            self.grade = Some((id, args[13] as u8));
        }
        if id == skill_id::PROVOCATION_DOLL {
            return Ok(());
        }
        let range = self
            .layers
            .get(&(id, self.grade(id)?))
            .context("missing familiar layers")?
            .clone();
        if ready == (id == skill_id::LAVA_POTION) {
            for i in range.clone() {
                let e = &mut effects.animations[i];
                let offset = match (id, e.layer) {
                    (skill_id::ACID_CLOUD_SKILL, _) => [119, -240],
                    (skill_id::LAVA_POTION, 1) => [35, -80],
                    (skill_id::LAVA_POTION, 2) if self.grade(id)? != 0 => [40, -80],
                    _ => [0; 2],
                };
                PlayerEffects::start(std::slice::from_mut(e), r, 1., 0, offset)?;
            }
            effects.animations[range.start].animation.set_flip_type(3);
        } else if id == skill_id::LAVA_POTION {
            for e in &mut effects.animations[range] {
                e.attached = false;
            }
        }
        Ok(())
    }

    /// 75103A 未学习改良人偶时使用普通档位三，不按角色的当前职业替代技能等级。
    pub(in crate::jobs::mage) fn doll_grade(&self, r: &CharacterRuntime) -> Result<u8> {
        if GetSkillLevel(&r.skills, skill_id::IMPROVED_SHURURU) <= 0 {
            return Ok(3);
        }
        self.grade(skill_id::PROVOCATION_DOLL)
    }

    /// 仅允许当前施法读取该次实验结果，防止一次准备被打断后跨技能污染。
    pub(in crate::jobs::mage) fn grade(&self, id: i32) -> Result<u8> {
        self.grade
            .filter(|v| v.0 == id)
            .map(|v| v.1)
            .context("missing experiment result")
    }

    /// 752726…752954 与 753272…7532CD 均用 562690 读取等级行，保留原始 WORD 截断。
    pub(in crate::jobs::mage) fn payload(
        &self,
        r: &CharacterRuntime,
        id: i32,
        m: &mut SkillModifierChain,
    ) -> Result<Vec<u8>> {
        let grade = self.grade(id)?;
        let s = &r.skills.skills[&id];
        let mut out = Vec::new();
        if id == skill_id::ACID_CLOUD_SKILL {
            let bonus = GetSkill(&r.skills, FRIENDLY_JACK_FROST)
                .filter(|f| f.level > 0)
                .map_or(0, |f| GetLevelData(f, 4, f.level, Some(m)));
            for v in [
                GetLevelData(s, 0, s.level, Some(m)).wrapping_add(bonus),
                GetLevelData(s, 1, s.level, Some(m)),
                GetIntData(s, 10, Some(m)),
                GetIntData(s, 11, Some(m)),
                GetIntData(s, 12, Some(m)),
                GetLevelData(s, 2 + i32::from(grade), s.level, Some(m)),
                GetIntData(s, 13, Some(m)),
            ] {
                out.extend((v as u16).to_le_bytes());
            }
            out.push(grade);
            for column in 5..=8 {
                out.extend((GetLevelData(s, column, s.level, Some(m)) as u16).to_le_bytes());
            }
        } else {
            out.extend((GetLevelData(s, 2, s.level, Some(m)) as u16).to_le_bytes());
            out.push(grade);
        }
        Ok(out)
    }

    /// 752969、7532E7 的 +2CC 按面向展开相对偏移；两种创建的构造参数均为零。
    pub(in crate::jobs::mage) fn cast(
        &self,
        r: &mut CharacterRuntime,
        cast: Casting,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
        t: &Template,
    ) -> Result<()> {
        if cast.phase == CastingPhase::Preparing {
            if cast.skill == skill_id::LAVA_POTION {
                r.resources.play("THUNDERC_ATK_1");
            }
            return Ok(());
        }
        if cast.skill == skill_id::ACID_CLOUD_SKILL {
            r.resources.play("WZ_ACID_CLOUD");
        } else {
            r.resources.play("WZ_LAVA_POTION");
            r.resources.play("PRICK");
        }
        if !IsMyControlObject(r) {
            return Ok(());
        }
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let mut pos = r.position();
        if cast.skill == skill_id::ACID_CLOUD_SKILL {
            let s = &r.skills.skills[&ACID_CLOUD_SKILL];
            for (i, v) in pos.iter_mut().enumerate() {
                let offset = GetIntData(s, i as i32 + 7, Some(m));
                *v = v.wrapping_add(if i == 0 && !right { -offset } else { offset });
            }
        }
        Spells::stationary(
            t,
            r,
            world,
            0,
            pos,
            right.into(),
            &self.payload(r, cast.skill, m)?,
            m,
            None,
        )
    }
}

impl PlayerCharacter {
    /// 7D4710 仅成功和大成功会通过 4FA3A0 在来源角色名下创建物件。
    pub(crate) fn declare_doll_explosion(&self, grade: u32) {
        if !IsMyControlObject(&self.runtime) && matches!(grade, 1 | 2) {
            let count = &self.objects.doll_explosions[grade as usize - 1];
            count.set(count.get().saturating_add(1));
        }
    }
}

impl PlayerCharacter {
    /// 7D4710 把人偶命中位置交还原召唤者已装载的药瓶模板。
    pub(crate) fn explode_doll(&mut self, grade: u32, position: [i32; 3]) -> Result<()> {
        let Some(mage) = self.profession.mage() else {
            return Ok(());
        };
        mage.spells.potions.explode_doll(
            &self.runtime,
            &mut self.objects,
            &mut self.skill_environment.modifier,
            grade,
            position,
        )
    }
}

impl Potions {
    /// 562760、4D9B00 的两条路径都选择固定攻击力，范围另写一个 WORD。
    fn explosion_data(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        index: u16,
    ) -> Option<(i32, [u8; 2])> {
        let s = GetSkill(&r.skills, skill_id::IMPROVED_SHURURU).filter(|s| s.level > 0)?;
        let damage = GetPower(s, i32::from(index == DOLL_GREAT_SUCCESS), Some(m));
        let scale = if index == DOLL_SUCCESS {
            150
        } else {
            GetLevelData(s, 2, s.level, Some(m))
        };
        Some((damage, (scale as u16).to_le_bytes()))
    }

    /// 7D4710 由召唤来源发出 15h，方向四，位置取人偶命中高度中点。
    fn explode_doll(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        grade: u32,
        position: [i32; 3],
    ) -> Result<()> {
        let index = match grade {
            1 => DOLL_SUCCESS,
            2 => DOLL_GREAT_SUCCESS,
            _ => return Ok(()),
        };
        let Some((damage, data)) = self.explosion_data(r, m, index) else {
            return Ok(());
        };
        let Some(t) = self.explosions.get(&index) else {
            return Ok(());
        };
        Spells::stationary(
            t,
            r,
            world,
            damage,
            position,
            ObjectDirection::Neutral,
            &data,
            m,
            None,
        )
    }

    /// 接收席必须已成功交付 60010，校验档位、攻击力、范围与网络号后才消耗本次声明。
    pub(in crate::jobs) fn receive_doll_explosion(
        &self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: StationaryObjectPacket<2>,
        seat: u8,
    ) -> Result<bool> {
        let slot = match p.index {
            DOLL_SUCCESS => 0,
            DOLL_GREAT_SUCCESS => 1,
            _ => return Ok(false),
        };
        let count = world.doll_explosions[slot].get();
        if count == 0
            || IsMyControlObject(r)
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.direction != ObjectDirection::Neutral
            || world
                .instances
                .iter()
                .any(|o| o.peer_id == Some(p.identity))
            || !world.permits_creation(p.owner.map(crate::action::Key::Character), p.index.into())
            || self.explosion_data(r, m, p.index) != Some((p.parameter, p.data))
        {
            return Ok(false);
        }
        let Some(t) = self.explosions.get(&p.index) else {
            return Ok(false);
        };
        Spells::stationary(
            t,
            r,
            world,
            p.parameter,
            p.position.map(i32::from),
            p.direction,
            &p.data,
            m,
            Some(p.identity),
        )?;
        world.doll_explosions[slot].set(count - 1);
        Ok(true)
    }
}
