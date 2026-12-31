//! 781ED0、78E647、796E08。无双波的吸附由范围模块驱动，出手段只消费参数里的权重。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::{
    GetCurrentFrameIndex, IsEnd, ProcAnimation, SetAnimationCurrentTimeByFrame,
};
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetSkill, GetSkillLevel};
use super::*;
use crate::{
    character::{
        equipment_effects::{AuraActor, scan_due},
        pull::{PullActor, PullField},
    },
    combat::target_kind::TargetKind,
    jobs::{
        common::CommonSkills,
        swordman::{SwordmanInputState, buff::DOT_AREA},
    },
    passive_object::StationaryCreation,
};

use crate::jobs::constants::swordman::STAND_ALONE_WAVE as SKILL;
const FLOOR: &str = "standalonewave/floor";
const CHARGE: &str = "standalonewave/charge1";
const EYE: &str = "standalonewave/charge2";

#[derive(Default)]
pub(super) struct StandAloneWave {
    sizes: [f32; 2],
    pull: Option<PullField>,
    pub(super) minimum: i32,
    pub(super) weight: i32,
    eye_count: i32,
    last: Option<i32>,
    swung: bool,
    emitted: bool,
}

/// 781ED0 不只检查技能等级，必须同时有杀意波动和足够的类别 10h 叠层。
pub(super) fn ready(
    common: &CommonSkills,
    skills: &SkillCollection,
    modifier: &mut SkillModifierChain,
) -> bool {
    common.active(DOT_AREA)
        // 7819CA 先用 +670 取 53 的当前等级，再遍历已持有的附加对象。
        && GetSkillLevel(skills, super::asura::MIND_FLASH) > 0
        && GetSkill(skills, SKILL).is_some_and(|s| {
            s.level > 0 && common.mind_flash_count() >= GetIntData(s, 14, Some(modifier))
        })
}

/// 781D70 与 783362 共用目标类型优先级。无双波只排除非敌方和死亡目标，不剔除固定物件。
fn total_weight(owner: AuraActor, actors: &[PullActor], values: &mut Values<'_>) -> i32 {
    let radius = values.fixed(SKILL, 3) / 2;
    actors
        .iter()
        .filter(|a| {
            !a.point.excluded
                && a.point.team != owner.team
                && crate::global::motion::GetDistanceObject(owner.position, a.point.position, false) <= radius
        })
        .map(|a| match a.kind {
            TargetKind::Normal => 1,
            TargetKind::Champion => values.fixed(SKILL, 5),
            TargetKind::Special => values.fixed(SKILL, 6),
            TargetKind::Boss => values.fixed(SKILL, 7),
            TargetKind::Hell => values.fixed(SKILL, 8),
            TargetKind::HumanArmor => values.fixed(SKILL, 9),
        })
        .sum()
}

/// 788FF1 至 78906A 按实际权重重新读技能列。S4 只限制眼睛大小，出手 78E7E0 没有钳制。
fn shock(weight: i32, v: &mut Values<'_>) -> Option<(i32, [u8; 2])> {
    let extra = weight.checked_sub(1).filter(|&n| n >= 0)?;
    let damage = extra
        .checked_mul(v.percent(SKILL, 2))?
        .checked_add(v.percent(SKILL, 1))?
        .checked_sub(100)?;
    let scale = extra
        .checked_mul(v.fixed(SKILL, 2))?
        .checked_add(v.fixed(SKILL, 1))?;
    Some((damage, u16::try_from(scale).ok()?.to_le_bytes()))
}

/// 4FA8F0 将前方偏移量按来源朝向换算为世界坐标。
fn origin(r: &CharacterRuntime) -> [i32; 3] {
    let [x, y, z] = r.position();
    [
        x + if GetDirection(&r.resources) == Direction::Right {
            30
        } else {
            -30
        },
        y + 1,
        z + 94,
    ]
}

impl Techniques {
    /// 796EBA 至 796FFC。地面层由原 4BA080 在同一个 ANI 上设置双轴展开。
    pub(super) fn load_stand_alone(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        for base in ["charge", "slash", "blast"] {
            for n in 1..=2 {
                self.load_layer(a, r, fx, format!("standalonewave/{base}{n}"))?;
            }
        }
        self.load_layer(a, r, fx, FLOOR.into())?;
        let floor = &mut fx.animations[self.layers[FLOOR]];
        floor.ground = true;
        floor.animation.set_flip_type(3);
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?;
        self.stand_alone.sizes = [
            *sd.floats
                .get("saw eye init size")
                .context("missing saw eye init size")?,
            *sd.floats
                .get("saw eye add size")
                .context("missing saw eye add size")?,
        ];
        self.objects
            .insert(20027, ObjectDefinition::load(a, 20027)?.into());
        Ok(())
    }

    /// 782502、7827ED、78E664 在指令仲裁前刷新允许标志。蓄势中的再次操作独立于发动门槛。
    pub(crate) fn refresh_stand_alone(
        &self,
        r: &mut CharacterRuntime,
        context: &mut SwordmanInputState,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if !IsMyControlObject(r) || !self.loaded.contains(&SKILL) {
            return Ok(());
        }
        let open = !r.hp.dead && ready(&r.common_skills, &r.skills, modifier);
        context.skill_62_ready = open;
        let available = match GetState(&r.action) {
            Action::Standing | Action::Running | Action::Knockback => open,
            state => state.job::<State>() == Some(State::StandAloneWave) && self.phase == STAND_ALONE_INPUT,
        };
        if let Some(skill) = r.skills.skills.get_mut(&SKILL) {
            skill.setCommandEnable(available, &mut r.checker)?;
        }
        Ok(())
    }

    /// 796E08、797010、79723F 分开处理蓄势、普通挥剑和有目标的爆发动作。
    pub(super) fn enter_stand_alone(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        kind: SwordmanWeapon,
        request: &StateRequest,
    ) -> Result<()> {
        let same = GetState(&r.action) == request.state;
        ensure!(
            self.loaded.contains(&SKILL)
                && !r.hp.dead
                && GetSkillLevel(&r.skills, SKILL) > 0,
            "unavailable stand alone wave"
        );
        let (phase, weight) = match request.arguments.as_slice() {
            [STAND_ALONE_INPUT] if !same
                && (!IsMyControlObject(r) || ready(&r.common_skills, &r.skills, modifier)) =>
            {
                (STAND_ALONE_INPUT, 0)
            }
            &[STAND_ALONE_SLASH, weight] if same && self.phase == STAND_ALONE_INPUT && weight >= 0 => (STAND_ALONE_SLASH, weight),
            _ => anyhow::bail!("invalid stand alone wave phase"),
        };
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        ensure!(
            weight == 0 || shock(weight, &mut v).is_some(),
            "invalid stand alone wave weight"
        );
        let (motion, attack, rates) = if phase == STAND_ALONE_INPUT {
            self.stand_alone = StandAloneWave {
                sizes: self.stand_alone.sizes,
                minimum: v.fixed(SKILL, 0),
                pull: Some(crate::global::motion::AttractToMe(
                    v.fixed(SKILL, 10) / 2,
                    [v.fixed(SKILL, 11), v.fixed(SKILL, 12)],
                    v.fixed(SKILL, 13),
                )),
                ..Default::default()
            };
            // 79712D 的类别 5 在 7935C3 退出时撤销。直接使用动作总长作上界会提前结束停顿中的效果。
            // 79707F、797132 的原期限和分类均为零，内部时间上界不能充当界面期限。
            r.common_skills.timed_projection(
                SKILL,
                r.resources.now_ms,
                i32::MAX,
                vec![crate::global::status::CreateChangeStatus(stat::PHYSICAL_DEFENSE, false, v.level(SKILL, 3) as f32)],
            );
            (20, None, [0; 2])
        } else {
            self.stand_alone.weight = weight;
            (
                if weight == 0 { 21 } else { 22 },
                Some(self.attacks[&22]),
                [2; 2],
            )
        };
        let bonus = (phase == STAND_ALONE_SLASH).then(|| v.percent(SKILL, 0) - 100);
        let diameter = v.fixed(SKILL, 10);
        self.phase = phase;
        basic::begin_extra(r, motion, attack)?;
        r.action.current_attack_skill = SKILL;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        r.movement
            .SetStaticSpeedInfo(rates, [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        if let Some(damage) = bonus {
            SetCurrentAttackBonusRate(&mut r.resources.motions.attack, damage);
        }
        basic::finish_motion(
            r,
            ActionEntryRequest::from(request),
        )?;
        let res = &mut r.resources;
        if phase == STAND_ALONE_INPUT {
            res.play("SM_MUSSANG_START");
            self.attach(res, fx, FLOOR, 1, [0; 2])?;
            let width = f64::from(diameter) * f64::from(f32::from_bits(0x3b340b41));
            fx.animations[self.layers[FLOOR]].animation.setImageRate([width as f32, (width * f64::from(0.86f32)) as f32]);
        } else if weight == 0 {
            let layer = "standalonewave/slash1";
            self.attach(res, fx, layer, 1, [0, -105])?;
            let scale = match kind {
                GreatSword => 1.,
                ShortSword => 0.8,
                _ => 0.9,
            };
            fx.animations[self.layers[layer]].animation.setImageRate([scale; 2]);
            res.play("SM_MUSSANG_WEAK");
        } else {
            for (layer, n) in [
                ("standalonewave/blast1", 2),
                ("standalonewave/blast2", 1),
                ("standalonewave/slash2", 3),
            ] {
                self.attach(res, fx, layer, n, [0; 2])?;
            }
            res.play("MUSSANG_ATK_02");
        }
        Ok(())
    }

    /// 7935B9 切换到出手段或被打断时同步撤掉牵引和物防。附层由职业公共退出清理。
    pub(super) fn leave_stand_alone(&mut self, r: &mut CharacterRuntime) {
        self.stand_alone.pull = None;
        r.common_skills.remove_effect(SKILL);
    }

    /// 77E8A0 蓄势期间不增加地下城被击计数，仍然走受击及伤害流程。
    pub(crate) fn charging_stand_alone(&self, r: &CharacterRuntime) -> bool {
        !r.hp.dead
            && GetState(&r.action).job::<State>() == Some(State::StandAloneWave)
            && self.phase == STAND_ALONE_INPUT
    }

    /// 788DD0 显示采样与 78E7E0 出手采样共用本次房间中的存活敌对角色。
    pub(crate) fn scan_stand_alone(
        &mut self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        owner: AuraActor,
        actors: &[PullActor],
        now: i32,
        output: &mut Vec<([u16; 2], [i32; 2])>,
    ) {
        if !self.charging_stand_alone(r) {
            return;
        }
        if let Some(field) = &mut self.stand_alone.pull {
            field.advance(now, owner, actors, output);
        }
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        self.stand_alone.weight = total_weight(owner, actors, &mut v);
    }

    /// 788DA3 每 250 毫秒更新眼睛。788F1E 进入第 1 帧时只播一次武器声、生成一次冲击波。
    pub(crate) fn advance_stand_alone(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        objects: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        if GetState(&r.action).job::<State>() != Some(State::StandAloneWave) || r.hp.dead {
            return Ok(());
        }
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let res = &mut r.resources;
        let now = res.now_ms;
        let weight = self.stand_alone.weight;
        if self.phase == STAND_ALONE_INPUT {
            if scan_due(&mut self.stand_alone.last, now, 250) {
                let count = weight.min(v.fixed(SKILL, 4));
                if self.stand_alone.eye_count == 0 && count > 0 {
                    self.attach(res, fx, CHARGE, 1, [0; 2])?;
                    self.attach(res, fx, EYE, 2, [4, -94])?;
                } else if self.stand_alone.eye_count > 0 && count == 0 {
                    for layer in [CHARGE, EYE] {
                        fx.animations[self.layers[layer]].attached = false;
                    }
                }
                if count > 0 {
                    let [init, add] = self.stand_alone.sizes;
                    fx.animations[self.layers[EYE]].animation.setImageRate([init + add * (count - 1) as f32; 2]);
                }
                self.stand_alone.eye_count = count;
            }
            if self.stand_alone.eye_count > 0 {
                let eye = &mut fx.animations[self.layers[EYE]];
                ProcAnimation(&mut eye.animation, now)?;
                if IsEnd(&eye.animation) {
                    SetAnimationCurrentTimeByFrame(&mut eye.animation, 2, now)?;
                    ProcAnimation(&mut eye.animation, now)?;
                    eye.attached = true;
                }
            }
        } else if !self.stand_alone.swung
            && res
                .motions
                .motion_snapshot()
                .is_some_and(|m| GetCurrentFrameIndex(&m) >= 1)
        {
            self.stand_alone.swung = true;
            res.play(&res.weapon_sound(0));
            res.play(if weight == 0 {
                "MUSSANG_ATK_01"
            } else {
                "MUSSANG_ATK_02"
            });
            if r.controlling && weight > 0 {
                let (parameter, data) =
                    shock(weight, &mut v).context("stand alone wave overflow")?;
                let right = GetDirection(res) == Direction::Right;
                let position = origin(r);
                let id = objects.create_at_level(
                    self.objects[&20027].clone(),
                    position.map(|n| n as f32),
                    right,
                    now,
                    parameter,
                )?;
                let object = objects
                    .instances
                    .iter_mut()
                    .find(|o| o.id == id)
                    .context("missing stand alone wave")?;
                object.apply_creation_data(&data)?;
                if let Some(owner) = r.network_identity {
                    object.stationary_creation = Some(Box::new(StationaryCreation::Scaled(
                        StationaryObjectPacket {
                            owner: Some(owner),
                            identity: object.local_identity(),
                            index: 20027,
                            parameter,
                            direction: ObjectDirection::from(right),
                            position: position.map(|n| n as i16),
                            data,
                        },
                    )));
                }
                self.stand_alone.emitted = true;
            }
        }
        Ok(())
    }

    /// 944CEE 按来源和本次出手参数验证对象，接收端不重复计算当地怪物数量。
    pub(super) fn receive_stand_alone(
        &mut self,
        r: &CharacterRuntime,
        objects: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let p = StationaryObjectPacket::<2>::decode_body(body)?;
        if IsMyControlObject(r)
            || self.stand_alone.emitted
            || self.phase != STAND_ALONE_SLASH
            || GetState(&r.action).job::<State>() != Some(State::StandAloneWave)
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.direction != ObjectDirection::from(GetDirection(&r.resources) == Direction::Right)
            || p.position.map(i32::from) != origin(r)
            || objects
                .instances
                .iter()
                .any(|o| o.local_identity() == p.identity)
            || shock(
                self.stand_alone.weight,
                &mut Values {
                    skills: &r.skills,
                    modifier,
                },
            ) != Some((p.parameter, p.data))
        {
            return Ok(false);
        }
        let id = objects.create_stationary(
            self.objects[&20027].clone(),
            p.position.map(i32::from),
            p.direction.initial_right(),
            p.parameter,
            now,
            (p.identity[0], Some(p.identity[1])),
        )?;
        objects
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing stand alone wave")?
            .apply_creation_data(&p.data)?;
        self.stand_alone.emitted = true;
        Ok(true)
    }
}
