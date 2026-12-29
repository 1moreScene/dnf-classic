//! 7220A1、71623C 和 71B13C。沿用末发拔枪，蓄力阶段及收发都以原枪手的射击时钟为准。
use super::{Gunner, Shot, Stage};
use crate::{
    character::{
        StateRequestQueue,
        actions::CommonActionControl,
        charge::{ChargeInput, ChargeTime, SkillHold},
        movement::MovementDirection,
        player_skill_environment::PlayerSkillEnvironment,
        runtime::CharacterRuntime,
        skill_control::PlayerSkillControl,
        state::CharacterState,
    },
    jobs::{
        basic,
        gunner::GunnerState,
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    passive_object::{EffectClip, ObjectDefinition, ObjectWorld, moving},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{
    ParticleMovement, PassiveObjectPacket, SkillEffectPacket, passive_network,
};
use dnf_pvf::{Archive, particle::ParticleDocument};
use std::{collections::BTreeSet, sync::Arc};

pub(super) const NAPALM: i32 = 53;
const BOMB: u16 = 22209;
const PHOTON: u16 = 22258;
type Packet = PassiveObjectPacket<ParticleMovement>;

/// 对应 +3A48、+3A4C、+3A50。第一次松手和超时都只生成一次四字节通知。
#[derive(Default)]
struct Charge {
    draw: i32,
    limit: i32,
    hold: i32,
    phase: u8,
    input: Option<i32>,
    released: Option<i32>,
}

pub(super) struct Napalm {
    keys: ChargeInput,
    pressed: bool,
    state: Option<Charge>,
    flash: EffectClip,
    layers: [EffectClip; 4],
    layer: Option<usize>,
    path: Arc<ParticleDocument>,
    definition: Arc<ObjectDefinition>,
    outgoing: Option<SkillEffectPacket<4>>,
    expected: Option<Packet>,
}

impl Napalm {
    /// 4DFB40 的第零组和 DDB9A8 的独立枪口光。加载枪械时创建，动画实例复用角色附层。
    pub(super) fn load(a: &Archive, female: bool) -> Result<Self> {
        Ok(Self {
            keys: Default::default(),
            pressed: false,
            state: None,
            layer: None,
            outgoing: None,
            expected: None,
            // 71B162 在 DDB9A8 和 DDB9F8 之间选择。两者共用 DDB978 指向的 PTL。
            flash: EffectClip::load(a, if female {
                "character/gunner/effect/animation/atnapalmbombshoot.ani"
            } else {
                "character/gunner/effect/animation/napalmbombshoot.ani"
            })?,
            layers: [
                EffectClip::load(a, "character/mage/effect/animation/magiconcharge01.ani")?,
                EffectClip::load(a, "character/mage/effect/animation/magiconcharge02.ani")?,
                EffectClip::load(a, "character/mage/effect/animation/magicfullcharge01.ani")?,
                EffectClip::load(a, "character/mage/effect/animation/magicfullcharge02.ani")?,
            ],
            definition: Arc::new(ObjectDefinition::load(a, u32::from(if female { PHOTON } else { BOMB }))?),
            path: moving::load_motion(a, "character/gunner/particle/napalmbomb.ptl")?,
        })
    }

    /// 4DFD50 组内顺序和阶段切换与格斗家、魔法师共用。换枪时重新定位该角色已分配的四个槽。
    fn charge_effect(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        full: Option<bool>,
        at: [i32; 2],
    ) -> Result<()> {
        if self.layer.is_none() && full.is_some() {
            let start = fx.animations.len();
            self.layer = fx.animations.windows(4).position(|layers| {
                layers
                    .iter()
                    .zip(&self.layers)
                    .all(|(a, b)| a.path == b.path)
            });
            if self.layer.is_none() {
                for layer in &self.layers {
                    fx.animations.push(EffectAnimation {
                        variation: None,
                        ground: false,
                        alpha: None,
                        layer: 1,
                        path: layer.path.into(),
                        animation: layer.start(r.resources.now_ms)?,
                        attached: false,
                        offset: [0; 2],
                        scale: 1.,
                    });
                }
                self.layer = Some(start);
            }
        }
        if let Some(first) = self.layer {
            fx.charge_group(r, first, full, at)?;
        }
        Ok(())
    }

    /// 71623C 先登记按本次施放速度换算的时长，7163C8 将 CHR 四百毫秒基准换算为动画倍率。
    pub(super) fn begin(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let skill = r
            .skills
            .skills
            .get(&NAPALM)
            .filter(|s| s.level > 0)
            .context("unlearned NapalmBomb")?;
        let ms = skill.casting_time(m);
        let speed = r.resources.attributes.cast_speed;
        ensure!(ms > 0 && speed > 0, "invalid NapalmBomb cast time");
        r.action.current_attack_skill = NAPALM;
        r.skill_effects.shooting_cast = Some((r.resources.now_ms, ms.wrapping_mul(1000) / speed));
        r.movement.set_rates(
            [4; 2],
            [1000; 2],
            [400. / ms as f32; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        self.state = Some(Charge::default());
        self.expected = None;
        Ok(())
    }

    /// 716505、716879 按剩余读条延后最早放枪时间。S1、S2 只在此时采样。
    pub(super) fn ready(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        shot: &mut Shot,
    ) -> Result<()> {
        let charge = self.state.as_mut().context("missing NapalmBomb cast")?;
        let (started, ms) = r
            .skill_effects
            .shooting_cast
            .context("missing shooting gauge")?;
        let remaining = ms.saturating_sub(r.resources.now_ms.wrapping_sub(started));
        charge.draw = shot.draw.max(remaining);
        let skill = &r.skills.skills[&NAPALM];
        charge.limit = skill.static_data(1, Some(m));
        ChargeTime::fixed(charge.limit)?;
        charge.hold = charge.limit.wrapping_add(skill.static_data(2, Some(m)));
        shot.draw = -1;
        shot.next = -1;
        shot.end = -1;
        r.action.current_attack_skill = NAPALM;
        Ok(())
    }

    /// 71B232…71B4FB 的实际写入顺序。尺寸分母专门读一级 L1，固定列与武器列各走均衡入口。
    fn packet(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        at: [i32; 3],
        right: bool,
    ) -> Result<Packet> {
        let state = self.state.as_ref().context("missing charged shot")?;
        let elapsed = state
            .released
            .context("missing release time")?
            .saturating_sub(state.draw)
            .max(0);
        let charge = ChargeTime::fixed(state.limit)?;
        let s = &r.skills.skills[&NAPALM];
        let index = self.definition.index.try_into()?;
        let mut data = Vec::with_capacity(if index == PHOTON { 28 } else { 18 });
        let percent = s.attack_percent(0, Some(m));
        let rate = charge.resolve(elapsed, 100, s.static_data(3, Some(m)))?.0;
        data.extend(((percent.wrapping_mul(rate) / 100 - 100) as u16).to_le_bytes());
        for col in [1, 2] {
            let rate = charge
                .resolve(elapsed, 100, s.static_data(3 + col, Some(m)))?
                .0;
            let value = s.level_data(col, s.level, Some(m)).wrapping_mul(rate) / 100;
            data.extend((value as u16).to_le_bytes());
        }
        for col in [3, 4] {
            data.extend((s.level_data(col, s.level, Some(m)) as u16).to_le_bytes());
        }
        data.extend(s.fixed_damage(5, Some(m)).to_le_bytes());
        data.extend((s.static_data(0, Some(m)) as u16).to_le_bytes());
        data.extend((s.level_data(1, 1, Some(m)) as u16).to_le_bytes());
        // 71B400…71B474 只给 22258 追加 L7、L8、L9。三列按实际发射等级读取，与蓄力倍率无关。
        if index == PHOTON {
            crate::jobs::gunner::spitfire_tactical::write_stun(&mut data, s, m, 7);
        }
        Ok(Packet {
            owner: r.network_identity.unwrap_or([u16::MAX, 0]),
            identity: [u16::MAX, 0],
            secondary: [u16::MAX, 0],
            index,
            parameter: s.level_data(6, s.level, Some(m)),
            motion: moving::movement(&self.path, at, right)?,
            data,
        })
    }

    /// 71B503 与中途退出均撤掉蓄力动画和 17 组循环声。已发出的火焰独立留在场景。
    pub(super) fn leave(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects) -> Result<()> {
        if self.state.take().is_some_and(|s| s.phase != 0) {
            self.charge_effect(r, fx, None, [0; 2])?;
        }
        self.expected = None;
        r.skill_effects.shooting_cast = None;
        Ok(())
    }
}

impl Gunner {
    /// 7220A1 在命令或快捷栏匹配时记录发动键组，交原 +78C 消耗入口处理。
    pub(in crate::jobs) fn process_napalm(
        &mut self,
        control: &CommonActionControl,
        input: &mut PlayerSkillControl<'_, PlayerSkillEnvironment>,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        let Some(n) = &mut self.napalm else {
            return Ok(false);
        };
        // 普攻也在 ground_skill_allowed 内。拔枪和蓄力阶段重跑 56B360 会清空 +2EA0 的本次发动键。
        if n.state.is_none()
            && basic::ground_skill_allowed(control)
            && input
                .skills
                .skills
                .get(&NAPALM)
                .is_some_and(|s| s.level > 0)
            && n.keys.matched(input, NAPALM)?
        {
            return basic::request_matched_skill(
                input,
                queue,
                NAPALM,
                CharacterState::for_job(GunnerState::NormalAttackSkill),
                &[1, NAPALM],
            );
        }
        Ok(false)
    }

    /// 724E49 只核对本次发动键；虚拟快捷键与物理键由同一绑定组提供。
    pub(in crate::jobs) fn sample_napalm(
        &mut self,
        r: &CharacterRuntime,
        env: &PlayerSkillEnvironment,
        held: &BTreeSet<i32>,
    ) {
        if let Some(n) = &mut self.napalm
            && n.state.is_some()
            && r.controlling
        {
            n.pressed = n.keys.held_by(&env.bindings, held, &r.resources);
        }
    }

    /// 708E9F 与普通末发共用后摇和收枪倍率，延迟只在收到一次释放时重新读取。
    fn release_napalm(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        time: i32,
    ) -> Result<()> {
        let delay = self.delay(r, m, 1);
        let rate = self.reload_rate(r, m);
        let Stage::Firing(shot) = &mut self.current else {
            anyhow::bail!("missing charged shot")
        };
        let n = self.napalm.as_mut().context("missing NapalmBomb")?;
        let charge = n.state.as_mut().context("missing charge time")?;
        ensure!(
            charge.released.is_none() && time >= 0,
            "invalid release time"
        );
        charge.released = Some(time);
        shot.release(time, delay, rate);
        if r.controlling
            && let Some(identity) = r.network_identity
        {
            n.outgoing = Some(SkillEffectPacket {
                identity,
                skill: NAPALM as u8,
                data: time.to_le_bytes(),
            });
        }
        Ok(())
    }

    /// 7091F3 的两个阶段、71BEEE 的声音和 724E61 的松键。返回真时本帧仍由蓄力射击接管。
    pub(super) fn advance_napalm(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        m: &mut SkillModifierChain,
    ) -> Result<bool> {
        let Stage::Firing(shot) = &self.current else {
            return Ok(false);
        };
        if shot.skill != Some(NAPALM) || shot.fired {
            return Ok(false);
        }
        let elapsed = ChargeTime::elapsed(&r.resources);
        let offset = self.offset(1, true, true, true);
        let n = self.napalm.as_mut().context("missing NapalmBomb")?;
        let state = n.state.as_mut().context("missing NapalmBomb gauge")?;
        if state.released.is_none() {
            let release = if r.controlling {
                (!n.pressed || elapsed >= state.draw.saturating_add(state.hold))
                    .then_some(elapsed.max(state.draw))
            } else {
                state.input.take()
            };
            if let Some(time) = release {
                self.release_napalm(r, m, time)?;
            } else {
                let age = elapsed - state.draw;
                if age >= 0 {
                    let full = age >= state.limit;
                    let phase = 1 + u8::from(full);
                    if phase != state.phase {
                        if state.phase == 0 {
                            r.resources.play(if self.female { "FG_CANNONBALL_GET" } else { "GN_CANNONBALL_GET" });
                            r.resources.play("CANNONBALL_READY");
                        }
                        state.phase = phase;
                        n.charge_effect(r, fx, Some(full), [offset[0], -offset[2]])?;
                    }
                }
                return Ok(true);
            }
        }
        let Stage::Firing(shot) = &self.current else {
            unreachable!()
        };
        if elapsed < shot.draw {
            return Ok(true);
        }
        self.fire_napalm(r, world, fx, m)?;
        Ok(true)
    }

    /// 6FE6F0 强制下射。71B13C 发独立枪口光与一枚 22209 或 22258，跳过普通枪弹、弹种扣除和追射。
    fn fire_napalm(
        &mut self,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        fx: &mut PlayerEffects,
        m: &mut SkillModifierChain,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let right = r.resources.facing == MovementDirection::Right;
        let offset = self.offset(1, true, true, right);
        let actor = r.position();
        let at = std::array::from_fn(|i| actor[i] + offset[i]);
        r.resources.motions.seek_frame(1, now)?;
        self.revolver_flash(r, fx, 1, offset)?;
        let n = self.napalm.as_mut().context("missing NapalmBomb")?;
        world.effects.push(n.flash.independent(now, at, right)?);
        let p = n.packet(r, m, at, right)?;
        if r.controlling {
            if world.permits_creation(
                r.network_identity.map(crate::action::Key::Character),
                n.definition.index,
            ) {
                world.skill_motion(n.definition.clone(), n.path.clone(), p, now, false)?;
            }
        } else {
            n.expected = Some(p);
        }
        r.resources.play("NAPALM_SHOT");
        n.charge_effect(r, fx, None, [0; 2])?;
        n.state = None;
        r.skill_effects.shooting_cast = None;
        if let Stage::Firing(s) = &mut self.current {
            s.fired = true;
        }
        Ok(())
    }
}

impl PlayerCharacter {
    /// 触控显示从进入拔枪开始，蓄力进度只计算经过最早放枪时刻的部分。
    pub(in crate::jobs) fn napalm_hold(&self) -> Option<SkillHold> {
        let n = self.gunner.as_ref()?.napalm.as_ref()?;
        Some(
            if let Some(c) = &n.state
                && c.released.is_none()
            {
                SkillHold::active(
                    ChargeTime::elapsed(&self.runtime.resources) - c.draw,
                    c.limit,
                )
            } else {
                SkillHold::default()
            },
        )
    }

    /// 清除跨房间的未提交动作和放枪许可。
    pub(in crate::jobs) fn reset_napalm(&mut self) -> Result<()> {
        if let Some(n) = self.gunner.as_mut().and_then(|g| g.napalm.as_mut()) {
            n.outgoing = None;
            n.expected = None;
            if n.state.is_some() {
                self.runtime.queue.clear();
                self.receive_state(&crate::character::StateRequest {
                    state: CharacterState::Standing,
                    arguments: vec![],
                    priority: 0,
                    sent: true,
                })?;
            }
        }
        Ok(())
    }

    /// 对等层先发技能通知再发布 15h。
    pub(crate) fn take_napalm_release(&mut self) -> Option<SkillEffectPacket<4>> {
        self.gunner.as_mut()?.napalm.as_mut()?.outgoing.take()
    }

    /// 708E9F 的 DWORD 对当前射击只可登记一次，同批 15 到达前即可复用这个时刻。
    pub fn receive_napalm_release(&mut self, p: SkillEffectPacket<4>) -> Result<bool> {
        if self.runtime.controlling
            || self.runtime.network_identity != Some(p.identity)
            || p.skill != NAPALM as u8
        {
            return Ok(false);
        }
        let Some(g) = self.gunner.as_mut() else {
            return Ok(false);
        };
        let Some(c) = g.napalm.as_mut().and_then(|n| n.state.as_mut()) else {
            return Ok(false);
        };
        let time = i32::from_le_bytes(p.data);
        if time < 0 || c.released.is_some() || c.input.is_some() {
            return Ok(false);
        }
        if matches!(
            &g.current,
            Stage::Firing(Shot {
                skill: Some(NAPALM),
                ..
            })
        ) {
            g.release_napalm(&self.runtime, &mut self.skill_environment.modifier, time)?;
        } else {
            c.input = Some(time);
        }
        Ok(true)
    }

    /// 71B479 男女枪使用同一运动包。只分派原表中的两种物件，接收还要核对发射者的本职模板。
    pub fn napalm_moving(index: u16) -> bool {
        matches!(index, BOMB | PHOTON)
    }

    /// 944F0D 校验 22209 和 22258 的控制域、射击动作、PTL 和本级全部附加参数，动画未追上时按同批通知提前验收。
    pub fn receive_napalm(&mut self, p: Packet, seat: u8, now: i32) -> Result<bool> {
        if self.runtime.controlling
            || !Self::napalm_moving(p.index)
            || self.runtime.network_identity != Some(p.owner)
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || self
                .objects
                .instances
                .iter()
                .any(|o| o.peer_id == Some(p.identity))
        {
            return Ok(false);
        }
        let Some(g) = self.gunner.as_mut() else {
            return Ok(false);
        };
        if let Some(n) = &g.napalm
            && let Some(c) = &n.state
            && c.released.is_some()
        {
            let right = self.runtime.resources.facing == MovementDirection::Right;
            let offset = g.offset(1, true, true, right);
            let actor = self.runtime.position();
            let expected = n.packet(
                &self.runtime,
                &mut self.skill_environment.modifier,
                std::array::from_fn(|i| actor[i] + offset[i]),
                right,
            )?;
            if !p.matches_creation(&expected) {
                return Ok(false);
            }
            g.fire_napalm(
                &mut self.runtime,
                &mut self.objects,
                &mut self.effects,
                &mut self.skill_environment.modifier,
            )?;
        }
        let Some(n) = &mut g.napalm else {
            return Ok(false);
        };
        let Some(expected) = &n.expected else {
            return Ok(false);
        };
        if !p.matches_creation(expected) {
            return Ok(false);
        }
        self.objects
            .skill_motion(n.definition.clone(), n.path.clone(), p, now, true)?;
        n.expected = None;
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
