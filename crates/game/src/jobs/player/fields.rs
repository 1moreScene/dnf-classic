//! 场景按需创建一次活动对象快照。每个来源在同一处登记预判与推进，按原先的先后次序交付。
use super::{PlayerCharacter, Profession};
use crate::{
    action::Identity,
    character::{
        equipment_effects::{AuraActor, AuraChanges},
        movement::MovementDirection,
        pull::PullActor,
    },
    global::object::GetDirection,
};

type Pulls = Vec<(Identity, [i32; 2])>;

struct PullSource {
    needs_targets: fn(&PlayerCharacter) -> bool,
    advance: fn(&mut PlayerCharacter, i32, &[PullActor], &mut Pulls),
}

/// 5AC550 的范围牵引和 5AC9A0 的单次接触共用目标快照。炮体和蓝拳接触可在原动作结束后继续。
const PULLS: &[PullSource] = &[
    PullSource {
        needs_targets: |p| {
            p.gunner_actions
                .at_launcher
                .as_ref()
                .is_some_and(|gun| gun.has_pulls(&p.objects.instances))
        },
        advance: |p, now, actors, output| {
            if let Some(gun) = &p.gunner_actions.at_launcher {
                gun.collect_pulls(&mut p.objects.instances, now, actors, output);
            }
        },
    },
    PullSource {
        needs_targets: |p| {
            p.priest_actions
                .monk
                .as_ref()
                .is_some_and(|m| m.pull.is_some() || !m.contacts.is_empty())
        },
        advance: |p, now, actors, output| {
            let Some(monk) = &mut p.priest_actions.monk else {
                return;
            };
            monk.contacts.advance(now, actors, output);
            if let Some(field) = &mut monk.pull
                && let Some(a) = actors
                    .iter()
                    .find(|a| Some(a.point.identity) == p.runtime.network_identity)
            {
                // 5ABE35 按当帧面向投影局部偏移，不能把取反后的值留到下一帧。
                let local = field.offset[0];
                if GetDirection(&p.runtime.resources) == MovementDirection::Left {
                    field.offset[0] = -local;
                }
                field.advance(now, a.point, actors, output);
                field.offset[0] = local;
            }
        },
    },
    PullSource {
        needs_targets: |p| {
            p.priest_actions.crusader_attacks.is_some() && p.objects.has_deflect_pull()
        },
        advance: |p, now, actors, output| {
            if p.priest_actions.crusader_attacks.is_some() {
                p.objects.collect_deflect_pulls(now, actors, output);
            }
        },
    },
    PullSource {
        needs_targets: |p| p.objects.has_black_hole_pull(),
        advance: |p, now, actors, output| p.objects.collect_black_hole_pulls(now, actors, output),
    },
    PullSource {
        needs_targets: PlayerCharacter::has_device_pull,
        advance: |p, now, actors, output| {
            if let Some(mage) = p.profession.mage_mut() {
                mage.devices
                    .pull(now, &p.runtime, &mut p.objects, actors, output);
            }
        },
    },
    PullSource {
        needs_targets: PlayerCharacter::charging_strongest,
        advance: |p, now, actors, output| {
            if let Some(f) = p.profession.fighter_mut() {
                f.strongest.pull(now, &p.runtime, actors, output);
            }
        },
    },
    PullSource {
        needs_targets: PlayerCharacter::charging_stand_alone,
        advance: |p, now, actors, output| {
            if let Profession::Swordman(s) = &mut p.profession
                && s.techniques.charging_stand_alone(&p.runtime)
                && let Some(a) = actors
                    .iter()
                    .find(|a| Some(a.point.identity) == p.runtime.network_identity)
            {
                s.techniques.scan_stand_alone(
                    &p.runtime,
                    &mut p.skill_environment.modifier,
                    a.point,
                    actors,
                    now,
                    output,
                );
            }
        },
    },
];

struct SkillAura {
    needs_targets: fn(&PlayerCharacter) -> bool,
    advance: fn(&mut PlayerCharacter, i32, AuraActor, &[AuraActor], &mut AuraChanges),
}

/// 578320 的角色光环检查与推进顺序。受体保存的生命源泉也可在其他职业身上生效。
const SKILL_AURAS: &[SkillAura] = &[
    SkillAura {
        needs_targets: |p| p.gunner_actions.active_radar(&p.runtime.skills).is_some(),
        advance: |p, now, owner, actors, changes| {
            p.gunner_actions.advance_auras(
                &p.runtime,
                &mut p.skill_environment,
                now,
                owner,
                actors,
                changes,
            );
        },
    },
    SkillAura {
        needs_targets: |p| {
            p.runtime.fountain_aura().is_some() || p.priest_actions.has_faith(&p.runtime)
        },
        advance: |p, now, owner, actors, changes| {
            p.priest_actions.advance_auras(
                &mut p.runtime,
                &mut p.skill_environment.modifier,
                now,
                owner,
                actors,
                changes,
            );
        },
    },
    SkillAura {
        needs_targets: PlayerCharacter::charging_strongest,
        advance: |p, now, owner, actors, changes| {
            if let Some(f) = p.profession.fighter_mut() {
                f.strongest.scan(&p.runtime, now, owner, actors, changes);
            }
        },
    },
    SkillAura {
        needs_targets: |p| {
            p.swordman_aura_needs_kinds()
                || p.runtime
                    .common_skills
                    .active(crate::jobs::swordman::buff::DOT_AREA)
                || matches!(&p.profession, Profession::Swordman(s) if s.has_dark_aura(&p.runtime))
        },
        advance: |p, now, owner, actors, changes| {
            if let Profession::Swordman(s) = &mut p.profession {
                s.advance_auras(
                    &mut p.runtime,
                    &mut p.skill_environment,
                    now,
                    owner,
                    actors,
                    changes,
                );
            }
        },
    },
];

impl PlayerCharacter {
    /// 首个有活动来源的角色就能请求全场快照，空闲帧不分配候选表。
    pub(crate) fn needs_pull_targets(&self) -> bool {
        PULLS.iter().any(|source| (source.needs_targets)(self))
    }

    /// 所有施放者先收集再投递位移。预判只控制建表，不重查物件表或改变残余接触的清理顺序。
    pub(crate) fn collect_pulls(&mut self, now: i32, actors: &[PullActor], output: &mut Pulls) {
        for source in PULLS {
            (source.advance)(self, now, actors, output);
        }
    }

    /// 6A2800、6AA850 仅驱魔场地需要怪物模板和 APC 分档。
    pub(crate) fn needs_field_target_kinds(&self) -> bool {
        self.priest_actions.exorcist.is_some() && self.objects.needs_field_target_kinds()
    }

    /// 波动眼和沼泽的分类需求也会触发光环预判。
    fn swordman_aura_needs_kinds(&self) -> bool {
        matches!(&self.profession, Profession::Swordman(s) if s.techniques.needs_aura_target_kinds(&self.runtime))
    }

    /// 5C9A10 读取攻击速度光环中目标的怪物类别和标签。
    pub(crate) fn needs_aura_target_kinds(&self) -> bool {
        self.needs_field_target_kinds()
            || self.charging_strongest()
            || self.swordman_aura_needs_kinds()
    }

    /// 角色、受体、召唤物和场地物件共用房间活动对象列表，后三类由战斗层分别推进。
    pub fn has_auras(&self) -> bool {
        SKILL_AURAS
            .iter()
            .any(|source| (source.needs_targets)(self))
            || self.needs_field_target_kinds()
            || self.awakening_recipient.is_some()
            || self.runtime.has_baekho()
            || self.robotics(self.runtime.resources.now_ms).is_some()
            || (self.profession.mage().is_some()
                && crate::jobs::mage::summoner::Summoning::has_aura(&self.runtime))
            || self.gunner_actions.needs_robotics(&self.objects)
            || self.objects.has_object_auras()
    }

    /// 死亡或等级变化仍需清理雷达等来源的旧受体，不在推进前按有效等级再次截断。
    pub(crate) fn advance_skill_auras(
        &mut self,
        now: i32,
        owner: AuraActor,
        actors: &[AuraActor],
        changes: &mut AuraChanges,
    ) {
        for source in SKILL_AURAS {
            (source.advance)(self, now, owner, actors, changes);
        }
    }
}
