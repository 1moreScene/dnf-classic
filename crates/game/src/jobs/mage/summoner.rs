//! 741270 的 15 个召唤入口。先按 7350B0 查数量，再把控制端和接收端共同的声明交给 48024。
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

pub(super) const SKILLS: [i32; 15] = [21, 22, 23, 24, 25, 44, 45, 46, 47, 76, 77, 78, 79, 80, 82];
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
    skills
        .skills
        .get(&75)
        .filter(|s| s.level > 0)
        .map_or(0, |s| s.level_data(column, s.level, Some(modifier)))
}

/// 741270 追加指令优先于召唤条件，不再消耗资源。
fn casillas_sword(id: i32, env: &PlayerSkillEnvironment) -> bool {
    id == 82 && env.summoner.casillas == Some((true, -1))
}

/// 741270…7417A2 先查总数和介质，再算卡西利亚斯的剩余生命。失败返回原提示编号。
fn check(
    s: &CNRDSkill,
    env: &PlayerSkillEnvironment,
    [hp, max]: [i32; 2],
) -> Result<Option<i32>, i32> {
    let mut modifier = &env.modifier;
    let index = s.static_data(2, Some(&mut modifier));
    let limit = s.level_data(2, s.level, Some(&mut modifier));
    let requirements = [
        s.static_data(7, Some(&mut modifier)),
        s.static_data(8, Some(&mut modifier)),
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
    if s.index != 82 {
        return Ok(None);
    }
    let spent = s
        .level_data(4, s.level, Some(&mut modifier))
        .wrapping_mul(max)
        / 100;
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
        r.action.state,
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
        queue.request(
            CharacterState::for_job(MageState::CasillasSword),
            vec![i32::from(env.facing == MovementDirection::Right)],
            1,
            true,
            false,
        );
        return Ok(true);
    }
    let Some(s) = input.skills.skills.get(&id).filter(|s| s.level > 0) else {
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
    queue.request(CharacterState::Casting, args.to_vec(), 1, true, false);
    Ok(true)
}

/// 74175D 按该技能的 S3 装入 CHR 动作对；追加指令固定使用第二对。
pub(super) fn load(pvf: &Archive, r: &mut CharacterRuntime) -> Result<()> {
    let mut pairs = [false; 4];
    for id in SKILLS {
        let Some(s) = r.skills.skills.get(&id).filter(|s| s.level > 0) else {
            continue;
        };
        let i = usize::try_from(s.static_data(3, None))?;
        *pairs.get_mut(i).context("invalid summon motion")? = true;
        if id == 82 {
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
        (21, true) => "WZ_SUMMON_ADOR",
        (22, true) => "WZ_SUMMON_NIAS",
        (23, true) => "WZ_SUMMON_STALKER",
        (24, true) => "WZ_SUMMON_WISP",
        (25, true) => "WZ_INVOKE",
        (44, true) => "WZ_INVOKE_SANDOR",
        (45, true) => "WZ_INVOKE_AUXO",
        (46, true) => "WZ_INVOKE_LUIS",
        (47, true) => "WZ_INVOKE_ECHEVERRA",
        (80, true) => "WZ_INVOKE_FREET",
        (76, true) => "WZ_SUMMON_DMURKER",
        (77, true) => "WZ_SUMMON_GLARINE",
        (78, true) => "WZ_SUMMON_AQUARESS",
        (79, true) => "WZ_SUMMON_FHULK",
        (82, true) => "WZ_CASILLAS",
        (21, false) => "SUMMON_ADOR",
        (22, false) => "SUMMON_NIAS",
        (23, false) => "SUMMON_STALKER",
        (24, false) => "SUMMON_WISP",
        (25, false) => "GBLN_INVOKE",
        (44, false) => "SANDOR_INVOKE",
        (45, false) => "AUXO_INVOKE",
        (46, false) => "LUIS_INVOKE",
        (47, false) => "ECHEVERRA_INVOKE",
        _ => return None,
    })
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
    let s = r
        .skills
        .skills
        .get(&cast.skill)
        .filter(|s| s.level > 0)
        .context("missing summon skill")?;
    ensure!(
        s.static_data(3, Some(modifier)) == cast.motion as i32,
        "invalid summon motion"
    );
    if let Some(v) = voice(cast.skill, ready) {
        r.resources.play(v);
    }
    if ready {
        return Ok(());
    }
    let Some(owner) = r.network_identity else {
        return Ok(());
    };
    let index = s.static_data(2, Some(modifier)).try_into()?;
    let level = s.level_data(0, s.level, Some(modifier));
    let limit = s.level_data(2, s.level, Some(modifier));
    let duration = s
        .level_data(3, s.level, Some(modifier))
        .wrapping_mul(100 + mastery(&r.skills, modifier, 1))
        / 100;
    let right = r.resources.facing == MovementDirection::Right;
    let [x, y, _] = r.position();
    let style = s.static_data(0, Some(modifier));
    let span = s.static_data(5, Some(modifier));
    let effect = match style {
        0 => u8::try_from(s.static_data(1, Some(modifier)) + 1)?,
        1 => 0,
        2 => {
            if cast.skill == 82 {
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
    let link = u8::from(s.static_data(6, Some(modifier)) == 1);
    world.skill_circle = Some(SkillCircle {
        skill: cast.skill,
        effect,
        count: s.level_data(1, s.level, Some(modifier)),
        diameter: if style == 0 { span } else { 0 },
        costs: [
            s.static_data(7, Some(modifier)),
            s.static_data(8, Some(modifier)),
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
        attack: std::array::from_fn(|i| s.level_data(i as i32 + 4, s.level, Some(modifier))),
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
        let mut graphic = clip.independent(now, position, right)?;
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
            && r.skills.skills.get(&82).is_some_and(|s| s.level > 0),
        "invalid Casillas command"
    );
    let [x, y, _] = r.position();
    let res = &mut r.resources;
    let body = res
        .motions
        .body_motion(ActionMotion::ThrowPrepare, 1)
        .context("missing command motion")?;
    r.character.begin_common_entry(r.action.state, res);
    r.action.begin_common_entry(res);
    res.install_attack_info(None)?;
    res.motions.select_body(Some(body))?;
    CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
    r.movement
        .set_rates([0; 2], [1000; 2], [1.; 2], &mut r.physics, res)?;
    r.movement
        .set_directions([MovementDirection::Stopped; 2], false, &mut r.physics, res)?;
    world.casillas_command = Some([
        0,
        x + if res.facing == MovementDirection::Right {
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
    if r.action.state.job::<MageState>() != Some(MageState::CasillasSword) {
        return Ok(());
    }
    let stage = conditions.casillas.map_or(-1, |(_, v)| v);
    let res = &mut r.resources;
    if (2..4).contains(&stage) {
        let target = res
            .motions
            .body_motion(ActionMotion::ThrowRelease, 1)
            .context("missing Casillas command release")?;
        if res.motions.current().is_none_or(|(body, _)| body != target) {
            res.motions.select_body(Some(target))?;
            res.motions.restart(res.now_ms)?;
            res.motions.advance(res.now_ms)?;
        }
    } else if !(0..4).contains(&stage)
        && r.controlling
        && res.now_ms.wrapping_sub(res.state_started_ms) >= 1000
    {
        r.queue
            .request(CharacterState::Standing, vec![], 0, true, false);
    }
    Ok(())
}

use crate::{
    character::equipment_effects::{AuraActor, AuraChanges, CNRDAuraModule},
    jobs::player::{EffectAnimation, PlayerCharacter, PlayerEffects},
};
use dnf_pvf::equipment::{ChangeStatus, ItemAura};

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
                r.skills
                    .skills
                    .get(id)
                    .is_some_and(|s| s.level > 0 && matches!(s.static_data(0, None), 0 | 1))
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
        let active = r.skills.skills.get(&48).is_some_and(|s| s.level > 0);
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
            layer.animation.advance_visual(now)?;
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
        let Some(mage) = &mut self.mage else {
            return;
        };
        let Some(s) = self
            .runtime
            .skills
            .skills
            .get(&48)
            .filter(|s| s.level > 0 && !owner.excluded)
        else {
            mage.summoning.reset();
            return;
        };
        let mut col = |i| s.level_data(i, s.level, Some(&mut self.skill_environment.modifier));
        let radius = col(0) / 2;
        let attack = col(1) as f32 * 0.1;
        let defense = col(2) as f32 * 0.1;
        let rows = [4, 31, 5, 32].map(|kind| ChangeStatus {
            kind,
            percent: true,
            value: if matches!(kind, 4 | 31) {
                attack
            } else {
                defense
            },
        });
        let module = mage.summoning.module.get_or_insert_with(|| {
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
