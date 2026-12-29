//! CNGunner 的限时附加对象和 BulletBuff。按次消耗的银弹独立于枪械和已发射对象。
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        casting::Casting,
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        runtime_resources::CharacterResources,
        skill_availability::{SkillAvailabilityAccess, SkillAvailabilityState},
        skill_control::{PlayerSkillControl, PlayerSkillInput},
        skill_use::SkillUseOptions,
        state::{CastingPhase, CharacterState, GravityMode},
        weapon::GunnerWeapon,
    },
    jobs::{
        basic,
        common::{PartyEffect, TimedEffect},
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    particle_scene::{GraphicSource, MotionEmitter},
    passive_object::{AttachedAnimation, EffectClip, ObjectDefinition, PassiveObject},
    skill::{CNRDSkill, SkillModifierChain},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::Archive;
use std::sync::Arc;

const SILVER: i32 = 30;
const AIR: i32 = 33;
pub(super) const SLIDE: i32 = 37;

/// 726B11 的第二对投掷动作与两种增益的附层各加载一次，重发技能表不追加重复的绘制槽。
pub(in crate::jobs) fn load(
    a: &Archive,
    r: &mut CharacterRuntime,
    fx: &mut PlayerEffects,
    female: bool,
) -> Result<()> {
    if fx.gunner_layers.is_some() {
        return Ok(());
    }
    Casting::load_pair(a, r, 1)?;
    let start = fx.animations.len();
    // 7175C0 选取空射附层。71C889…71C8CF 浮空铲共用 ANI，偏移由绘制器随朝向镜像。
    let jump = if female {
        "character/gunner/effect/animation/stayonjumpshootat.ani"
    } else {
        "character/gunner/effect/animation/stayonjumpshoot.ani"
    };
    for (path, offset) in [
        (jump, [0, 0]),
        (
            "character/gunner/effect/animation/aerialdashattack.ani",
            if female { [-7, -5] } else { [0, 0] },
        ),
    ] {
        let clip = EffectClip::load(a, path)?;
        fx.animations.push(EffectAnimation {
            variation: None,
            ground: false,
            alpha: None,
            layer: 1,
            path: path.to_owned(),
            animation: clip.start(r.resources.now_ms)?,
            attached: false,
            offset,
            scale: 1.,
        });
    }
    fx.gunner_layers = Some([start, start + 1]);
    Ok(())
}

/// 70BC30 和 70C3A8 在状态退出撤掉先前的动作层，独立的尘土和粒子仍走场景时钟。
pub(in crate::jobs) fn detach(fx: &mut PlayerEffects) {
    if let Some(slots) = fx.gunner_layers {
        for slot in slots {
            fx.animations[slot].attached = false;
        }
    }
}

/// 7175FD 和 71C8A1 对本次动作单独重启动画，附层不拥有攻击框。
pub(super) fn attach(r: &CharacterRuntime, fx: &mut PlayerEffects, slide: bool) -> Result<()> {
    let slot = fx.gunner_layers.context("gunner effect slots missing")?[usize::from(slide)];
    let layer = &mut fx.animations[slot];
    layer.animation.restart(r.resources.now_ms)?;
    layer.animation.set_speed(r.resources.animation_percent)?;
    layer.animation.advance(r.resources.now_ms)?;
    layer.attached = true;
    Ok(())
}

/// 702420 的状态 0 和 11 共用 FE81BC、FE818C 中的入口。选择目标时沿用公共施法的再次按键。
pub(in crate::jobs) fn enable(
    s: &SkillAvailabilityState,
    access: &mut impl SkillAvailabilityAccess,
) -> Result<()> {
    if matches!(s.state, CharacterState::Standing | CharacterState::Running) {
        for id in [AIR, SLIDE, SILVER] {
            access.set_optional_skill_enabled(id, true)?;
        }
    }
    Ok(())
}

/// 726A19…726BC1，静态第零列是出手时间，第 1 列的一半只在开启弹药支援时传入。
fn arguments(skill: &CNRDSkill, env: &mut PlayerSkillEnvironment, supply: bool) -> Vec<i32> {
    let mut v = vec![
        0,
        0,
        SILVER,
        skill.casting_time(env),
        skill.static_data(0, Some(env)),
        1,
        4,
        4,
        1000,
        1000,
    ];
    if supply {
        v.push(skill.static_data(1, Some(env)) / 2);
    }
    v
}

/// 721D4B 和 726A20，使用动作只匹配一次，公共使用入口负责 MP、耐久和使用通知。
pub(in crate::jobs) fn process(
    control: &CommonActionControl,
    input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
    queue: &mut StateRequestQueue,
) -> Result<bool> {
    if !basic::ground_skill_allowed(control) || control.state == CharacterState::NormalAttack {
        return Ok(false);
    }
    for id in [AIR, SLIDE] {
        if basic::request_skill(input, queue, id, CharacterState::Buff, &[id])? {
            return Ok(true);
        }
    }
    if input.match_skill(SILVER)?.is_none()
        || !input.use_skill(SILVER, SkillUseOptions::STANDARD)?
    {
        return Ok(false);
    }
    let supply = input.skills.skills.get(&82).is_some_and(|s| s.level > 0);
    let args = arguments(&input.skills.skills[&SILVER], input.environment, supply);
    Ok(queue.request(CharacterState::Casting, args, 1, true, false))
}

/// 719FF2、71A014 的状态十四仅接收此处两项，银弹走状态十。
pub(in crate::jobs) fn accepts(id: i32) -> bool {
    matches!(id, AIR | SLIDE)
}

/// 719F82 的语音与公共读条属于同一施放阶段。
pub(in crate::jobs) fn start(id: i32, res: &mut CharacterResources, female: bool) {
    match id {
        AIR => res.play(if female { "FG_SKYSHOT" } else { "GN_AIRSHOT" }),
        SLIDE => res.play(if female {
            "FG_HIGH_SLIDING"
        } else {
            "GN_BINGO"
        }),
        _ => {}
    }
}

/// 7288E6…728A6E 在退出施放时缓存空中射击的伤害，滑铲浮空力和跳射上限到动作中再取。
pub(in crate::jobs) fn finish(
    s: &CNRDSkill,
    env: &mut PlayerSkillEnvironment,
    effect: &mut TimedEffect,
) -> Result<()> {
    effect.icon = match s.index {
        AIR => {
            effect.parameters[0] = s.level_data(1, s.level, Some(env));
            17
        }
        SLIDE => 18,
        _ => anyhow::bail!("invalid gunner buff"),
    };
    effect.duration = s.level_data(0, s.level, Some(env));
    effect.clear_on_death = false;
    Ok(())
}

/// 718FB8 根据首段技能识别本次施法，后续只接受同一次银弹的阶段切换。
pub(in crate::jobs) fn handles(r: &CharacterRuntime, entry: &ActionEntryRequest) -> bool {
    entry.state == CharacterState::Casting
        && (matches!(entry.arguments.as_slice(), [0, 0, SILVER, ..])
            || entry.arguments.first() != Some(&0)
                && r.casting
                    .is_some_and(|c| c.skill == SILVER && c.item_style == 0))
}

/// 70C60D…70C636 只在控制端实际离开施法阶段才重设冷却，包含被打断的路径。
pub(in crate::jobs) fn leave(
    r: &mut CharacterRuntime,
    env: &mut PlayerSkillEnvironment,
) -> Result<()> {
    if matches!(env.job, 2 | 5)
        && r.controlling
        && r.casting
            .is_some_and(|c| c.item_style == 0 && c.skill == SILVER)
    {
        r.skills.start_cool_time(
            SILVER,
            crate::skill::CoolTimeRequest {
                level: -1,
                multiplier: 1.,
                duration_override_ms: None,
                now_ms: r.resources.now_ms,
            },
            Some(&mut env.owner()),
        )?;
    }
    Ok(())
}

impl PlayerCharacter {
    /// 4E7D64、6FDFE0 对弹药支援排除非神枪手队员，原顺序分配剩余目标。
    pub fn casting_bullets(&self) -> bool {
        matches!(self.skill_environment.job, 2 | 5)
            && self
                .runtime
                .casting
                .is_some_and(|c| c.skill == SILVER && c.item_style == 0)
    }
}

/// 5D1540、5D16A0、5D1730 把施放者的次数和两列倍率写入目标附加对象。
#[derive(Clone, Copy)]
pub(in crate::jobs) struct BulletBuff {
    count: i32,
    bonus: [i32; 2],
}
impl BulletBuff {
    /// 719D5B 先取扩充弹匣，再读取本次的技能等级和攻击力，不借用目标武器修正。
    fn read(r: &CharacterRuntime, env: &mut PlayerSkillEnvironment) -> Self {
        let s = &r.skills.skills[&SILVER];
        let extra = r
            .skills
            .skills
            .get(&49)
            .filter(|s| s.level > 0)
            .map_or(0, |s| s.level_data(0, s.level, Some(env)));
        Self {
            count: s.level_data(0, s.level, Some(env)).wrapping_add(extra),
            bonus: [
                s.attack_percent(1, Some(env)).wrapping_sub(100),
                s.attack_percent(2, Some(env)),
            ],
        }
    }
    /// 719D1F 重装时替换原有附加对象，不把已射出的子弹重新绑定到新等级。
    pub(in crate::jobs) fn apply(self, r: &mut CharacterRuntime, now: i32) -> Result<()> {
        // 719E01 → DD5824+50 → 57909B 将 +52 置零，支援给队友的银弹沿用同一参数。
        r.common_skills
            .counted_effect(SILVER, self.count, self.bonus, 15, false, now, r.height)?;
        r.resources.play(crate::jobs::common::ICON_SOUND);
        Ok(())
    }
}

/// 719BBA…719E36 预备只播放语音。确认出手才在施放者或已选择的队友身上装填。
pub(in crate::jobs) fn cast(
    r: &mut CharacterRuntime,
    entry: ActionEntryRequest,
    env: &mut PlayerSkillEnvironment,
) -> Result<()> {
    let s = r
        .skills
        .skills
        .get(&SILVER)
        .filter(|s| s.level > 0 && !r.hp.dead)
        .context("silver bullet unavailable")?;
    let supply = r.skills.skills.get(&82).is_some_and(|s| s.level > 0);
    let target = match entry.arguments.as_slice() {
        [0, ..] => {
            ensure!(
                entry.arguments == arguments(s, env, supply),
                "invalid silver bullet parameters"
            );
            None
        }
        [1] => None,
        [2] if supply => None,
        [1, id] if supply => {
            let cast = r.personal_cast().context("missing bullet selection")?;
            let (target, distance) = cast
                .targets
                .into_iter()
                .flatten()
                .find(|(k, _)| i32::from(k[1]) == *id)
                .context("missing bullet recipient")?;
            ensure!(distance < cast.range, "bullet recipient out of range");
            Some(target)
        }
        _ => anyhow::bail!("invalid silver bullet phase"),
    };
    let cast = Casting::enter_with_rate(r, entry, 4, 1)?;
    match cast.phase {
        CastingPhase::Preparing => r.resources.play(if env.job == 5 {
            "FG_SSHOT"
        } else {
            "GN_SILVERSHOT"
        }),
        CastingPhase::Casting => {
            r.resources.play("BUFF_SILVERSHOT");
            let ammo = BulletBuff::read(r, env);
            if let Some(target) = target.filter(|k| Some(*k) != r.network_identity) {
                r.common_skills.party_effect = Some(PartyEffect {
                    nen: None,
                    recovery_visual: None,
                    target,
                    skill: SILVER,
                    bullets: Some(ammo),
                    changes: vec![],
                    duration: 0,
                    restore: None,
                    sound: "BUFF_SILVERSHOT",
                });
            } else {
                ammo.apply(r, r.resources.now_ms)?;
            }
        }
        CastingPhase::Recovery => {}
        _ => anyhow::bail!("invalid silver bullet phase"),
    }
    Ok(())
}

/// 6FF160 的附加次数按当前枪械子类型选第 2…6 列，与实际装备的基础次数相加。
pub(super) fn jump_limit(
    r: &CharacterRuntime,
    kind: GunnerWeapon,
    base: i32,
    modifier: &mut SkillModifierChain,
) -> i32 {
    if r.common_skills.active(AIR)
        && let Some(s) = r.skills.skills.get(&AIR)
    {
        return base.wrapping_add(s.level_data(2 + i32::from(kind), s.level, Some(modifier)));
    }
    base
}

/// 71746F、7176B7 在拔枪和每发准备期停住水平移动与重力，71C0DE 出膛再恢复重力。
pub(super) fn hover(r: &mut CharacterRuntime, fx: &mut PlayerEffects, firing: bool) -> Result<()> {
    if !r.common_skills.active(AIR) {
        return Ok(());
    }
    if firing {
        attach(r, fx, false)?;
    }
    CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
    basic::directions(r, [MovementDirection::Stopped; 2])?;
    r.action
        .set_gravity(GravityMode::Explicit, 0, &mut r.physics, &mut r.resources)?;
    r.physics.set_velocity(2, 0.)?;
    Ok(())
}

/// 728EE0 返回枪口的 variation 下标，最后一发先创建枪口再扣次数。
pub(super) fn variation(r: &CharacterRuntime) -> u32 {
    if r.common_skills.parameters(SILVER).is_some() {
        3
    } else {
        4
    }
}

/// 一个武器子类共享一份子弹附层和三种发射方向。每个对象独立创建 MotionEmitter。
pub(super) struct AmmoResources {
    pub kind: GunnerWeapon,
    bullet: Option<EffectClip>,
    trails: Option<[Arc<GraphicSource>; 3]>,
    arrow: Option<Arc<EffectClip>>,
    normal_arrow: Option<Arc<EffectClip>>,
    light: Arc<ObjectDefinition>,
}

impl AmmoResources {
    /// 677291 的原表把左轮和自动手枪映射到相同的附层，手炮没有附层与粒子。
    pub fn load(a: &Archive, kind: GunnerWeapon) -> Result<Self> {
        let path = match kind {
            GunnerWeapon::Revolver | GunnerWeapon::AutomaticPistol => {
                Some("character/gunner/effect/animation/bullet/silverpistol.ani")
            }
            GunnerWeapon::Rifle => {
                Some("character/gunner/effect/animation/bullet/silvermusket.ani")
            }
            GunnerWeapon::Bowgun => {
                Some("character/gunner/effect/animation/bullet/silverbowgun.ani")
            }
            GunnerWeapon::HandCannon => None,
        };
        let bullet = path.map(|p| EffectClip::load(a, p)).transpose()?;
        let trails = if bullet.is_some() {
            let normal = GraphicSource::load(
                a,
                "character/gunner/effect/particle/silverbulletparticle.ptl",
            )?;
            let mut paths = [normal.clone(), normal.clone(), normal];
            for (i, pitch) in [(1, -30), (2, -45)] {
                Arc::make_mut(&mut paths[i]).parameters().rotation[1] = pitch;
            }
            Some(paths)
        } else {
            None
        };
        let arrow = (kind == GunnerWeapon::Bowgun)
            .then(|| {
                EffectClip::load(
                    a,
                    "character/gunner/effect/animation/hiteffect/silverbowgun.ani",
                )
                .map(Arc::new)
            })
            .transpose()?;
        Ok(Self {
            kind,
            bullet,
            trails,
            arrow,
            normal_arrow: (kind == GunnerWeapon::Bowgun)
                .then(|| {
                    EffectClip::load(
                        a,
                        "character/gunner/effect/animation/hiteffect/normalbowgun.ani",
                    )
                    .map(Arc::new)
                })
                .transpose()?,
            light: Arc::new(ObjectDefinition::load(a, 42006)?),
        })
    }

    /// 679AA9 每个已分配对象扣一次。677B1D 先将空中倍率乘原攻击，677D0D 再替换弹体的无属性。
    pub fn install(
        &self,
        o: &mut PassiveObject,
        r: &mut CharacterRuntime,
        skill: Option<i32>,
        mode: usize,
    ) -> Result<()> {
        if mode == 2
            && let Some([bonus, _]) = r.common_skills.parameters(AIR)
            && let Some(attack) = &mut o.attack
        {
            basic::multiply_skill_damage(attack, bonus);
        }
        let now = r.resources.now_ms;
        let silver = r.common_skills.consume(SILVER, now).is_some();
        let visible = !matches!(skill, Some(6 | 9 | 64 | 72));
        if let Some(clip) = if silver {
            &self.arrow
        } else {
            &self.normal_arrow
        } {
            o.install_arrow(clip.clone(), !visible);
        }
        if !silver {
            return Ok(());
        }
        // 679AC4 先扣次数，677D3D 再用 6FD910 查询。末发仍是银弹，但 +898/+89C 保持 6761EE 的零初值。
        let bonus = r.common_skills.parameters(SILVER).unwrap_or_default();
        if let Some(attack) = &mut o.attack {
            attack.elemental_properties.remove(&4);
            attack.elemental_properties.insert(3);
        }
        o.install_silver(bonus, self.light.clone());
        if visible && let (Some(clip), Some(trails)) = (&self.bullet, &self.trails) {
            o.attached.push(AttachedAnimation {
                offset: [0; 2],
                scale: 1.,
                ground: false,
                path: clip.path.into(),
                clock: clip.start(now)?,
                layer: 1,
            });
            o.motion_emitters
                .push(MotionEmitter::new(&trails[mode], o.position(), 1., now));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
