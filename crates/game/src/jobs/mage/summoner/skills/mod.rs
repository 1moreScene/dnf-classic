//! 741270 的 15 个召唤入口。先按 7350B0 查数量，再把控制端和接收端共同的声明交给 48024。

/// 7D20C0 的 MoveSlash 阶段供控制席、观察席和角色指令动作共同读取。
pub(crate) mod casillas_phase {
    pub(crate) const IDLE: i32 = -1;
    pub(crate) const START: i32 = 0;
    pub(crate) const AIM: i32 = 1;
    pub(crate) const DASH: i32 = 2;
    pub(crate) const SLASH: i32 = 3;
    pub(crate) const RETURN: i32 = 4;
}

use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::mage::{self as skill_id, UPGRADE_SUMMON_SKILL, SUMMON_CASILLAS};

use crate::character::movement_control::RateSource;
use crate::global::animation::{AnimationProc, CurrentAnimationProc, GetCurrentAnimation};
use crate::global::object::{GetDirection, GetState};
use crate::global::skill::{GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::MageState;
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{
            ActionEntryEnvironment, ActionEntryRequest, ActionMotion, CommonActionState,
        },
        casting::Casting,
        equipment_effects::summon::{SkillCircle, SummonRequest},
        movement::MovementDirection,
        player_skill_environment::{PlayerSkillEnvironment, PlayerSkillOutput},
        runtime::CharacterRuntime,
        skill_control::{
            CastingSkillValues, PlayerSkillControl, PlayerSkillInput, PlayerSkillValues,
        },
        skill_use::{SkillShortcut, SkillUseOptions},
        state::{CastingPhase, CharacterState},
    },
    passive_object::{EffectClip, ObjectWorld},
    skill::{CNRDSkill, SkillCollection, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::SummonOptions;
use dnf_pvf::{Archive, summon::Kind};

/// 召唤师逐项匹配输入、检查召唤条件时使用的技能顺序。
pub(super) const SKILLS: [i32; 15] = [
    skill_id::SUMMON_SPIRIT_FIRE,
    skill_id::SUMMON_SPIRIT_WATER,
    skill_id::SUMMON_SPIRIT_DARK,
    skill_id::SUMMON_SPIRIT_LIGHT,
    skill_id::SUMMON_HODOR,
    skill_id::SUMMON_SANDOR,
    skill_id::SUMMON_AUXO,
    skill_id::SUMMON_LUIS,
    skill_id::SUMMON_ECHEVERRA,
    skill_id::SUMMON_SPIRIT_DARK_HIGHER,
    skill_id::SUMMON_SPIRIT_LIGHT_HIGHER,
    skill_id::SUMMON_SPIRIT_WATER_HIGHER,
    skill_id::SUMMON_SPIRIT_FIRE_HIGHER,
    skill_id::SUMMON_BABY_DRAGON,
    skill_id::SUMMON_CASILLAS,
];
/// 72B9B0 逐列配对，顺序为冰、火、暗、光。
const LOWER: [i32; 4] = [60006, 60007, 60008, 60009];
const HIGHER: [i32; 4] = [60020, 60023, 60021, 60022];

#[derive(Default)]
pub(crate) struct Conditions {
    pub(crate) spirits: Vec<([u16; 2], i32)>,
    pub(crate) casillas: Option<(bool, i32)>,
    pub(crate) camera: Option<[i32; 3]>,
    pub(in crate::jobs) hp: [i32; 2],
    pay: Option<i32>,
}

/// 73529A…7352D2 只有下级精灵共用总数。上位同种检查命中后不会再计其他上位。
pub(crate) fn count(env: &PlayerSkillEnvironment, index: i32) -> i32 {
    let number = |id: &i32| env.summon_counts.get(id).copied().unwrap_or_default();
    if LOWER.contains(&index) {
        LOWER.iter().map(number).sum()
    } else {
        number(&index)
    }
}

/// 731190、738392、738484 的介质必须是已交付的精灵，需要逐只保留原世界顺序。
pub(crate) fn costs(
    env: &PlayerSkillEnvironment,
    index: i32,
    requirements: [i32; 2],
) -> Option<Vec<[u16; 2]>> {
    let mut result = Vec::new();
    has_spirits(env, index, requirements, |id| result.push(id)).then_some(result)
}

/// 施放预览只核对数量，不逐帧分配对象列表。实际交付沿相同顺序收集身份。
fn has_spirits(
    env: &PlayerSkillEnvironment,
    index: i32,
    [lower, higher]: [i32; 2],
    mut accept: impl FnMut([u16; 2]),
) -> bool {
    for (quantity, upper) in [(lower, false), (higher, true)] {
        if quantity <= 0 {
            continue;
        }
        let mut remaining = quantity;
        for &(id, mob) in &env.summoner.spirits {
            let matches = if upper {
                HIGHER.contains(&mob)
            } else {
                HIGHER
                    .iter()
                    .position(|&v| v == index)
                    .is_some_and(|i| LOWER[i] == mob)
            };
            if matches {
                accept(id);
                remaining -= 1;
                if remaining == 0 {
                    break;
                }
            }
        }
        if remaining > 0 {
            return false;
        }
    }
    true
}

/// 741548、73852F 在读取施法时间和持续时间后分别读取灵魂支配 L0 和 L1。
fn mastery(skills: &SkillCollection, modifier: &mut SkillModifierChain, column: i32) -> i32 {
    GetSkill(skills, UPGRADE_SUMMON_SKILL)
        .filter(|s| s.level > 0)
        .map_or(0, |s| GetLevelData(s, column, s.level, Some(modifier)))
}

/// 741270 追加指令优先于召唤条件，不再消耗资源。
fn casillas_sword(id: i32, env: &PlayerSkillEnvironment) -> bool {
    id == skill_id::SUMMON_CASILLAS && env.summoner.casillas == Some((true, casillas_phase::IDLE))
}

/// 741270…7417A2 先查总数和介质，再算卡西利亚斯的剩余生命。失败返回原提示编号。
fn check(
    s: &CNRDSkill,
    env: &PlayerSkillEnvironment,
    [hp, max]: [i32; 2],
) -> Result<Option<i32>, i32> {
    let mut modifier = &env.modifier;
    let index = GetIntData(s, 2, Some(&mut modifier));
    let limit = GetLevelData(s, 2, s.level, Some(&mut modifier));
    let requirements = [
        GetIntData(s, 7, Some(&mut modifier)),
        GetIntData(s, 8, Some(&mut modifier)),
    ];
    if count(env, index) >= limit {
        return Err(if LOWER.contains(&index) || index == 904 {
            0x837
        } else {
            1
        });
    }
    if !has_spirits(env, index, requirements, |_| {}) {
        return Err(if requirements[0] > 0 { 0x838 } else { 0x1de2 });
    }
    if s.index != skill_id::SUMMON_CASILLAS {
        return Ok(None);
    }
    let spent = GetLevelData(s, 4, s.level, Some(&mut modifier)).wrapping_mul(max) / 100;
    if hp <= spent {
        return Err(0xe0f);
    }
    Ok(Some(hp.wrapping_sub(spent)))
}

/// 快捷键使用绘制时的当前生命值，不能沿用上一帧输入前的扣血快照。
pub(in crate::jobs) fn shortcut(
    s: &CNRDSkill,
    r: &CharacterRuntime,
    env: &PlayerSkillEnvironment,
) -> Option<SkillShortcut> {
    if !SKILLS.contains(&s.index) {
        return None;
    }
    if !matches!(
        GetState(&r.action),
        CharacterState::Standing | CharacterState::Running
    ) {
        return Some(SkillShortcut::Disabled);
    }
    if casillas_sword(s.index, env) {
        return Some(SkillShortcut::InputOnly);
    }
    let Ok(max) = r.attributes.integer("[hp max]") else {
        return Some(SkillShortcut::Disabled);
    };
    Some(match check(s, env, [r.hp.value, max]) {
        Ok(_) => SkillShortcut::Use(SkillUseOptions::STANDARD),
        Err(_) => SkillShortcut::Disabled,
    })
}

/// 741270…7417A2。觉醒追加指令不经过 +78C，也不重复扣除材料和生命。
pub(super) fn process(
    input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
    queue: &mut StateRequestQueue,
    state: CharacterState,
    id: i32,
) -> Result<bool> {
    if !matches!(state, CharacterState::Standing | CharacterState::Running) {
        return Ok(false);
    }
    let env = &mut *input.environment;
    if casillas_sword(id, env) {
        AddSetStatePacketActiveObject(
            queue,
            CharacterState::for_job(MageState::CasillasSword),
            vec![i32::from(env.facing == MovementDirection::Right)],
            1,
            true,
        );
        return Ok(true);
    }
    let Some(s) = GetSkill(input.skills, id).filter(|s| s.level > 0) else {
        return Ok(false);
    };
    let pay = match check(s, env, env.summoner.hp) {
        Ok(remaining_hp) => remaining_hp,
        Err(key) => {
            env.outputs.push(PlayerSkillOutput::SummonNotice(key));
            return Ok(false);
        }
    };
    let time = input.casting_time(id)?;
    let prepare =
        time.wrapping_mul(100 - mastery(input.skills, &mut input.environment.modifier, 0)) / 100;
    if !input.use_skill(id, SkillUseOptions::STANDARD)? {
        return Ok(false);
    }
    input.environment.summoner.pay = pay;
    let args = Casting::arguments(
        id,
        prepare,
        input.static_skill_data(id, 4)?,
        input.static_skill_data(id, 3)?,
    );
    AddSetStatePacketActiveObject(queue, CharacterState::Casting, args.to_vec(), 1, true);
    Ok(true)
}

/// 74175D 按该技能的 S3 装入 CHR 动作对；追加指令固定使用第二对。
pub(super) fn load(pvf: &Archive, r: &mut CharacterRuntime) -> Result<()> {
    let mut pairs = [false; 4];
    for id in SKILLS {
        let Some(s) = GetSkill(&r.skills, id).filter(|s| s.level > 0) else {
            continue;
        };
        let i = usize::try_from(GetIntData(s, 3, None))?;
        *pairs.get_mut(i).context("invalid summon motion")? = true;
        if id == skill_id::SUMMON_CASILLAS {
            pairs[1] = true;
        }
    }
    for (i, active) in pairs.into_iter().enumerate() {
        if active {
            Casting::load_pair(pvf, r, i)?;
        }
    }
    Ok(())
}

/// 751C00…751FE2 仅部分契约拥有第二次出手语音。
fn voice(skill: i32, ready: bool) -> Option<&'static str> {
    Some(match (skill, ready) {
        (skill_id::SUMMON_SPIRIT_FIRE, true) => "WZ_SUMMON_ADOR",
        (skill_id::SUMMON_SPIRIT_WATER, true) => "WZ_SUMMON_NIAS",
        (skill_id::SUMMON_SPIRIT_DARK, true) => "WZ_SUMMON_STALKER",
        (skill_id::SUMMON_SPIRIT_LIGHT, true) => "WZ_SUMMON_WISP",
        (skill_id::SUMMON_HODOR, true) => "WZ_INVOKE",
        (skill_id::SUMMON_SANDOR, true) => "WZ_INVOKE_SANDOR",
        (skill_id::SUMMON_AUXO, true) => "WZ_INVOKE_AUXO",
        (skill_id::SUMMON_LUIS, true) => "WZ_INVOKE_LUIS",
        (skill_id::SUMMON_ECHEVERRA, true) => "WZ_INVOKE_ECHEVERRA",
        (skill_id::SUMMON_BABY_DRAGON, true) => "WZ_INVOKE_FREET",
        (skill_id::SUMMON_SPIRIT_DARK_HIGHER, true) => "WZ_SUMMON_DMURKER",
        (skill_id::SUMMON_SPIRIT_LIGHT_HIGHER, true) => "WZ_SUMMON_GLARINE",
        (skill_id::SUMMON_SPIRIT_WATER_HIGHER, true) => "WZ_SUMMON_AQUARESS",
        (skill_id::SUMMON_SPIRIT_FIRE_HIGHER, true) => "WZ_SUMMON_FHULK",
        (skill_id::SUMMON_CASILLAS, true) => "WZ_CASILLAS",
        (skill_id::SUMMON_SPIRIT_FIRE, false) => "SUMMON_ADOR",
        (skill_id::SUMMON_SPIRIT_WATER, false) => "SUMMON_NIAS",
        (skill_id::SUMMON_SPIRIT_DARK, false) => "SUMMON_STALKER",
        (skill_id::SUMMON_SPIRIT_LIGHT, false) => "SUMMON_WISP",
        (skill_id::SUMMON_HODOR, false) => "GBLN_INVOKE",
        (skill_id::SUMMON_SANDOR, false) => "SANDOR_INVOKE",
        (skill_id::SUMMON_AUXO, false) => "AUXO_INVOKE",
        (skill_id::SUMMON_LUIS, false) => "LUIS_INVOKE",
        (skill_id::SUMMON_ECHEVERRA, false) => "ECHEVERRA_INVOKE",
        _ => return None,
    })
}

/// 74175D 先查已学等级和经过装备、附加及 AI 修正的 S3，再允许撤下旧动作或清除召唤阵。
pub(super) fn validate_cast(
    r: &CharacterRuntime,
    cast: Casting,
    mut modifier: &SkillModifierChain,
) -> Result<()> {
    let s = GetSkill(&r.skills, cast.skill)
        .filter(|s| s.level > 0)
        .context("missing summon skill")?;
    ensure!(
        GetIntData(s, 3, Some(&mut modifier)) == cast.motion as i32,
        "invalid summon motion"
    );
    Ok(())
}

/// 751E88 → 738170。阵的技能等级、时间、MOB 等级锁定于出手，16h 还会重读属性。
pub(super) fn entered(
    r: &mut CharacterRuntime,
    cast: Casting,
    modifier: &mut SkillModifierChain,
    world: &mut ObjectWorld,
) -> Result<()> {
    world.skill_circle = None;
    let ready = cast.phase == CastingPhase::Preparing;
    if let Some(v) = voice(cast.skill, ready) {
        r.resources.play(v);
    }
    if ready {
        return Ok(());
    }
    let Some(owner) = r.network_identity else {
        return Ok(());
    };
    let s = GetSkill(&r.skills, cast.skill).context("missing summon skill")?;
    let index = GetIntData(s, 2, Some(modifier)).try_into()?;
    let level = GetLevelData(s, 0, s.level, Some(modifier));
    let limit = GetLevelData(s, 2, s.level, Some(modifier));
    let duration = GetLevelData(s, 3, s.level, Some(modifier))
        .wrapping_mul(100 + mastery(&r.skills, modifier, 1))
        / 100;
    let right = GetDirection(&r.resources) == MovementDirection::Right;
    let [x, y, _] = r.position();
    let style = GetIntData(s, 0, Some(modifier));
    let span = GetIntData(s, 5, Some(modifier));
    let effect = match style {
        0 => u8::try_from(GetIntData(s, 1, Some(modifier)) + 1)?,
        1 => 0,
        2 => {
            if cast.skill == skill_id::SUMMON_CASILLAS {
                6
            } else {
                0
            }
        }
        _ => anyhow::bail!("invalid summon style"),
    };
    let offset = if style == 2 { span } else { 100 };
    let target = [
        if right {
            x.wrapping_add(offset)
        } else {
            x.wrapping_sub(offset)
        },
        y,
        0,
    ];
    let link = u8::from(GetIntData(s, 6, Some(modifier)) == 1);
    world.skill_circle = Some(SkillCircle {
        skill: cast.skill,
        effect,
        count: GetLevelData(s, 1, s.level, Some(modifier)),
        diameter: if style == 0 { span } else { 0 },
        costs: [
            GetIntData(s, 7, Some(modifier)),
            GetIntData(s, 8, Some(modifier)),
        ],
        request: SummonRequest {
            owner,
            target,
            right,
            kind: Kind::Monster,
            index,
            level,
            limit,
            duration,
        },
        options: SummonOptions {
            flags: [link, 2, s.level.try_into()?],
            duration,
        },
        attack: std::array::from_fn(|i| GetLevelData(s, i as i32 + 4, s.level, Some(modifier))),
    });
    Ok(())
}

/// 738810…738921 在角色脚底登记四个独立的底层图形，按 S5 和原单精度系数缩放。
pub(super) fn spirit_effects(
    templates: &Summoning,
    world: &mut ObjectWorld,
    now: i32,
    position: [i32; 3],
    right: bool,
    span: i32,
) -> Result<()> {
    ensure!(!templates.spirit.is_empty(), "missing spirit effects");
    for clip in &templates.spirit {
        let mut graphic = clip.CreateDrawOnlyObject(now, position, right)?;
        graphic.ground = true;
        graphic.scale = span as f32 * (1.0 / 530.0);
        world.effects.push(graphic);
    }
    Ok(())
}

/// 749643…74977D 追加指令是独立状态。仅卡西利亚斯控制端会消费保存的向量。
pub(super) fn enter_command(
    r: &mut CharacterRuntime,
    entry: ActionEntryRequest,
    world: &mut ObjectWorld,
) -> Result<()> {
    ensure!(
        matches!(entry.arguments.as_slice(), [0 | 1])
            && GetSkillLevel(&r.skills, SUMMON_CASILLAS) > 0,
        "invalid Casillas command"
    );
    let [x, y, _] = r.position();
    let res = &mut r.resources;
    let body = res
        .motions
        .body_motion(ActionMotion::ThrowPrepare, 1)
        .context("missing command motion")?;
    r.character.begin_common_entry(GetState(&r.action), res);
    r.action.begin_common_entry(res);
    res.install_attack_info(None)?;
    res.motions.setCurrentAnimation(Some(body))?;
    CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
    r.movement
        .SetStaticSpeedInfo([RateSource::Fixed as i32; 2], [1000; 2], [1.; 2], &mut r.physics, res)?;
    r.movement
        .set_directions([MovementDirection::Stopped; 2], false, &mut r.physics, res)?;
    world.casillas_command = Some([
        casillas_phase::START,
        x + if GetDirection(res) == MovementDirection::Right {
            100
        } else {
            -100
        },
        y,
        entry.arguments[0],
    ]);
    res.play("WZ_CASILLAS_SWORD");
    crate::jobs::basic::finish_motion(r, entry)
}

/// 7416F4 成功使用后调用公共 HP 请求。73D6BE…73D759 按怪物的状态与阶段换动作。
pub(in crate::jobs) fn advance(
    r: &mut CharacterRuntime,
    conditions: &mut Conditions,
) -> Result<()> {
    if let Some(value) = conditions.pay.take() {
        r.request_hp(value, true)?;
    }
    if GetState(&r.action).job::<MageState>() != Some(MageState::CasillasSword) {
        return Ok(());
    }
    let stage = conditions.casillas.map_or(casillas_phase::IDLE, |(_, v)| v);
    let res = &mut r.resources;
    if (casillas_phase::DASH..casillas_phase::RETURN).contains(&stage) {
        let target = res
            .motions
            .body_motion(ActionMotion::ThrowRelease, 1)
            .context("missing Casillas command release")?;
        if GetCurrentAnimation(&res.motions).is_none_or(|(body, _)| body != target) {
            res.motions.setCurrentAnimation(Some(target))?;
            res.motions.restart(res.now_ms)?;
            CurrentAnimationProc(&mut res.motions, res.now_ms)?;
        }
    } else if !(casillas_phase::START..casillas_phase::RETURN).contains(&stage)
        && r.controlling
        && res.GetStateTimer() >= 1000
    {
        AddSetStatePacketActiveObject(&mut r.queue, CharacterState::Standing, vec![], 0, true);
    }
    Ok(())
}

use crate::{
    character::equipment_effects::{AuraActor, AuraChanges, CNRDAuraModule},
    jobs::player::{EffectAnimation, PlayerCharacter, PlayerEffects},
};
use dnf_pvf::equipment::ItemAura;

#[derive(Default)]
pub(in crate::jobs) struct Summoning {
    spirit: Vec<EffectClip>,
    module: Option<CNRDAuraModule>,
    visual: Option<usize>,
}

impl Summoning {
    /// 5D8E8B 只分配一份强化图形。5D8D30 只在前景调用 AD9230，方向参数固定传零。
    pub(super) fn load(
        &mut self,
        pvf: &Archive,
        r: &CharacterRuntime,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        if self.spirit.is_empty()
            && SKILLS.iter().any(|id| {
                GetSkill(&r.skills, *id)
                    .is_some_and(|s| s.level > 0 && matches!(GetIntData(s, 0, None), 0 | 1))
            })
        {
            self.spirit = [
                "character/mage/effect/animation/summonspirit1.ani",
                "character/mage/effect/animation/summonspirit2.ani",
                "character/mage/effect/animation/summonspirit3.ani",
                "character/mage/effect/animation/summonspirit4.ani",
            ]
            .into_iter()
            .map(|path| EffectClip::load(pvf, path))
            .collect::<Result<_>>()?;
        }
        let active = Self::has_aura(r);
        if !active {
            self.reset();
        }
        if let Some(i) = self.visual {
            fx.status_layers[i].attached = active;
        } else if active {
            let path = "character/mage/effect/animation/summonmonsterauraarea.ani";
            let mut animation = EffectClip::load(pvf, path)?.start(r.resources.now_ms)?;
            animation.detach_on_finish = false;
            self.visual = Some(fx.status_layers.len());
            fx.status_layers.push(EffectAnimation {
                variation: None,
                ground: false,
                alpha: None,
                layer: 0,
                animation,
                path: path.into(),
                attached: true,
                offset: [0; 2],
                scale: 1.,
            });
        }
        Ok(())
    }

    /// 5D8D34 对附加状态内的独立时钟调用 ADABE0，完成后仍反复绘制最后一帧。
    pub(super) fn advance(&self, fx: &mut PlayerEffects, now: i32) -> Result<()> {
        if let Some(i) = self.visual
            && let Some(layer) = fx.status_layers.get_mut(i)
            && layer.attached
        {
            AnimationProc(&mut layer.animation, now)?;
        }
        Ok(())
    }

    /// 过门保持被动技能，清空旧地图编号与最近扫描时间。
    pub(in crate::jobs) fn reset(&mut self) {
        self.module = None;
    }
}

impl PlayerCharacter {
    /// 753ADB、5D8CB0、5D9070。只检查 211h、同队和死亡标志，队友的召唤兽也可受益。
    pub(crate) fn advance_summon_aura(
        &mut self,
        now: i32,
        owner: AuraActor,
        actors: impl Iterator<Item = AuraActor>,
        changes: &mut AuraChanges,
    ) {
        let Some(mage) = self.profession.mage_mut() else {
            return;
        };
        mage.summoning.advance_summon_aura(
            &self.runtime,
            &mut self.skill_environment.modifier,
            now,
            owner,
            actors,
            changes,
        );
    }
}

/// 753ADB 召唤兽强化，视觉附层与实际受体按同一有效等级更新。
use crate::jobs::constants::mage::SUMMON_MONSTER_AURA;

impl Summoning {
    /// 预筛不提前遍历怪物，也不以施法者自己的召唤数量限制队友。
    pub(in crate::jobs) fn has_aura(r:&CharacterRuntime)->bool {
        GetSkillLevel(&r.skills,SUMMON_MONSTER_AURA)>0
    }

    /// 5D9056…5D9068 只按原施放者的有效等级建立光环。按扫描结果维护同队召唤物的属性。
    fn advance_summon_aura(
        &mut self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        now: i32,
        owner: AuraActor,
        actors: impl Iterator<Item = AuraActor>,
        changes: &mut AuraChanges,
    ) {
        let Some(s) = GetSkill(&r.skills, SUMMON_MONSTER_AURA).filter(|s| s.level > 0 && !owner.excluded) else {
            self.reset();
            return;
        };
        let mut col = |i| GetLevelData(s, i, s.level, Some(&mut *modifier));
        let radius = col(0) / 2;
        let attack = col(1) as f32 * 0.1;
        let defense = col(2) as f32 * 0.1;
        let rows = [
            stat::PHYSICAL_ATTACK,
            stat::MAGICAL_ATTACK,
            stat::PHYSICAL_DEFENSE,
            stat::MAGICAL_DEFENSE,
        ]
        .map(|kind| {
            crate::global::status::CreateChangeStatus(
                kind,
                true,
                if matches!(kind, stat::PHYSICAL_ATTACK | stat::MAGICAL_ATTACK) {
                    attack
                } else {
                    defense
                },
            )
        });
        let module = self.module.get_or_insert_with(|| {
            CNRDAuraModule::new(
                ItemAura {
                    radius,
                    change: rows[0].clone(),
                },
                None,
                None,
            )
        });
        module.aura.radius = radius;
        let source = crate::character::equipment_effects::AuraSource {
            actor: owner.identity,
            object: None,
        };
        if module.scan_field_iter(now, 250, owner, actors, false, 0x11, source, changes) {
            for &target in &module.members {
                // 5D9056..5D9068 新值小于等于既有值时返回真，5781B5 保留旧来源。
                changes.maintain_changes(
                    source,
                    target,
                    0x11,
                    |old| attack <= old,
                    |_| {
                        let [a, b, c, d] = rows.clone();
                        ([a, b], Some(c), Some(d))
                    },
                );
            }
        }
    }
}
