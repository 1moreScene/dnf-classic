//! CNGunner 723E70、6FDC40。主动出拳与低血量触发共享技能使用检查，实际攻击由独立对象执行。
use crate::{
    character::{
        StateRequestQueue,
        action_entry::{ActionEntryRequest, CommonActionState},
        actions::CommonActionControl,
        movement::MovementDirection as Direction,
        runtime::CharacterRuntime,
        skill_control::PlayerSkillInput,
        skill_use::SkillUseOptions,
        state::{CharacterState, PauseKind},
    },
    interval_timer::IntervalTimer,
    jobs::{
        basic,
        gunner::GunnerState,
        player::{EffectAnimation, PlayerCharacter, PlayerEffects},
    },
    passive_object::{EffectClip, ObjectDefinition, ObjectSpawn, ObjectWorld, StationaryCreation},
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::StationaryObjectPacket;
use dnf_pvf::Archive;
use std::{cell::Cell, sync::Arc};

pub(in crate::jobs) const PUNCH: i32 = 67;
pub(in crate::jobs) const SPIRIT: i32 = 68;
pub(crate) const OBJECT: u16 = 22228;
pub(crate) const ROBOT: u16 = 60019;
const MOTION: usize = 59;
const SWITCH: &str = "character/gunner/effect/animation/gaebolgpunch.ani";
const CLICK: &str = "character/gunner/effect/animation/gaebolgpunchclick.ani";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FightingSpirit {
    pub(crate) level: u8,
    pub(crate) position: [i32; 3],
    pub(crate) right: bool,
    pub(crate) data: [u8; 8],
}

pub(crate) struct Awakening {
    definition: Arc<ObjectDefinition>,
    switch: EffectClip,
    click: EffectClip,
    gate_x: i32,
    pressed: bool,
    received: bool,
    expected: Option<StationaryObjectPacket<5>>,
    timer: IntervalTimer,
    pub(crate) summon: Cell<Option<FightingSpirit>>,
}

impl Awakening {
    /// 7112B5 从 CHR 额外槽 59 取本体，71EE5F 的有符号偏移来自 Gunner.sd。
    pub(in crate::jobs) fn load(a: &Archive, r: &mut CharacterRuntime) -> Result<Self> {
        r.resources
            .motions
            .load_extra(a, MOTION, r.resources.now_ms)?;
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        Ok(Self {
            definition: Arc::new(ObjectDefinition::load(a, OBJECT.into())?),
            switch: EffectClip::load(a, SWITCH)?,
            click: EffectClip::load(a, CLICK)?,
            gate_x: sd.int("gp gate x offset")?,
            pressed: false,
            received: false,
            expected: None,
            timer: IntervalTimer::new(50, -1, true, true),
            summon: Cell::new(None),
        })
    }

    /// 723E56…723EB0 仅站立和跑步查询技能。状态 34 不带参数。
    pub(in crate::jobs) fn process(
        c: &CommonActionControl,
        input: &mut impl PlayerSkillInput,
        queue: &mut StateRequestQueue,
    ) -> Result<bool> {
        if !c.controlling
            || c.pause_kind == PauseKind::Full
            || !matches!(c.state, CharacterState::Standing | CharacterState::Running)
            || input.match_skill(PUNCH)?.is_none()
        {
            return Ok(false);
        }
        basic::request_matched_skill(
            input,
            queue,
            PUNCH,
            CharacterState::for_job(GunnerState::GaebolgPunch),
            &[],
        )
    }

    /// 7112B5…7113AD 两轴停下，角色额外动作与层 867h 同步重新开始。
    pub(in crate::jobs) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        entry: ActionEntryRequest,
        fx: &mut PlayerEffects,
    ) -> Result<()> {
        ensure!(
            entry.arguments.is_empty() && r.skills.skills.get(&PUNCH).is_some_and(|s| s.level > 0),
            "invalid GaebolgPunch state"
        );
        basic::begin_extra(r, MOTION, None)?;
        CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
        basic::directions(r, [Direction::Stopped; 2])?;
        r.movement
            .set_rates([4; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
        basic::finish_motion(r, entry)?;
        r.resources.play("GN_GPUNCH_01");
        self.pressed = false;
        self.expected = None;
        self.received = false;
        let mut animation = self.switch.start(r.resources.now_ms)?;
        animation.change_speed(r.resources.animation_percent, r.resources.now_ms)?;
        fx.animations.push(EffectAnimation {
            variation: None,
            ground: false,
            alpha: None,
            layer: 0x867,
            path: SWITCH.into(),
            animation,
            attached: true,
            offset: [0; 2],
            scale: 1.,
        });
        Ok(())
    }

    /// 70C6CB 退出本体时只卸开关，已经离手的拳和按键火花不再依赖施放者动作。
    pub(in crate::jobs) fn leave(&mut self, fx: &mut PlayerEffects) {
        fx.animations.retain(|layer| layer.path != SWITCH);
        self.pressed = false;
        self.expected = None;
    }

    /// 换房和死亡都撤销未交付的召唤，既有的技能冷却归角色持有。
    pub(in crate::jobs) fn reset(&mut self, fx: &mut PlayerEffects) {
        self.leave(fx);
        self.summon.take();
    }

    /// 71EDEA…71EEC8 在第四帧读取 S0、S1 两个 WORD 和 S2 一个 BYTE，4D9B00 读取固定列 0。
    fn packet(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
    ) -> StationaryObjectPacket<5> {
        let s = &r.skills.skills[&PUNCH];
        let [a, b] = (s.static_data(0, Some(m)) as u16).to_le_bytes();
        let [c, d] = (s.static_data(1, Some(m)) as u16).to_le_bytes();
        let count = s.static_data(2, Some(m)) as u8;
        let [x, y, z] = r.position();
        let right = r.resources.facing == Direction::Right;
        StationaryObjectPacket {
            owner: r.network_identity,
            identity: [u16::MAX; 2],
            index: OBJECT,
            position: [x + if right { self.gate_x } else { -self.gate_x }, y - 1, z]
                .map(|p| p as i16),
            parameter: s.fixed_damage(0, Some(m)),
            direction: right.into(),
            data: [a, b, c, d, count],
        }
    }

    /// 4FA8F0…4FA3A0 同一登记流程建立本机实例和副本，只有本机提交 15h。
    fn create(
        &self,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<5>,
        now: i32,
        remote: bool,
    ) -> Result<()> {
        let id = w.stationary_with_binding(
            ObjectSpawn {
                definition: self.definition.clone(),
                level: p.parameter,
                master: p.owner.map(crate::action::Key::Character),
            },
            p.position.map(i32::from),
            p.direction.initial_right(),
            now,
            remote.then_some((p.identity[0], Some(p.identity[1]))),
        )?;
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing CNGaebolgPunch instance")?;
        o.apply_creation_data(&p.data)?;
        if !remote && p.owner.is_some() {
            o.stationary_creation = Some(Box::new(StationaryCreation::Additional(
                StationaryObjectPacket {
                    owner: p.owner,
                    identity: p.identity,
                    index: p.index,
                    direction: p.direction,
                    position: p.position,
                    parameter: p.parameter,
                    data: [],
                },
                p.data.to_vec(),
            )));
        }
        Ok(())
    }

    /// 71EDBA、723EB0 分别检查首次到达第 4 帧及动作结束；分离按键时的场景特效。
    pub(in crate::jobs) fn advance(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if r.action.state.job::<GunnerState>() != Some(GunnerState::GaebolgPunch)
            || r.movement.pause_kind == PauseKind::Full
        {
            return Ok(());
        }
        let Some(s) = r.resources.motions.motion_snapshot() else {
            return Ok(());
        };
        let now = r.resources.now_ms;
        if !self.pressed && s.frame >= 4 {
            let p = self.packet(r, m);
            if r.controlling {
                self.create(w, p, now, false)?;
            } else if !self.received {
                self.expected = Some(p);
            }
            w.effects.push(self.click.independent(
                now,
                r.position(),
                r.resources.facing == Direction::Right,
            )?);
            r.resources.play("GN_GPUNCH_02");
            r.resources.play("SG_KNOCK");
            self.pressed = true;
        }
        if r.controlling && s.finished {
            r.queue
                .request(CharacterState::Standing, vec![], 0, true, false);
        }
        Ok(())
    }

    /// 观察端只接受本次开关动作对应的物件。已由外层核对编号、席位及存活实例。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        modifier: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
        now: i32,
    ) -> Result<bool> {
        if self.received || r.action.state.job::<GunnerState>() != Some(GunnerState::GaebolgPunch) {
            return Ok(false);
        }
        // 05、15 允许同批抵达，接收方还没推进第四帧时按发射通知的到达时刻读取参数。
        let mut expected = self
            .expected
            .clone()
            .unwrap_or_else(|| self.packet(r, modifier));
        if r.controlling
            || r.hp.dead
            || p.owner.is_none()
            || p.owner != r.network_identity
            || !p.matches_creation(&expected)
        {
            return Ok(false);
        }
        // 944F66…944FC0 直接装入 15h 的三轴，05 的状态 34 没有提供观察端可复算的角色坐标。
        expected.identity = p.identity;
        expected.position = p.position;
        self.create(w, expected, now, true)?;
        self.received = true;
        self.expected = None;
        Ok(true)
    }
}

impl FightingSpirit {
    /// 6FDDBA 召唤等级只取 L0，范围和持续时间留给召唤物初始化读取。
    fn read(r: &CharacterRuntime, m: &mut SkillModifierChain) -> Result<Self> {
        let s = &r.skills.skills[&SPIRIT];
        Ok(Self {
            level: s.level_data(0, s.level, Some(m)).try_into()?,
            position: r.position(),
            right: r.resources.facing == Direction::Right,
            data: [0; 8],
        })
    }

    /// 7CDF97…7CE0A1 在创建机器人时取拥有者当时的等级和修正，直径从 L2 换成半径。
    pub(crate) fn parameters(p: &PlayerCharacter) -> Result<(i32, i32, [i32; 2])> {
        let s = p
            .runtime
            .skills
            .skills
            .get(&SPIRIT)
            .context("missing FightingSpirit skill")?;
        let mut modifier = p.skill_environment.modifier.clone();
        let mut lv = |n| s.level_data(n, s.level, Some(&mut modifier));
        Ok((lv(1), lv(2) / 2, [lv(3), lv(4)]))
    }

    /// 6FDD2E…6FDDB6 五次独立取样，位置范围与方向枚举分别按 WORD、BYTE 传递。
    fn draw(&mut self, r: &mut CharacterRuntime) {
        self.data = super::robots::launch_data(|| r.damage.random_value());
    }
}

impl PlayerEffects {
    /// 67343F…6734C9 施放者直接推镜，观察席只在拳端投影仍在屏幕内时接受。离屏的请求同样消耗一次。
    pub fn receive_gaebolg_zoom(
        &mut self,
        world: &mut ObjectWorld,
        now: i32,
        visible: impl Fn([i32; 3]) -> bool,
    ) {
        for point in world
            .instances
            .iter_mut()
            .filter_map(|o| o.take_gaebolg_zoom())
        {
            if visible(point) {
                self.zoom(now, 1.2, 200, 400, point, [true; 3]);
            }
        }
    }
}

impl PlayerCharacter {
    /// 7080A9、71ACCC、6FDC40 从角色的周期计时器检查存活与血量，等于 S0 仍可发动。
    pub(in crate::jobs) fn check_fighting_spirit(&mut self) -> Result<()> {
        let Some(a) = &mut self.mechanic_awakening else {
            return Ok(());
        };
        let r = &mut self.runtime;
        if !r.controlling
            || !a.timer.check(r.resources.now_ms)
            || r.hp.dead
            || a.summon.get().is_some()
        {
            return Ok(());
        }
        let Some(s) = r.skills.skills.get(&SPIRIT).filter(|s| s.level > 0) else {
            return Ok(());
        };
        let max = r.attributes.integer("[hp max]")?;
        if max <= 0
            || r.hp.value as f32 * 100. / max as f32
                > s.static_data(0, Some(&mut self.skill_environment.modifier)) as f32
        {
            return Ok(());
        }
        if self.usage.try_use_skill(
            SPIRIT,
            Some(s),
            SkillUseOptions {
                show_alerts: false,
                ..SkillUseOptions::STANDARD
            },
            &mut self.skill_environment,
        )? {
            let mut pending = FightingSpirit::read(r, &mut self.skill_environment.modifier)?;
            pending.draw(r);
            a.summon.set(Some(pending));
        }
        Ok(())
    }

    /// 观察席以已通过公共接收入口的技能通知登记一次召唤资格，随机数据随 16h 到达。
    pub(in crate::jobs) fn observe_fighting_spirit(&mut self, index: i32) -> Result<()> {
        if index == SPIRIT
            && !self.runtime.controlling
            && let Some(a) = &mut self.mechanic_awakening
            && self.runtime.skills.skills[&index].level > 0
        {
            a.summon.set(Some(FightingSpirit::read(
                &self.runtime,
                &mut self.skill_environment.modifier,
            )?));
        }
        Ok(())
    }
}
