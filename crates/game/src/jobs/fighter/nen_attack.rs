//! 6E25AB 的追加蓄力，6F7108、6F68BD 的两种施法和 6F56AA 的雷龙。
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetLevelData, GetSkill, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
mod dragon;

use super::{FighterState, projectiles::Projectiles};
use crate::{
    action::{Command, Key},
    character::{
        action_entry::ActionEntryRequest,
        active_status::ActiveStatus,
        casting::Casting,
        charge::{ChargeInput, ChargeTime, SkillHold},
        movement::MovementDirection as Direction,
        runtime::CharacterRuntime,
        state::{CastingPhase, CharacterState, PauseKind},
    },
    interval_timer::IntervalTimer,
    jobs::{
        basic,
        player::{EffectAnimation, PlayerEffects},
    },
    passive_object::{
        AttachedClip, ObjectDefinition, ObjectSpawn, ObjectWorld, StationaryCreation,
    },
    skill::SkillModifierChain,
};
use anyhow::{Context, Result, ensure};
use dnf_protocol::peer::{SkillEffectPacket, StationaryObjectPacket};

pub(in crate::jobs) const NEN_CANNON: i32 = 78;
use dnf_pvf::Archive;
use std::sync::Arc;

const ROAR: u16 = 21005;
const FIELD: u16 = 21006;

struct Charging {
    start: i32,
    limit: i32,
    full: bool,
}

pub(in crate::jobs) struct NenAttack {
    pub(in crate::jobs) keys: ChargeInput,
    pub(super) charge: u8,
    pub(super) incoming: Option<u8>,
    charging: Option<Charging>,
    pub(in crate::jobs) notice: Option<SkillEffectPacket<0>>,
    start: usize,
    roar: Arc<ObjectDefinition>,
    field: Arc<ObjectDefinition>,
    layers: Vec<AttachedClip>,
    active: Option<u32>,
    roar_id: Option<u32>,
    dragon: dragon::Dragon,
}

impl Projectiles {
    /// 仅学会 78 的角色允许长按。按键环显示状态时钟中追加的蓄力时间。
    pub(in crate::jobs) fn skill_hold(&self, r: &CharacterRuntime) -> Option<SkillHold> {
        if GetSkillLevel(&r.skills, NEN_CANNON) <= 0 {
            return None;
        }
        if GetState(&r.action) == CharacterState::Casting
            && r.casting
                .is_some_and(|c| c.skill == 12 && c.phase == CastingPhase::Preparing)
            && let Some(c) = &self.nen.charging
        {
            return Some(SkillHold::active(
                ChargeTime::elapsed(&r.resources) - c.start,
                c.limit,
            ));
        }
        Some(SkillHold::default())
    }
    /// 6E1884 断开人物对龙头的控制，保留已登记的独立对象的退出过程。
    pub(in crate::jobs) fn leave_dragon(&mut self, world: &mut ObjectWorld) -> Result<()> {
        self.nen.dragon.leave(world)
    }
}

impl NenAttack {
    /// 5F29D0、64F198 在离开施法的当帧切断来源。接收端仍交由原 17 消息移除。
    pub(in crate::jobs) fn leave_cast(&mut self, w: &mut ObjectWorld) -> Result<()> {
        self.reset_charge(0);
        self.notice = None;
        for (id, index) in [(self.roar_id.take(), ROAR), (self.active.take(), FIELD)] {
            if let Some(id) = id
                && let Some(o) = w
                    .instances
                    .iter_mut()
                    .find(|o| o.id == id && !o.dead && o.definition.index == u32::from(index))
                && o.native_controls()
            {
                o.destroy()?;
            }
        }
        Ok(())
    }
    /// 场景清空后撤销旧对象号、按键组、追加通知与时间队列，防止新房间复用旧实例。
    pub(in crate::jobs) fn reset_room(&mut self) {
        self.reset_charge(0);
        self.keys = Default::default();
        self.notice = None;
        self.active = None;
        self.roar_id = None;
        self.dragon.reset_room();
    }
    /// 只预读 OBJ、CHR 和 EXE 指定的动画，不在此创建计时器或注册场景物件。
    pub(super) fn load(
        a: &Archive,
        r: &mut CharacterRuntime,
        fx: &mut Vec<EffectAnimation>,
        first: usize,
    ) -> Result<Self> {
        Casting::load_pair(a, r, 2)?;
        r.resources.motions.load_extra(a, 78, r.resources.now_ms)?;
        let start = super::strikes::layers(
            a,
            fx,
            &[
                "character/fighter/effect/animation/energyball/charge.ani",
                "character/fighter/effect/animation/energyball/fullcharge.ani",
                "character/fighter/effect/animation/roarstun1.ani",
                "character/fighter/effect/animation/roarstun2.ani",
                "character/fighter/effect/animation/energyfield/charge_ball.ani",
                "character/fighter/effect/animation/energyfield/charge_body.ani",
                "character/fighter/effect/animation/energyfield/gigong_body.ani",
                "character/fighter/effect/animation/lightningdragon/start-back.ani",
                "character/fighter/effect/animation/lightningdragon/character.ani",
                "character/fighter/effect/animation/lightningdragon/start-front.ani",
            ],
            r.resources.now_ms,
            first,
        )?;
        for (i, layer) in [2, 2, 1, 1, 1, 2, 1, -1, 1, 2].into_iter().enumerate() {
            fx[first + start + i].layer = layer;
        }
        let field = ObjectDefinition::load(a, FIELD.into())?;
        let layers = [2, 1, -1, -2]
            .into_iter()
            .enumerate()
            .map(|(i, layer)| field.fighter_motion(a, i, layer))
            .collect::<Result<_>>()?;
        Ok(Self {
            keys: Default::default(),
            charge: 0,
            incoming: None,
            charging: None,
            notice: None,
            start,
            roar: Arc::new(ObjectDefinition::load(a, ROAR.into())?),
            field: Arc::new(field),
            layers,
            active: None,
            roar_id: None,
            dragon: dragon::Dragon::load(a)?,
        })
    }

    /// 准备、出手重新读取本次的 05，防止上一次满蓄影响下一次短按。
    pub(super) fn reset_charge(&mut self, amount: u8) {
        self.charging = None;
        self.charge = amount;
        self.incoming = None;
    }

    /// 6D9B50 到施法时限才复查按键及追加消耗，远端不采样键盘。
    pub(in crate::jobs) fn check_input(&self, r: &CharacterRuntime) -> bool {
        IsMyControlObject(r)
            && GetState(&r.action) == CharacterState::Casting
            && crate::global::state::GetPauseType(&r.movement) != PauseKind::Full
            && r.casting.is_some_and(|c| {
                c.skill == 12
                    && c.item_style == 0
                    && c.phase == CastingPhase::Preparing
                    && ChargeTime::elapsed(&r.resources) >= c.getThrowChargeTime()
            })
            && GetSkillLevel(&r.skills, NEN_CANNON) > 0
    }
    /// 6E25AB 的 1A 接收和本地回调共用计时和附层逻辑，重复消息不会重置时钟。
    pub(in crate::jobs) fn begin_charge(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        m: &mut SkillModifierChain,
    ) -> Result<bool> {
        if self.charging.is_some()
            || GetState(&r.action) != CharacterState::Casting
            || !r.casting.is_some_and(|c| {
                c.skill == 12 && c.item_style == 0 && c.phase == CastingPhase::Preparing
            })
        {
            return Ok(false);
        }
        let Some(s) = GetSkill(&r.skills, NEN_CANNON).filter(|s| s.level > 0) else {
            return Ok(false);
        };
        let limit = GetIntData(s, 1, Some(m));
        ensure!(limit > 0, "invalid EnergyBallCharge duration");
        r.casting.as_mut().unwrap().hold_preparation();
        self.charging = Some(Charging {
            start: ChargeTime::elapsed(&r.resources),
            limit,
            full: false,
        });
        r.resources.play("CHASERP_PRESS");
        r.resources.play("FT_NEN_CANNON_GET");
        fx.attach_melee_range(r, 1., [0; 2], self.start..self.start + 1)?;
        if IsMyControlObject(r)
            && let Some(identity) = r.network_identity
        {
            self.notice = Some(SkillEffectPacket {
                identity,
                skill: NEN_CANNON as u8,
                data: [],
            });
        }
        Ok(true)
    }

    /// 6E2F00 只换满蓄层，直到 6E9E79 松开整组键才请求出手。
    pub(in crate::jobs) fn advance_charge(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        down: bool,
    ) -> Result<()> {
        if GetState(&r.action) != CharacterState::Casting
            || !r
                .casting
                .is_some_and(|c| c.skill == 12 && c.phase == CastingPhase::Preparing)
        {
            self.charging = None;
            return Ok(());
        }
        let Some(c) = &mut self.charging else {
            return Ok(());
        };
        if crate::global::state::GetPauseType(&r.movement) == PauseKind::Full {
            return Ok(());
        }
        let elapsed = (ChargeTime::elapsed(&r.resources) - c.start).max(0);
        if !c.full && elapsed >= c.limit {
            fx.melee_layer_mut(self.start)
                .context("missing charge layer")?
                .attached = false;
            fx.attach_melee_range(r, 1., [0; 2], self.start + 1..self.start + 2)?;
            c.full = true;
        }
        if IsMyControlObject(r) && !down {
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::Casting,
                vec![1, elapsed.wrapping_mul(100) / c.limit],
                0,
                true,
            );
        }
        Ok(())
    }

    /// 6F68BD、6F7108 只在进入出手段时发一次 15，接收方等待同一物件创建消息。
    pub(super) fn enter(
        &mut self,
        r: &mut CharacterRuntime,
        req: ActionEntryRequest,
        fx: &mut PlayerEffects,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        quality: usize,
    ) -> Result<()> {
        fx.clear_phase();
        if req.state.job::<FighterState>() == Some(FighterState::LightningDragon) {
            return self.dragon.enter(r, req, fx, self.start + 7);
        }
        let id = req
            .arguments
            .get(2)
            .copied()
            .or_else(|| r.casting.map(|c| c.skill))
            .context("missing Nen cast")?;
        let rank = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("unlearned Nen cast")?
            .level;
        let cast = if id == 15 {
            Casting::enter_with_rate(r, req, 4, 2)?
        } else {
            Casting::enter_with_rate(r, req, 0, 1)?
        };
        let i = self.start;
        if cast.phase == CastingPhase::Preparing {
            if id == 16 {
                fx.attach_melee_range(r, 1., [0; 2], i + 4..i + 5 + usize::from(quality > 0))?;
                r.resources.play("ENERGYING");
                r.resources.play("FT_ENERGYING");
            }
            return Ok(());
        }
        let right = GetDirection(&r.resources) == Direction::Right;
        let mut position = r.position();
        let index = if id == 15 {
            fx.attach_melee_range(r, 1., [0, -65], i + 2..i + 4)?;
            r.resources.play("FT_SAJAHU_CAST");
            r.resources.play("SAJAHU_SPREAD");
            w.outputs.push((
                0,
                r.position(),
                right,
                Command::Shake([2, cast.getThrowShootTime()]),
            ));
            ROAR
        } else {
            if quality > 0 {
                fx.attach_melee_range(r, 1., [0; 2], i + 6..i + 7)?;
            }
            r.resources.play("FT_ENERGY_SHOT");
            w.outputs
                .push((0, r.position(), right, Command::Shake([1, 700])));
            basic::decelerate(r, 0, 200, -10000)?;
            basic::directions(r, [GetDirection(&r.resources), Direction::Stopped])?;
            position[0] += if right { 107 } else { -107 };
            position[1] += 1;
            position[2] += 62;
            FIELD
        };
        if IsMyControlObject(r) {
            self.spawn(
                r,
                w,
                m,
                StationaryObjectPacket {
                    owner: r.network_identity,
                    identity: [u16::MAX, 0],
                    index,
                    parameter: rank,
                    direction: right.into(),
                    position: position.map(|v| v as i16),
                    data: [],
                },
                None,
                quality,
            )?;
        }
        Ok(())
    }

    /// 5F2A20、64ED60 从来源读取等级和战斗修正，两端共用注册、标识绑定及 ATK 安装。
    pub(in crate::jobs) fn spawn(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: StationaryObjectPacket<0>,
        received: Option<&[u8]>,
        quality: usize,
    ) -> Result<bool> {
        if received.is_some() {
            let releasing = |skill| {
                GetState(&r.action) == CharacterState::Casting
                    && r.casting.is_some_and(|c| {
                        c.item_style == 0 && c.skill == skill && c.phase == CastingPhase::Casting
                    })
            };
            let allowed = match p.index {
                ROAR => self.roar_id.is_none() && releasing(15),
                FIELD => self.active.is_none() && releasing(16),
                21041..=21043 => {
                    GetState(&r.action).job::<FighterState>() == Some(FighterState::LightningDragon)
                }
                _ => false,
            };
            if !allowed {
                return Ok(false);
            }
        }
        if matches!(p.index, 21041..=21043) {
            return self.dragon.spawn(r, w, m, p, received, quality);
        }
        let (index, def) = match p.index {
            ROAR => (15, &self.roar),
            FIELD => (16, &self.field),
            _ => return Ok(false),
        };
        let master = r.network_identity.map(Key::Character);
        let Some(s) = GetSkill(&r.skills, index).filter(|s| s.level > 0 && s.level == p.parameter)
        else {
            return Ok(false);
        };
        if !p.direction.horizontal() || !w.permits_creation(master, p.index.into()) {
            return Ok(false);
        }
        let lv = |col, m: &mut SkillModifierChain| GetLevelData(s, col, s.level, Some(m));
        let mut attack = def.attack.clone().context("missing Nen ATK")?;
        let mut data = Vec::new();
        let scale = if index == 15 {
            SetCurrentAttackBonusRate(
                &mut attack,
                GetAttackBonusRate(s, 3, Some(m)).wrapping_sub(100),
            );
            let status = &mut attack.active_status[0];
            ensure!(
                status.status == ActiveStatus::Stun as i32,
                "missing RoarStun status"
            );
            status.probability = lv(1, m) as f32 * 0.1;
            status.level = lv(2, m);
            status.duration = lv(4, m);
            lv(0, m)
        } else {
            let value = GetAttackBonusRate(s, 0, Some(m));
            SetCurrentAttackBonusRate(
                &mut attack,
                super::nen_aura::spiral_bonus(w, r, m, 16, value).wrapping_sub(100),
            );
            data.extend((lv(1, m) as f32 * 0.1).to_le_bytes());
            for col in [2, 5, 6] {
                data.extend((lv(col, m) as u16).to_le_bytes());
            }
            lv(4, m)
        } as f32
            * 0.01;
        if received.is_some_and(|bytes| bytes != data) {
            return Ok(false);
        }
        let now = r.resources.now_ms;
        let id = w.stationary_with_binding(
            ObjectSpawn {
                definition: def.clone(),
                level: p.parameter,
                master,
            },
            p.position.map(i32::from),
            p.direction.initial_right(),
            now,
            received.map(|_| (p.identity[0], Some(p.identity[1]))),
        )?;
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing Nen object")?;
        o.attack = Some(attack);
        o.scale_motion(scale)?;
        if index == 16 {
            o.install_energy_field(&data, lv(3, m))?;
            self.active = Some(id);
            for (i, layer) in self.layers.iter().enumerate() {
                if i == 1 && quality == 0 {
                    continue;
                }
                let mut clip = layer.start(now, 0.)?;
                clip.offset[0] = [0, 0, 28, 55][i];
                if i >= 2 {
                    clip.clock.set_flip_type(5);
                }
                o.attached.push(clip);
            }
        } else {
            self.roar_id = Some(id);
        }
        if received.is_none() && p.owner.is_some() {
            o.stationary_creation = Some(Box::new(StationaryCreation::Additional(p, data)));
        }
        Ok(true)
    }
}
