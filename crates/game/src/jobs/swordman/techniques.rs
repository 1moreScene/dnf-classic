//! CNSwordman 的职业攻击。仅在技能安装时装载对应 CHR 和 ANI，动作阶段由原状态参数驱动。
mod ashen;
mod dual;
mod guard;
mod landing;
mod rapid;
use super::state::{SwordmanAttackState, SwordmanState as State};
use crate::passive_object::{ObjectDefinition, ObjectWorld};
use crate::{
    animation::{AnimationClip, CNRDAnimation},
    character::{
        StateRequest, StateRequestQueue,
        action_entry::{ActionEntryRequest, ActionMotion, CommonActionState},
        actions::CommonActionControl,
        input::LogicalKey,
        motion_player::AttackSelection,
        movement::MovementDirection as Direction,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime_resources::CharacterResources,
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        skill_use::SkillUseOptions,
        state::{CharacterState as Action, GravityMode, PauseKind},
    },
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    skill::{SkillCollection, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{
    ObjectDirection, PassiveObjectHeader, StationaryObjectPacket, passive_network,
};
use dnf_pvf::{Archive, ani::Animation};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// 7818D6 与 78142C 的 DE9FC8、DEA028。钝器第 2、3 段共用素材，攻击历史各自重置。
const COMBO: [&[(usize, usize)]; 6] = [
    &[(28, 27), (29, 28), (30, 29)],
    &[(31, 30), (32, 31), (33, 32), (34, 33)],
    &[(35, 34), (36, 35), (36, 35), (37, 36)],
    &[(38, 37), (39, 38)],
    &[],
    &[(40, 39), (41, 40), (42, 41)],
];

/// 4D9B00 的等级列读取和 562570 的所有者修正共用同一角色。
struct Values<'a> {
    skills: &'a SkillCollection,
    modifier: &'a mut SkillModifierChain,
}
impl Values<'_> {
    /// 原 +670 未学习为零。
    fn rank(&self, id: i32) -> i32 {
        self.skills.skills.get(&id).map_or(0, |s| s.level)
    }
    /// 原 +6A0 取得技能后按实际等级查列。
    fn level(&mut self, id: i32, column: i32) -> i32 {
        let s = &self.skills.skills[&id];
        s.level_data(column, s.level, Some(self.modifier))
    }
    /// 原 562570 的职业参数从本人的 SKL 获取。
    fn fixed(&mut self, id: i32, column: i32) -> i32 {
        self.skills.skills[&id].static_data(column, Some(self.modifier))
    }
    /// 78FE6E、794F77、78C825 的技能 27 前置和精通静态门槛。不同动作使用各自的列。
    fn unlocked(&mut self, kind: usize, columns: &[(usize, i32)]) -> bool {
        let Some(&(_, column)) = columns.iter().find(|(k, _)| *k == kind) else {
            return false;
        };
        let Some(id) = crate::character::mastery::sword_skill(kind) else {
            return false;
        };
        self.rank(27) > 0 && self.rank(id) > 0 && self.rank(id) >= self.fixed(id, column)
    }
}

#[derive(Default)]
pub(crate) struct Techniques {
    loaded: BTreeSet<i32>,
    attacks: BTreeMap<usize, u32>,
    layers: BTreeMap<String, usize>,
    upper_frame: i32,
    dash_frame: i32,
    objects: BTreeMap<u16, Arc<ObjectDefinition>>,
    pending: Option<u16>,
    full_charge: bool,
    guard: guard::Guard,
    dual: dual::Dual,
    rapid_index: i32,
    rapid_hits: i32,
    ashen: ashen::Ashen,
    pub(crate) landing: landing::Landing,
    phase: i32,
    limit: i32,
    airborne: Option<i32>,
    katana: bool,
    jump_layers: std::ops::Range<usize>,
    charge_ms: i32,
    attached: bool,
    armored: bool,
}

impl Techniques {
    /// 登记一个由职业入口明确引用的附加动作，主角和远端角色共用同一份播放时钟。
    fn load_layer(
        &mut self,
        a: &Archive,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
        name: String,
    ) -> Result<()> {
        if self.layers.contains_key(&name) {
            return Ok(());
        }
        let path = format!("character/swordman/effect/animation/{name}.ani");
        let source = Animation::parse(&a.read(&path)?)?;
        let animation = CNRDAnimation::new(
            Arc::new(AnimationClip::from_animation(&source)?),
            r.resources.now_ms,
        )?;
        self.layers.insert(name, fx.animations.len());
        fx.animations.push(EffectAnimation {
            path,
            animation,
            attached: false,
            offset: [0; 2],
            scale: 1.,
            layer: 1,
        });
        Ok(())
    }
    /// 延迟装载已学习技能，换武器只切换原 CHR 下标。保留已载入的层供重用。
    pub(crate) fn load(
        &mut self,
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if r.skills.skills.get(&15).is_some_and(|s| s.level > 0)
            && !self.objects.contains_key(&20059)
        {
            self.objects
                .insert(20059, ObjectDefinition::load(a, 20059)?.into());
        }
        for (id, motions, attacks) in [
            (1, 0..1, 0..0),
            (8, 3..8, 2..8),
            (9, 8..9, 8..9),
            (11, 11..12, 14..15),
            (16, 0..0, 10..11),
            (17, 23..25, 0..0),
            (46, 16..17, 19..20),
            (67, 28..43, 27..42),
            (68, 43..46, 42..45),
            (72, 47..51, 45..47),
        ] {
            if self.loaded.contains(&id) || r.skills.skills.get(&id).is_none_or(|s| s.level <= 0) {
                continue;
            }
            if matches!(id, 17 | 67 | 72) && !self.objects.contains_key(&20029) {
                self.objects
                    .insert(20029, ObjectDefinition::load(a, 20029)?.into());
            }
            for i in motions {
                r.resources.motions.load_extra(a, i, r.resources.now_ms)?;
            }
            for i in attacks {
                let handle = r
                    .resources
                    .load_attack(a, AttackSelection::Extra(i))?
                    .context("missing swordman attack")?;
                self.attacks.insert(i, handle);
            }
            let mut names = vec![];
            match id {
                1 => {
                    self.objects
                        .insert(20039, ObjectDefinition::load(a, 20039)?.into());
                    names.extend(["guard/spark".into(), "guard/dust".into()]);
                }
                46 => {
                    self.upper_frame =
                        dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?
                            .int("upper slash start frame")?
                }
                8 => {
                    names.extend((1..=5).map(|i| format!("tripleslash/slash{i}")));
                    names.extend((1..=2).map(|i| format!("tripleslash/move{i}")));
                }
                9 => {
                    for color in ["none", "blue_ldodge", "red_ldodge", "white_ldodge"] {
                        for layer in ["upper", "under"] {
                            names.push(format!("momentaryslash/momentaryslash_{color}_{layer}"));
                        }
                    }
                }
                11 => {
                    self.dash_frame =
                        dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?
                            .int("damh start frame")?;
                    self.objects
                        .insert(20020, ObjectDefinition::load(a, 20020)?.into());
                    names.extend((1..=2).map(|i| format!("dashattackmultihit{i}")));
                }
                16 => {
                    self.objects
                        .insert(20016, ObjectDefinition::load(a, 20016)?.into());
                    names.push("jumpattackhold".to_owned());
                }
                17 => {
                    for n in [1, 2] {
                        for layer in ["upper", "under"] {
                            names.push(format!(
                                "jumpattackmulti/jumpchainattackslash{n}_katana_{layer}"
                            ));
                            names.push(format!(
                                "jumpattackmulti/jumpchainattackslash{n}_{layer}_effect"
                            ));
                        }
                    }
                    names.push("jumpattackmulti/jumpchainattacknormal_upper_effect".into());
                }
                67 => {
                    for name in ["short", "blade", "blunt", "heavy", "light"] {
                        names.push(format!("weaponcombo/{name}"));
                    }
                    for i in 1..=3 {
                        for j in 1..=6 {
                            names.push(format!("weaponcombo/light{i}-{j}"));
                        }
                    }
                }
                72 => {
                    for i in 1..=2 {
                        names.push(format!("rapidmoveslash/move{i}"));
                        names.push(format!("rapidmoveslash/slash{i}"));
                        for j in 1..=6 {
                            for stem in ["lightready", "lightmove"] {
                                names.push(format!("rapidmoveslash/{stem}{i}-{j}"));
                            }
                        }
                    }
                    names.push("rapidmoveslash/dust".into());
                }
                68 => {
                    self.objects
                        .insert(20030, ObjectDefinition::load(a, 20030)?.into());
                    for name in [
                        "dash",
                        "up-slash",
                        "charge",
                        "down-slash",
                        "dustdash",
                        "dustdashlast",
                    ] {
                        names.push(format!("chargecrash/{name}"));
                    }
                }
                _ => unreachable!(),
            }
            let start = fx.animations.len();
            for name in names {
                self.load_layer(a, r, fx, name)?;
            }
            if id == 17 {
                self.jump_layers = start..fx.animations.len();
            }
            self.loaded.insert(id);
        }
        Ok(())
    }
    /// 79C91B、79C96A 分别计算普通跳跃攻击和后跳斩的冲击波、浮空力、击退力。
    fn blunt(kind: usize, v: &mut Values<'_>, back_step: bool) -> Option<(i32,i32,i32)> {
        if back_step {
            (v.rank(49)>0 && v.unlocked(kind,&[(2,0)]))
                .then(|| (v.level(15,3),v.level(15,2),v.fixed(49,0)))
        } else {
            v.unlocked(kind,&[(2,2)])
                .then(|| (v.level(15,8),v.level(15,7),v.fixed(15,3)))
        }
    }
    /// 79AD15、78B3B1 共用同一份技能前置与创建参数，接收端也从角色技能复核。
    fn parameter(index: u16, kind: usize, v: &mut Values<'_>) -> Option<i32> {
        match index {
            20016 if v.rank(16) > 0 => Some(v.level(16, 1)),
            20029
                if v.rank(72) > 0
                    || kind == 5 && v.rank(67) > 0
                    || v.rank(17) > 0 && v.unlocked(kind, &[(1, 1)]) =>
            {
                Some(0)
            }
            20039 => Self::guard_data(kind, v).map(|w| w.0),
            20020 if v.rank(11) > 0 && v.unlocked(kind, &[(5, 0)]) => Some(v.level(4, 2) - 100),
            20030 if v.rank(68) > 0 && v.unlocked(kind, &[(3, 2), (2, 1)]) => Some(if kind == 3 {
                v.level(14, 2)
            } else {
                v.level(15, 4)
            }),
            _ => None,
        }
    }
    /// 4FA8F0 根据角色朝向偏移，创建后交由 ObjectWorld 管理碰撞、寿命和网络编号。
    pub(crate) fn emit(
        &mut self,
        r: &CharacterRuntime,
        objects: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        kind: usize,
    ) -> Result<()> {
        let Some(index) = self.pending.take() else {
            return Ok(());
        };
        if !r.controlling {
            return Ok(());
        }
        let Some(parameter) = Self::parameter(
            index,
            kind,
            &mut Values {
                skills: &r.skills,
                modifier,
            },
        ) else {
            return Ok(());
        };
        let definition = self
            .objects
            .get(&index)
            .context("missing swordman object")?
            .clone();
        let right = r.resources.facing == Direction::Right;
        let mut position = r.position();
        if index == 20030 {
            position[0] += if right { 120 } else { -120 };
        } else {
            position[1] += 1;
            position[2] += 1;
        }
        let id = objects.create_at_level(
            definition,
            position.map(|v| v as f32),
            right,
            r.resources.now_ms,
            parameter,
        )?;
        if let Some(owner) = r.network_identity {
            let o = objects
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing swordman instance")?;
            let packet = StationaryObjectPacket {
                owner: Some(owner),
                identity: o.local_identity(),
                index,
                parameter,
                direction: if right {
                    ObjectDirection::Right
                } else {
                    ObjectDirection::Left
                },
                position: position.map(|v| v as i16),
                data: [],
            };
            o.stationary_creation =
                Some(Box::new(crate::passive_object::StationaryCreation::Empty(
                    packet,
                    if index == 20020 { owner } else { [u16::MAX, 0] },
                )));
        }
        Ok(())
    }
    /// 944CEE 的无 PTL 分派仅安装一次对象，不在远端状态入口重复发射或结算。
    pub(crate) fn receive(
        &self,
        r: &CharacterRuntime,
        objects: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        kind: usize,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let Some(owner) = r.network_identity else {
            return Ok(false);
        };
        let header = PassiveObjectHeader::decode(body)?;
        let secondary = if header.index == 20020 {
            owner
        } else {
            [u16::MAX, 0]
        };
        let mut v = Values {skills:&r.skills,modifier};
        let valid_parameter = if header.index == 20059 {
            [false,true].into_iter().any(|back_step| Self::blunt(kind,&mut v,back_step).is_some_and(|(power,_,_)|power==header.parameter))
        } else {
            Self::parameter(header.index,kind,&mut v)==Some(header.parameter)
        };
        if r.controlling
            || header.owner != Some(owner)
            || header.identity[0] != passive_network(seat)
            || objects
                .instances
                .iter()
                .any(|o| o.local_identity() == header.identity)
            || !valid_parameter
        {
            return Ok(false);
        }
        let Some(definition) = self.objects.get(&header.index) else {
            return Ok(false);
        };
        let (position, direction, target) = if header.index == 20016 {
            let p = StationaryObjectPacket::<2>::decode_body(body)?;
            let mut v = Values {
                skills: &r.skills,
                modifier,
            };
            if !p.direction.horizontal() || u16::from_le_bytes(p.data) != v.level(16, 2) as u16 {
                return Ok(false);
            }
            (p.position, p.direction, Some(p.data.to_vec()))
        } else if header.index == 20059 {
            let p = StationaryObjectPacket::<4>::decode_body(body)?;
            if p.direction != ObjectDirection::Neutral || p.position[2] != 0 {
                return Ok(false);
            }
            (p.position, p.direction, Some(p.data.to_vec()))
        } else if header.index == 20039 {
            let p = StationaryObjectPacket::<10>::decode_body(body)?;
            if !p.direction.horizontal()
                || Self::guard_data(
                    kind,
                    &mut Values {
                        skills: &r.skills,
                        modifier,
                    },
                ) != Some((p.parameter, p.data))
            {
                return Ok(false);
            }
            (p.position, p.direction, Some(p.data.to_vec()))
        } else {
            let p = StationaryObjectPacket::<0>::decode_with_secondary(body, secondary)?;
            if !p.direction.horizontal() {
                return Ok(false);
            }
            (p.position, p.direction, None)
        };
        let id = objects.create_stationary(
            definition.clone(),
            position.map(i32::from),
            direction.initial_right(),
            header.parameter,
            now,
            (header.identity[0], Some(header.identity[1])),
        )?;
        if let Some(data) = target {
            objects
                .instances
                .iter_mut()
                .find(|o| o.id == id)
                .context("missing impact")?
                .apply_creation_data(&data)?;
        }
        Ok(true)
    }
    /// +104 重播原缓存层，依据层号在角色之前或之后绘制。
    fn attach(
        &self,
        res: &CharacterResources,
        fx: &mut PlayerEffects,
        name: &str,
        layer: i32,
        offset: [i32; 2],
    ) -> Result<()> {
        let index = *self
            .layers
            .get(name)
            .context("swordman animation missing")?;
        Self::play(res, &mut fx.animations[index], layer, offset)
    }
    /// 保留上挑已有的独立缩放，普通附加动画使用原速度。
    fn play(
        res: &CharacterResources,
        e: &mut EffectAnimation,
        layer: i32,
        offset: [i32; 2],
    ) -> Result<()> {
        e.layer = layer;
        e.offset = offset;
        e.animation.restart(res.now_ms)?;
        e.animation
            .change_speed(res.animation_percent, res.now_ms)?;
        e.animation.advance(res.now_ms)?;
        e.attached = true;
        Ok(())
    }
    /// 792D20 的退出清理只撤销本次动作的叠层和霸体，不能清空其他增益。
    pub(crate) fn leave(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        if matches!(
            r.action.state.job::<State>(),
            Some(State::Guard | State::AshenFork)
        ) || r.action.state.job::<State>() == Some(State::ChargeCrash) && self.phase == 2
        {
            r.resources.motions.set_paused(false, r.resources.now_ms)?;
        }
        if self.armored {
            r.resources
                .motions
                .set_damage_type_override(None, r.resources.now_ms)?;
            self.armored = false;
        }
        if r.action.state.job::<State>() == Some(State::UpperSlashAfter) {
            fx.animations[1].attached = false;
        }
        for e in &mut fx.animations[fx.melee_end..] {
            e.attached = false;
        }
        self.attached = false;
        Ok(())
    }
    /// 7818D6、78142C 在公共状态 8 读取本段的主体和攻击。空连斩保留空中攻击的公共物理。
    pub(crate) fn prepare(
        &mut self,
        r: &mut CharacterRuntime,
        state: Action,
        args: &[i32],
        kind: usize,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        let res = &mut r.resources;
        if state == Action::NormalAttack
            && let [n, 67] = args
        {
            let &(motion, index) = COMBO
                .get(kind)
                .and_then(|t| t.get(*n as usize))
                .context("invalid weapon combo")?;
            let handle = *self
                .attacks
                .get(&index)
                .context("weapon combo not learned")?;
            res.attack_motion = Some((ActionMotion::NormalAttack, motion, Some(handle)));
        }
        if state == Action::JumpAttack
            && let [17, n] = args
        {
            ensure!(
                (0..=1).contains(n) && self.loaded.contains(&17),
                "invalid aerial slash"
            );
            // 79CB8A 未开启太刀精通时直接跳到公共挥动声，不切换主体。
            self.katana = Values {
                skills: &r.skills,
                modifier,
            }
            .unlocked(kind, &[(1, 1)]);
            self.airborne = self.katana.then_some(*n);
            if self.katana {
                res.attack_motion = Some((ActionMotion::JumpAttack, 23 + *n as usize, None));
            }
        } else if state != Action::Jump {
            self.airborne = None;
            self.katana = false;
        }
        Ok(())
    }
    /// 79D2BA 与 79CB03 覆盖公共入口安装好的 ATK，不改注册表。
    pub(crate) fn after_common(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        kind: usize,
        request: &StateRequest,
    ) -> Result<()> {
        let res = &mut r.resources;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if r.action.state == Action::JumpAttack {
            self.landing = Default::default();
            let back_step = request.arguments.as_slice()==[49];
            if back_step { r.action.current_attack_skill=49; }
            if (back_step || request.arguments.is_empty()) && let Some((power,lift,push)) = Self::blunt(kind,&mut v,back_step) {
                self.landing.power = Some(power);
                let info = &mut res.motions.attack;
                info.bounce = 1;
                info.lift_up = lift;
                info.push_aside = push;
            }
        }
        if r.action.state == Action::JumpAttack && self.loaded.contains(&17) {
            // 79CADE、79CED8 在进入时重设附加动画比例。
            let scale = match kind {
                0 => 0.8,
                3 => 1.,
                _ => 0.9,
            };
            for e in &mut fx.animations[self.jump_layers.clone()] {
                e.scale = scale;
            }
        }
        if r.action.state == Action::NormalAttack
            && let [n, 67] = request.arguments.as_slice()
        {
            r.action.current_attack_skill = 67;
            let table = COMBO[kind];
            if *n as usize + 1 == table.len() {
                let (name, layer) = match kind {
                    0 => ("short", 1),
                    1 => ("blade", 1),
                    2 => ("blunt", 1),
                    3 => ("heavy", -1),
                    5 => ("light", 4),
                    _ => unreachable!(),
                };
                self.attach(res, fx, &format!("weaponcombo/{name}"), layer, [0; 2])?;
                if kind == 3 && v.fixed(67, 0) == 1 {
                    self.armored = true;
                    res.motions.set_damage_type_override(Some(1), res.now_ms)?;
                }
            }
            if kind == 5 {
                for i in 1..=6 {
                    self.attach(
                        res,
                        fx,
                        &format!("weaponcombo/light{}-{i}", n + 1),
                        if i <= 3 { i - 4 } else { i - 3 },
                        [0; 2],
                    )?;
                }
            }
        } else if r.action.state == Action::JumpAttack
            && let [17, n] = request.arguments.as_slice()
        {
            r.action.current_attack_skill = 17;
            res.motions.attack.damage_bonus = v.level(17, 0) - 100;
            if self.katana {
                res.motions.attack.damage_bonus += v.level(13, 3) - 100;
                for (suffix, layer) in [("under", -1), ("upper", 1)] {
                    self.attach(
                        res,
                        fx,
                        &format!(
                            "jumpattackmulti/jumpchainattackslash{}_katana_{suffix}",
                            n + 1
                        ),
                        layer,
                        [0; 2],
                    )?;
                }
            }
        }
        Ok(())
    }
    /// 793E45 的职业分派，状态八及七仍由公共入口处理。
    pub(crate) fn handles(state: Action) -> bool {
        matches!(
            state.job::<State>(),
            Some(
                State::Guard
                    | State::AshenFork
                    | State::RapidMoveSlash
                    | State::TripleSlash
                    | State::MomentarySlash
                    | State::DashAttackMultiHit
                    | State::UpperSlashAfter
                    | State::ChargeCrash
            )
        )
    }

    /// 795000 的分段、795428 的拔刀斩、79ADDC 的追加上挑和 799ECD 的破军共用角色入口。
    pub(crate) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
        kind: usize,
        request: &StateRequest,
    ) -> Result<()> {
        let state = request
            .state
            .job::<State>()
            .context("missing swordman state")?;
        if state == State::AshenFork {
            return self.enter_ashen(r, modifier, kind, request);
        }
        if state == State::RapidMoveSlash {
            return self.enter_rapid(r, fx, modifier, kind, request);
        }
        if state == State::Guard {
            return self.enter_guard(r, fx, modifier, kind, request);
        }
        let args = &request.arguments[..];
        let phase = args.first().copied().unwrap_or(0);
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let (id, motion, attack) = match state {
            State::TripleSlash => {
                ensure!(matches!(args, [0..=4, 0..=4]), "invalid triple slash");
                self.limit = if v.unlocked(kind, &[(5, 1), (1, 0)]) {
                    5
                } else {
                    3
                };
                ensure!(phase < self.limit, "locked triple slash");
                let attack = if self.limit == 3 && phase == 2 {
                    7
                } else {
                    phase + 2
                };
                (8, phase as usize + 3, attack as usize)
            }
            State::MomentarySlash => {
                ensure!(
                    args.is_empty() || args == [1] && v.unlocked(kind, &[(1, 2), (5, 3)]),
                    "invalid momentary slash"
                );
                (9, 8, 8)
            }
            State::DashAttackMultiHit => {
                ensure!(args.is_empty(), "invalid dash attack");
                (11, 11, 14)
            }
            State::UpperSlashAfter => {
                ensure!(
                    args.is_empty() && v.unlocked(kind, &[(0, 2)]),
                    "invalid upper slash followup"
                );
                (46, 16, 19)
            }
            State::ChargeCrash => {
                ensure!(
                    matches!(args, [0 | 1, 0] | [2] | [3, 0..=i32::MAX]),
                    "invalid charge crash"
                );
                if phase >= 2 {
                    ensure!(v.unlocked(kind, &[(3, 2), (2, 1)]), "locked charge crash");
                }
                (68, 43 + phase.min(2) as usize, 42 + phase.min(2) as usize)
            }
            _ => anyhow::bail!("unsupported swordman action"),
        };
        ensure!(
            v.rank(id) > 0 && self.loaded.contains(&id),
            "unlearned swordman action"
        );
        let handle = *self
            .attacks
            .get(&attack)
            .context("missing swordman attack handle")?;
        self.phase = phase;
        basic::begin_motion(r, motion, handle)?;
        r.action.current_attack_skill = id;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let info = &mut r.resources.motions.attack;
        let mut dash = None;
        let mut speed = 2;
        let mut sounds = vec![];
        match state {
            State::TripleSlash => {
                match args[1] {
                    0 => r.resources.facing = Direction::Left,
                    1 => r.resources.facing = Direction::Right,
                    _ => {}
                }
                let column = if self.limit == 3 {
                    [0, 0, 1][phase as usize]
                } else {
                    [0, 0, 0, 1, 2][phase as usize]
                };
                basic::set_skill_damage(info, v.level(8, column), v.level(8, column + 3))?;
                if phase == 4 {
                    info.lift_up = if kind == 5 {
                        v.level(4, 3)
                    } else {
                        v.level(13, 2)
                    };
                }
                dash = Some([v.fixed(8, 0), v.fixed(8, 1)]);
                sounds.push(if phase + 1 == self.limit {
                    "SM_TRIPLE3"
                } else if phase % 2 == 0 {
                    "SM_TRIPLE1"
                } else {
                    "SM_TRIPLE2"
                });
                sounds.push("R_TSLASH");
            }
            State::MomentarySlash => {
                speed = 0;
                sounds.push("SM_BAL_READY");
                info.damage_bonus = v.level(9, 0) - 100;
                if phase == 1 {
                    let (skill, first, status) = if kind == 1 { (13, 4, 11) } else { (4, 8, 6) };
                    info.damage_bonus = v.level(skill, first) - 100;
                    info.damage_reaction = 2;
                    info.active_status[0] = crate::attack::AttackActiveStatus {
                        status,
                        probability: v.level(skill, first + 1) as f32 * 0.1,
                        level: v.level(skill, first + 2),
                        duration: v.level(skill, first + 3),
                        parameters: vec![v.level(skill, first + 4)],
                    };
                }
            }
            State::DashAttackMultiHit => {
                basic::set_skill_damage(info, v.level(11, 0), v.level(11, 2))?;
                info.stuck -= v.level(11, 1) as f32 * 0.1;
                dash = match r.resources.input_directions[0] {
                    Direction::Stopped => Some([v.fixed(11, 0), v.fixed(11, 1)]),
                    d if d == r.resources.facing => Some([v.fixed(11, 2), v.fixed(11, 3)]),
                    _ => None,
                };
                r.resources.weapon_attack(1, 3);
                self.pending = Some(20020);
            }
            State::UpperSlashAfter => {
                sounds.extend(["UPPER_SLASH_02", "SM_UPPERSLASH_ADD"]);
                info.damage_bonus = v.level(12, 2) - 100;
                info.lift_up = v.level(12, 3);
            }
            State::ChargeCrash => match phase {
                0 => {
                    sounds.extend(["SM_CHARGE_CRASH", "CCRASH_MOVING"]);
                    info.damage_bonus = v.level(68, 0) - 100;
                    dash = Some([v.fixed(68, 0), v.fixed(68, 1)]);
                }
                1 => {
                    sounds.push("SM_CHARGE_CRASH_UP");
                    info.damage_bonus = v.level(68, 1) - 100;
                }
                2 => {
                    sounds.push("CCRASH_GET");
                    let rate = r.resources.attributes.attack_speed;
                    ensure!(rate > 0, "invalid attack speed");
                    self.charge_ms = v.fixed(68, 3) * 1000 / rate;
                    r.resources.install_attack(None);
                }
                _ => {
                    sounds.extend(["SM_CHARGE_CRASH_DOWN", "JAKYEOL_SWING"]);
                    let (skill, col) = if kind == 3 { (14, 8) } else { (15, 5) };
                    let lo = v.level(skill, col);
                    let hi = v.level(skill, col + 1);
                    ensure!(self.charge_ms > 0, "missing charge time");
                    self.full_charge = args[1] >= self.charge_ms;
                    info.damage_bonus =
                        crate::numeric::truncate_i32(crate::random::interpolate_range(
                            lo as f32,
                            hi as f32,
                            args[1],
                            self.charge_ms,
                        )) - 100;
                }
            },
            _ => unreachable!(),
        }
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        if let Some([speed, acceleration]) = dash {
            basic::decelerate(r, 0, speed, acceleration)?;
        }
        r.movement.set_rates(
            [if speed == 0 { 0 } else { 2 }, speed],
            [1000; 2],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        let facing = r.resources.facing;
        basic::directions(
            r,
            [
                if dash.is_some() {
                    facing
                } else {
                    Direction::Stopped
                },
                Direction::Stopped,
            ],
        )?;
        r.physics.set_velocity(2, 0.)?;
        r.action.set_gravity(
            GravityMode::WeightAdjusted,
            0,
            &mut r.physics,
            &mut r.resources,
        )?;
        for sound in sounds {
            r.resources.play(sound);
        }
        basic::finish_motion(
            r,
            ActionEntryRequest {
                state: request.state,
                arguments: args.to_vec(),
                reset_state_timer: true,
                reset_body_motion: true,
            },
        )?;
        let res = &mut r.resources;
        match state {
            State::TripleSlash => {
                self.attach(
                    res,
                    fx,
                    &format!("tripleslash/slash{}", phase + 1),
                    2,
                    [0; 2],
                )?;
                self.attach(
                    res,
                    fx,
                    &format!("tripleslash/move{}", phase % 2 + 1),
                    1,
                    [0; 2],
                )?;
            }
            State::MomentarySlash => {
                if phase == 1 {
                    res.motions.seek_frame(1, res.now_ms)?;
                }
                res.sound_at_frame(2, "SM_BAL_SHOT");
                res.sound_at_frame(2, res.weapon_sound(1));
            }
            State::ChargeCrash => match phase {
                0 => {
                    self.attach(res, fx, "chargecrash/dash", 1, [0; 2])?;
                    self.attach(res, fx, "chargecrash/dustdash", 2, [0; 2])?;
                }
                2 => {
                    res.motions.seek_frame(0, res.now_ms)?;
                    res.motions.set_paused(true, res.now_ms)?;
                    self.attach(res, fx, "chargecrash/charge", 1, [-55, -130])?;
                }
                3 => {
                    res.motions.set_paused(false, res.now_ms)?;
                    res.motions.seek_frame(3, res.now_ms)?;
                }
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }

    /// 5619D0 在原允许窗口临时开启技能，56B360 继续走通用指令、快捷栏和封印检查。
    fn matched(
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        id: i32,
        enable: bool,
    ) -> Result<Option<Direction>> {
        let Some(s) = input.skills.skills.get_mut(&id) else {
            return Ok(None);
        };
        if s.level <= 0 {
            return Ok(None);
        }
        let old = s.enabled_for_state;
        s.enabled_for_state |= enable;
        let matched = input.match_skill(id);
        input.skills.skills.get_mut(&id).unwrap().enabled_for_state = old;
        matched
    }
    /// 78C62A 和 78C712 的三段斩每段独立使用技能，并传递本次输入方向。
    fn triple(
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        n: i32,
    ) -> Result<bool> {
        if let Some(dir) = Self::matched(input, 8, n > 0)?
            && input.use_skill(
                8,
                SkillUseOptions {
                    show_alerts: true,
                    consume_mp: true,
                    consume_items: true,
                },
            )?
        {
            return Ok(queue.request(
                Action::for_job(State::TripleSlash),
                vec![n, dir as i32],
                1,
                true,
                false,
            ));
        }
        Ok(false)
    }
    /// 78847A、78B202 与 790063 的动作帧跨越也只挂一次，非控制端只播放已收状态。
    fn advance(
        &mut self,
        c: &CommonActionControl,
        kind: usize,
        res: &mut CharacterResources,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if self.attached {
            return Ok(());
        }
        let frame = c.animation_frame;
        match c.state.job::<State>() {
            Some(State::DashAttackMultiHit) if frame >= 1 => {
                self.attach(res, fx, "dashattackmultihit1", -1, [0; 2])?;
                self.attach(res, fx, "dashattackmultihit2", 1, [0; 2])?;
            }
            Some(State::UpperSlashAfter) if frame >= 2 => {
                Self::play(res, &mut fx.animations[1], 2, [0; 2])?
            }
            Some(State::MomentarySlash) if frame >= 2 => {
                let color = if self.phase == 0 {
                    "blue_ldodge"
                } else if kind == 1 {
                    "red_ldodge"
                } else {
                    "white_ldodge"
                };
                for (name, layer) in [("none_under", -2), ("none_upper", 1)] {
                    self.attach(
                        res,
                        fx,
                        &format!("momentaryslash/momentaryslash_{name}"),
                        layer,
                        [0; 2],
                    )?;
                }
                for (name, layer) in [("under", -1), ("upper", 2)] {
                    self.attach(
                        res,
                        fx,
                        &format!("momentaryslash/momentaryslash_{color}_{name}"),
                        layer,
                        [0; 2],
                    )?;
                }
            }
            Some(State::ChargeCrash) => match self.phase {
                0 if frame >= 3 => self.attach(res, fx, "chargecrash/dustdashlast", 3, [0; 2])?,
                1 if frame >= 1 => self.attach(res, fx, "chargecrash/up-slash", 1, [0; 2])?,
                3 if frame >= 3 => {
                    self.attach(res, fx, "chargecrash/down-slash", 1, [135, 10])?;
                    res.play("CCRASH_CRASH");
                    if self.full_charge {
                        self.pending = Some(20030);
                    }
                }
                _ => return Ok(()),
            },
            _ if c.state == Action::JumpAttack && frame >= 2 && self.loaded.contains(&17) => {
                if let Some(n) = self.airborne {
                    for (suffix, layer) in [("under_effect", 2), ("upper_effect", 3)] {
                        self.attach(
                            res,
                            fx,
                            &format!("jumpattackmulti/jumpchainattackslash{}_{suffix}", n + 1),
                            layer,
                            [0; 2],
                        )?;
                    }
                } else if kind == 1 && !self.katana {
                    self.attach(
                        res,
                        fx,
                        "jumpattackmulti/jumpchainattacknormal_upper_effect",
                        2,
                        [0; 2],
                    )?;
                }
            }
            _ => return Ok(()),
        }
        self.attached = true;
        Ok(())
    }
    /// 78C36E、78FB 的持续按键，查同一组设置中的两排快捷栏和指令终键。
    fn down(
        id: i32,
        input: &PlayerSkillControl<'_, PlayerSkillEnvironment>,
        held: &BTreeSet<i32>,
        res: &CharacterResources,
        key: LogicalKey,
    ) -> bool {
        res.shortcut_down.iter().enumerate().any(|(i, down)| {
            let slot = if i < 6 { i } else { 216 + i - 6 };
            *down && input.input.entries.get(slot) == Some(&Some(id))
        }) || held.contains(&(key as i32))
    }
    /// 78C5FE 至 7900EB 的控制端分派。追加拔刀和上挑只提交状态，不能再次扣 MP。
    pub(crate) fn process(
        &mut self,
        c: &CommonActionControl,
        attack: SwordmanAttackState,
        kind: usize,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
        held: &BTreeSet<i32>,
        res: &mut CharacterResources,
        fx: &mut PlayerEffects,
        attack_pressed: bool,
    ) -> Result<bool> {
        self.advance(c, kind, res, fx)?;
        if !c.controlling || c.pause_kind == PauseKind::Full {
            return Ok(false);
        }
        let state = c.state;
        let finished = res.motions.motion_snapshot().is_some_and(|m| m.finished);
        if Self::handles(state) {
            match state.job::<State>().unwrap() {
                State::AshenFork => return Ok(true),
                State::RapidMoveSlash => {
                    self.rapid(c, finished, res, input, queue)?;
                    return Ok(true);
                }
                State::Guard => {
                    if self.phase == 0
                        && res.now_ms.wrapping_sub(res.state_started_ms) >= self.guard.duration
                        && !Self::down(1, input, held, res, LogicalKey::Attack)
                    {
                        queue.request(Action::Standing, vec![], 0, true, false);
                    }
                    return Ok(true);
                }
                State::TripleSlash if self.phase + 1 < self.limit && c.animation_frame >= 3 => {
                    if Self::triple(input, queue, self.phase + 1)? {
                        return Ok(true);
                    }
                }
                State::MomentarySlash if self.phase == 0 && c.animation_frame >= 8 => {
                    let mut v = Values {
                        skills: input.skills,
                        modifier: &mut input.environment.modifier,
                    };
                    if v.unlocked(kind, &[(1, 2), (5, 3)])
                        && (Self::matched(input, 9, true)?.is_some() || attack_pressed)
                    {
                        queue.request(state, vec![1], 1, true, false);
                        return Ok(true);
                    }
                }
                State::ChargeCrash => {
                    let down = Self::down(68, input, held, res, LogicalKey::Skill);
                    match self.phase {
                        0 if finished => {
                            queue.request(state, vec![1, 0], 0, true, false);
                            return Ok(true);
                        }
                        1 if finished && down => {
                            let mut v = Values {
                                skills: input.skills,
                                modifier: &mut input.environment.modifier,
                            };
                            if v.unlocked(kind, &[(3, 2), (2, 1)]) {
                                queue.request(state, vec![2], 1, true, false);
                                return Ok(true);
                            }
                        }
                        2 => {
                            let elapsed = res.now_ms.wrapping_sub(res.state_started_ms).max(0);
                            if !down || elapsed >= self.charge_ms {
                                queue.request(state, vec![3, elapsed], 1, true, false);
                            }
                            return Ok(true);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            if finished {
                queue.request(Action::Standing, vec![], 0, true, false);
            }
            return Ok(true);
        }
        if state == Action::Jump
            && c.jump_phase == crate::character::state::JumpPhase::Airborne
            && self.loaded.contains(&16)
            && basic::request_skill(input, queue, 16, Action::for_job(State::AshenFork), &[])?
        {
            return Ok(true);
        }
        if state == Action::Jump
            && c.jump_phase == crate::character::state::JumpPhase::Airborne
            && self.loaded.contains(&17)
        {
            let next = i32::from(self.airborne == Some(0));
            if basic::request_skill(input, queue, 17, Action::JumpAttack, &[17, next])? {
                return Ok(true);
            }
        }
        // 79022C 在后跳未用尽空中攻击次数时匹配 49，启用位由 782170 的职业入口设置。
        if state == Action::Jump && c.jump_attack_count < c.jump_attack_limit
            && input.skills.skills.get(&49).is_some_and(|s|s.level>0 && s.enabled_for_state)
            && basic::request_skill(input, queue, 49, Action::JumpAttack, &[49])? {
            return Ok(true);
        }
        if state == Action::DashAttack
            && self.loaded.contains(&11)
            && c.animation_frame >= self.dash_frame
            && Self::matched(input, 11, true)?.is_some()
            && input.use_skill(
                11,
                SkillUseOptions {
                    show_alerts: true,
                    consume_mp: true,
                    consume_items: true,
                },
            )?
        {
            return Ok(queue.request(
                Action::for_job(State::DashAttackMultiHit),
                vec![],
                1,
                true,
                false,
            ));
        }
        if !basic::ground_skill_allowed(c) {
            return Ok(false);
        }
        if self.loaded.contains(&1)
            && basic::request_skill(
                input,
                queue,
                1,
                Action::for_job(State::Guard),
                &[0, 0, 0, res.facing as i32],
            )?
        {
            return Ok(true);
        }
        if self.loaded.contains(&8) && Self::triple(input, queue, 0)? {
            return Ok(true);
        }
        if self.loaded.contains(&9)
            && state != Action::NormalAttack
            && basic::request_skill(input, queue, 9, Action::for_job(State::MomentarySlash), &[])?
        {
            return Ok(true);
        }
        if state != Action::NormalAttack
            && self.loaded.contains(&72)
            && basic::request_skill(
                input,
                queue,
                72,
                Action::for_job(State::RapidMoveSlash),
                &[0, res.facing as i32],
            )?
        {
            return Ok(true);
        }
        if self.loaded.contains(&68)
            && basic::request_skill(
                input,
                queue,
                68,
                Action::for_job(State::ChargeCrash),
                &[0, 0],
            )?
        {
            return Ok(true);
        }
        if state == Action::NormalAttack
            && attack == SwordmanAttackState::UpperSlash
            && c.animation_frame >= self.upper_frame
        {
            let mut v = Values {
                skills: input.skills,
                modifier: &mut input.environment.modifier,
            };
            if v.unlocked(kind, &[(0, 2)])
                && (Self::matched(input, 46, true)?.is_some() || attack_pressed)
            {
                queue.request(
                    Action::for_job(State::UpperSlashAfter),
                    vec![],
                    0,
                    true,
                    false,
                );
                return Ok(true);
            }
        }
        if self.loaded.contains(&67) && COMBO.get(kind).is_some_and(|t| !t.is_empty()) {
            let continuing =
                state == Action::NormalAttack && attack == SwordmanAttackState::WeaponCombo;
            let next = if continuing { c.attack_index + 1 } else { 0 };
            let window = state != Action::NormalAttack
                || c.pause_kind == PauseKind::None
                    && c.combo_accept_frame.is_some_and(|f| c.animation_frame >= f);
            if window
                && next >= 0
                && (next as usize) < COMBO[kind].len()
                && Self::matched(input, 67, state == Action::NormalAttack)?.is_some()
                && input.use_skill(
                    67,
                    SkillUseOptions {
                        show_alerts: true,
                        consume_mp: true,
                        consume_items: true,
                    },
                )?
            {
                queue.request(Action::NormalAttack, vec![next, 67], 1, true, false);
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests;
