//! 4FA8F0、4FA3A0 的创建参数和 944CEE 接收端共用的对象初始化。
use crate::passive_object::blache::{FIRST_SPLASH, STOP_SHAKE, SECOND_SPLASH};
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::swordman as skill_id;
use crate::character::movement_control::RateSource;
use crate::passive_object::kalla::{KALLA_GROUND, KALLA_AIR};
use crate::global::animation::{GetAnimationFrameIndex, GetCurrentFrameIndex, GetCustomAni, IsEnd};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackPower};
use crate::global::effects::SetShake;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetLevelData, GetSkillLevel};
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::character::action_entry::ActionEntryEnvironment;
use crate::numeric::truncate_i32;
use crate::random::interpolate_range;
use dnf_protocol::peer::{PassiveObjectPacket, StraightParticle};

use crate::character::equipment_effects::{AuraActor, AuraChanges, AuraSource, CNRDAuraModule};
use dnf_pvf::equipment::{ChangeStatus, ItemAura};

pub(super) struct Swamp {
    start: i32,
    aura: CNRDAuraModule,
    penalty: f32,
    rates: [f32; 3],
    shake_at: Option<i32>,
    shake_stage: u8,
    id: u32,
    center: [i32; 3],
    last: Option<i32>,
    last_weight: Option<i32>,
    factor: f32,
    progress: f32,
    spawned: bool,
    sounded: bool,
    visuals: crate::passive_object::blache::Visuals,
}

impl Techniques {
    /// 63BF99 仅在沼泽等待及本体攻击（状态 2、3）维护范围，退场动画不保留属性。
    pub(crate) fn has_live_swamp(&self) -> bool {
        self.ghost.swamp.as_ref().is_some_and(|s| !s.spawned || self.ghost.body.is_some())
    }

    /// 63BBD5、63B7E0 在进入时固定两项实际数值。63AC50 比较新基础减速和旧附加的绝对值。
    pub(crate) fn scan_swamp(
        &mut self,
        now: i32,
        owner: AuraActor,
        actors: &[AuraActor],
        changes: &mut AuraChanges,
    ) {
        if !self.has_live_swamp() {
            return;
        }
        let Some(s) = self.ghost.swamp.as_mut() else { return };
        let source = AuraSource { actor: owner.identity, object: Some((s.id, s.start)) };
        let point = AuraActor { position: s.center, ..owner };
        let scanned = s.aura.scan_field(now, 250, point, actors, true, 0x3d, source, changes);
        if !scanned {
            return;
        }
        let slow = &s.aura.aura.change;
        for &target in &s.aura.members {
            changes.maintain_pair(source, target, 0x3d, scanned,
                |old| slow.value.abs() <= old.abs(),
                |scene| {
                    let rate = scene.targets.get(&target).map_or(1., |&(kind, armor)| {
                        kind.slow_rate(armor, s.rates)
                    });
                    [
                        ChangeStatus { value: slow.value * rate, ..slow.clone() },
                        crate::global::status::CreateChangeStatus(stat::STUCK, false, s.penalty * rate),
                    ]
                });
        }
    }
}

/// 63ADB0、77D8C0 仅遍历当前施法者的物件集合和自身附加效果。
fn spirits(
    r: &CharacterRuntime,
    w: &ObjectWorld,
    center: [i32; 3],
    radius: i32,
) -> impl Iterator<Item = (i32, Option<u32>)> {
    let inside = move |p| (0..=radius).contains(&crate::global::motion::GetDistanceObject(center, p, false));
    let fields = w.instances.iter().filter_map(move |o| {
        if !o.active_field() || !inside(o.position()) {
            return None;
        }
        let column = match o.definition.index {
            20011 => 9,
            20012 => 10,
            20013 => 11,
            20040 => 12,
            _ => return None,
        };
        Some((column, Some(o.id)))
    });
    let nearby = inside(r.position());
    fields.chain(
        [(skill_id::KEIGA, 13), (skill_id::GHOST_STEP, 14), (skill_id::KALLA, 15)]
            .into_iter()
            .filter_map(move |(skill, col)| {
                (nearby && r.common_skills.active(skill)).then_some((col, None))
            }),
    )
}

/// 79C010、77EB63 的公共三项和后续派生类参数。4F2E70 写两字节，5C42C0 写四字节。
fn data(index: u16, owner: [u16; 2], v: &mut Values<'_>) -> Vec<u8> {
    let mut out = vec![];
    if matches!(index, 20053 | BLACHE_BODY) {
        for n in [v.fixed(skill_id::BLACHE, 7), v.fixed(skill_id::BLACHE, 8), v.fixed(skill_id::BLACHE, 2) / 2] {
            out.extend((n as u16).to_le_bytes());
        }
        if index == 20053 {
            for n in [v.fixed(skill_id::BLACHE, 5), v.fixed(skill_id::BLACHE, 6), -v.level(skill_id::BLACHE, 0)] {
                out.extend((n as u16).to_le_bytes());
            }
            out.extend((v.level(skill_id::BLACHE, 1) as f32 * 0.1).to_le_bytes());
            for col in 16..=18 {
                out.push(v.fixed(skill_id::BLACHE, col) as u8);
            }
        } else {
            for col in [4, 5] {
                out.extend(v.damage(skill_id::BLACHE, col).to_le_bytes());
            }
        }
    }
    if matches!(index, 20040 | BLACHE_BODY) {
        for value in owner {
            out.extend(value.to_le_bytes());
        }
    }
    out
}

/// 78A913 取本次固定伤害，燃烧次数、间隔和每跳伤害按 1、2、4 字节保留。
pub(in crate::jobs::swordman::techniques) fn fire_data(v: &mut Values<'_>) -> Vec<u8> {
    let mut data = vec![v.level(skill_id::KALLA, 5) as u8];
    data.extend((v.level(skill_id::KALLA, 6) as u16).to_le_bytes());
    data.extend(v.damage(skill_id::KALLA, 7).to_le_bytes());
    data
}

impl Techniques {
    /// 状态退出只清掉动作自身的挂起标志。鬼神持续时间不由换招重启。
    pub(crate) fn exit_ghost(&mut self, r: &mut CharacterRuntime, fx: &mut PlayerEffects, new: Action) -> Result<()> {
        if GetState(&r.action) != new {
            if GetState(&r.action).job::<State>() == Some(State::GhostStepSlash) {
                self.ghost.slash.exit(fx, r.resources.now_ms);
                r.common_skills.delayed_hits = Default::default();
                self.leave_slash_step(r, fx)?;
            }
            self.ghost.charging = false;
        }
        Ok(())
    }

    /// 78A8A8 地面第三帧和空中第二帧沿原 PTL 发射，不再由接收端采样轨迹。
    fn kalla_shadow(
        &mut self,
        index: u16,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        v: &mut Values<'_>,
        now: i32,
        peer: Option<PassiveObjectPacket>,
    ) -> Result<bool> {
        let phase = usize::from(index == KALLA_AIR);
        if GetState(&r.action).job::<State>() != Some(State::Kalla)
            || self.ghost.phase != phase as i32
            || self.ghost.shoot
            || v.rank(skill_id::KALLA) <= 0
        {
            return Ok(false);
        }
        let doc = &self.ghost.projectiles[phase];
        let right = GetDirection(&r.resources) == Direction::Right;
        let mut position = r.position();
        let dx = if phase == KALLA_GROUND_ATTACK as usize { 110 } else { 81 };
        position[0] += if right { dx } else { -dx };
        if phase == KALLA_GROUND_ATTACK as usize {
            position[2] += 53;
        }
        let motion = StraightParticle {
            position,
            right,
            straight_x: true,
            speed: doc.axes[0].first,
            yaw: doc.rotation[0].try_into()?,
            pitch: doc.rotation[1].try_into()?,
            roll: doc.rotation[2].try_into()?,
            life: doc.life.context("missing Kalla lifetime")?,
            alpha: doc.transparency.unwrap_or([100; 2]).map(|n| n as u8),
        };
        let damage = v.damage(skill_id::KALLA, 1);
        let data = fire_data(v);
        if let Some(p) = &peer
            && (p.parameter != damage
                || p.motion != motion
                || p.data != data
                || p.secondary != [u16::MAX, 0])
        {
            return Ok(false);
        }
        let o = w.skill_particle(
            self.objects[&index].clone(),
            doc,
            &motion,
            damage,
            now,
            peer.as_ref().map(|p| p.identity),
        )?;
        o.attack
            .as_mut()
            .context("missing Kalla shadow attack")?
            .damage = damage as f32;
        o.install_kalla_shadow(&data)?;
        if peer.is_none()
            && let Some(owner) = r.network_identity
        {
            o.register_creation(owner, [u16::MAX, 0], motion, damage, data)?;
        }
        self.ghost.shoot = true;
        Ok(true)
    }

    /// 78A34D 终结准备结束后切三套主体、ATK 和附层，不重新发动技能。
    fn kalla_finish(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        let n = self.ghost.finisher;
        if n >= 3 {
            return Ok(());
        }
        let now = r.resources.now_ms;
        let res = &mut r.resources;
        let body = GetCustomAni(&res.motions, 71 + n).context("missing Kalla finisher")?;
        res.motions.setCurrentAnimation(Some(body))?;
        res.motions.restart(now)?;
        res.motions.change_speed(res.animation_percent, now)?;
        res.motions.seek_frame(0, now)?;
        res.install_attack_info(Some(self.attacks[&(58 + n)]))?;
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        SetCurrentAttackBonusRate(&mut res.motions.attack, v.percent(skill_id::KALLA, 2 + n as i32) - 100);
        res.play(if n < 2 { "KALA_ATK_12" } else { "KALA_ATK_3" });
        // 78A3D5、78A4C0、78A5B3 先卸下上一段的四层。层号零留给角色主体。
        let old = ["finishready", "finish1-", "finish2-"][n];
        for i in 1..=4 {
            fx.animations[self.layers[&format!("kalla/{old}{i}")]].attached = false;
        }
        let layers: &[i32] = if n == 2 { &[-3, -2, -1, 1, 2, 3] } else { &[-1, 1, 2, 3] };
        for (i, &layer) in layers.iter().enumerate() {
            self.attach(res, fx, &format!("kalla/finish{}-{}", n + 1, i + 1), layer, [0; 2])?;
        }
        // 78A61A..78A6D2 每次换段重新读本端方向。对端只接收公共运动通知。
        if r.controlling {
            let facing = GetDirection(res);
            let (speed, acceleration) = match res.input_directions[0] {
                Direction::Stopped => (v.fixed(skill_id::KALLA, 1), v.fixed(skill_id::KALLA, 2)),
                direction if direction == facing => (v.fixed(skill_id::KALLA, 3), v.fixed(skill_id::KALLA, 4)),
                _ => (0, 0),
            };
            CommonActionState::zero_axes(&mut r.movement, &mut r.physics)?;
            basic::decelerate(r, 0, speed, acceleration)?;
            r.movement.SetStaticSpeedInfo([RateSource::Cast as i32; 2], [1000; 2], [1.; 2], &mut r.physics, &mut r.resources)?;
            basic::directions(r, [facing, Direction::Stopped])?;
        }
        self.ghost.finisher += 1;
        Ok(())
    }

    /// 79E6D7、79E76E、7969F9 和 79C157 在既有状态通知之后，只有本地控制端发起创建。
    pub(in crate::jobs::swordman::techniques) fn emit_ghost(
        &mut self,
        index: u16,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
    ) -> Result<()> {
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let right = GetDirection(&r.resources) == Direction::Right;
        let mut position = r.position();
        let dx = match index {
            20040 => 122,
            20053 => self.ghost.center_offset,
            _ => 0,
        };
        position[0] += if right { dx } else { -dx };
        if index == 20026 {
            position[1] += 1;
        }
        let parameter = match index {
            20014 => v.rank(skill_id::TOMBSTONE_RAIN),
            20040 => v.rank(skill_id::EPIDEMIC_RASA),
            20026 => 0,
            20053 => v.fixed(skill_id::BLACHE, 4) / 2,
            _ => anyhow::bail!("invalid ghost creation"),
        };
        self.stationary_ghost(
            r,
            w,
            &mut v,
            OwnedSpawn {
                position,
                index,
                right,
                parameter,
            },
            None,
            r.resources.now_ms,
        )?;
        Ok(())
    }

    /// 944CEE 核对所有者、席位、所处释放阶段和数据长度，落碑还须由所属雨区接受。
    pub(in crate::jobs::swordman::techniques) fn receive_ghost(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        h: PassiveObjectHeader,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        let Some(owner) = r.network_identity else {
            return Ok(false);
        };
        let index = h.index;
        if IsMyControlObject(r)
            || h.owner != Some(owner)
            || h.identity[0] != passive_network(seat)
            || h.identity[1] == u16::MAX
            || !self.objects.contains_key(&index)
            || w.instances.iter().any(|o| o.local_identity() == h.identity)
        {
            return Ok(false);
        }
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        if matches!(index, KALLA_GROUND | KALLA_AIR) {
            return self.kalla_shadow(
                index,
                r,
                w,
                &mut v,
                now,
                Some(PassiveObjectPacket::decode_body(body)?),
            );
        }
        let state = GetState(&r.action).job::<State>();
        let casting = |id| {
            !self.cast_received
                && GetState(&r.action) == Action::Casting
                && r.casting
                    .is_some_and(|c| c.skill == id && c.phase == CastingPhase::Casting)
        };
        let valid = match index {
            20014 => casting(skill_id::TOMBSTONE_RAIN) && h.parameter == v.rank(skill_id::TOMBSTONE_RAIN),
            20015 => self.ghost.shower.is_some()
                && self.ghost.rain.as_ref().is_some_and(|rain| h.parameter == rain.level),
            20040 => casting(skill_id::EPIDEMIC_RASA) && v.valid_rank(skill_id::EPIDEMIC_RASA, h.parameter),
            20026 => {
                state == Some(State::GhostStepSlash)
                    && self.ghost.phase == GHOST_RELEASE
                    && !self.ghost.shoot
                    && h.parameter == 0
            }
            20053 => {
                state == Some(State::Blache)
                    && self.ghost.phase == GHOST_RELEASE
                    && !self.ghost.shoot
                    && h.parameter == v.fixed(skill_id::BLACHE, 4) / 2
            }
            BLACHE_BODY => {
                self.ghost.swamp.as_ref().is_some_and(|s| !s.spawned)
                    && h.parameter == v.damage(skill_id::BLACHE, 3)
            }
            _ => false,
        };
        if !valid {
            return Ok(false);
        }
        let expected = data(index, owner, &mut v);
        let (pos, dir, actual) = match index {
            20040 => unpack::<4>(body)?,
            20053 => unpack::<19>(body)?,
            BLACHE_BODY => unpack::<18>(body)?,
            _ => unpack::<0>(body)?,
        };
        if expected != actual || !dir.horizontal() {
            return Ok(false);
        }
        if index == 20015
            && !self
                .ghost
                .shower
                .as_mut()
                .unwrap()
                .accept(self.ghost.rain.as_ref().unwrap(), pos)
        {
            return Ok(false);
        }
        if index == BLACHE_BODY
            && self
                .ghost
                .swamp
                .as_ref()
                .is_none_or(|s| pos != [s.center[0], s.center[1] + 15, s.center[2]])
        {
            return Ok(false);
        }
        self.stationary_ghost(
            r,
            w,
            &mut v,
            OwnedSpawn {
                index,
                parameter: h.parameter,
                position: pos,
                right: dir.initial_right(),
            },
            Some(h.identity),
            now,
        )?;
        Ok(true)
    }

    /// 同一份职业参数同时用于本地和对端。空动作的雨区、沼泽保留独立身份与消失时刻。
    fn stationary_ghost(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        v: &mut Values<'_>,
        spawn: OwnedSpawn,
        identity: Option<[u16; 2]>,
        now: i32,
    ) -> Result<()> {
        let OwnedSpawn {
            index,
            parameter,
            position,
            right,
        } = spawn;
        let def = self.objects[&index].clone();
        let id = if let Some([net, obj]) = identity {
            w.create_stationary(def, position, right, parameter, now, (net, Some(obj)))?
        } else {
            w.create_at_level(def, position.map(|n| n as f32), right, now, parameter)?
        };
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing ghost object")?;
        match index {
            20014 => {
                self.cast_received = true;
                self.ghost
                    .rain
                    .as_mut()
                    .context("missing rain")?
                    .configure(parameter, v.level(skill_id::TOMBSTONE_RAIN, 0), v.level(skill_id::TOMBSTONE_RAIN, 1), v.level(skill_id::TOMBSTONE_RAIN, 2))?;
                self.ghost.shower = Some(Shower::new(id, position, now));
            }
            20015 => {
                let atk = o.attack.as_mut().context("missing TombStone attack")?;
                // 648CE4..648F42 使用子对象的创建参数，仍经过原来的能力修正与决斗场换算。
                let skill = &v.skills.skills[&skill_id::TOMBSTONE_RAIN];
                SetCurrentAttackPower(
                    atk,
                    skill.damage_data(3, parameter, true, Some(v.modifier)) as f32,
                );
                let mut read = |column| GetLevelData(skill, column, parameter, Some(v.modifier));
                let status = &mut atk.active_status[0];
                status.level = read(4);
                status.probability = read(5) as f32 * 0.1;
                status.duration = read(6);
                status.parameters = vec![read(7); 4];
            }
            20026 => {
                self.ghost.shoot = true;
            }
            20040 => {
                self.cast_received = true;
                o.install_rasa_field(v.level(skill_id::EPIDEMIC_RASA, 0), v.fixed(skill_id::EPIDEMIC_RASA, 6) as f32 / 233., v.fixed(skill_id::EPIDEMIC_RASA, 1))?;
            }
            20053 | BLACHE_BODY => {
                self.ghost
                    .blache
                    .as_ref()
                    .context("missing Blache")?
                    .begin(o, now, parameter)?;
                if index == 20053 {
                    self.ghost.shoot = true;
                    self.balls.begin_souls(v.fixed(skill_id::BLACHE, 3));
                    self.ghost.swamp = Some(Swamp {
                        start: now,
                        aura: CNRDAuraModule::new(ItemAura {
                            radius: parameter,
                            change: crate::global::status::CreateChangeStatus(
                                stat::MOVE_SPEED,
                                false,
                                -v.level(skill_id::BLACHE, 0) as f32,
                            ),
                        }, None, None),
                        penalty: v.level(skill_id::BLACHE, 1) as f32 * 0.1,
                        rates: [16, 17, 18].map(|col| v.fixed(skill_id::BLACHE, col) as f32 * 0.01),
                        shake_at: None,
                        shake_stage: FIRST_SPLASH,
                        id,
                        center: position,
                        last: None,
                        last_weight: None,
                        factor: 1.,
                        progress: 0.,
                        spawned: false,
                        sounded: false,
                        visuals: Default::default(),
                    });
                } else {
                    let swamp = self.ghost.swamp.as_mut().context("missing swamp")?;
                    swamp.spawned = true;
                    swamp.progress = 100.;
                    self.ghost.body = Some((id, 0));
                }
            }
            _ => unreachable!(),
        }
        if identity.is_none()
            && let Some(owner) = r.network_identity
        {
            let data = data(index, owner, v);
            let p = StationaryObjectPacket {
                owner: Some(owner),
                identity: o.local_identity(),
                index,
                parameter,
                position: position.map(|n| n as i16),
                direction: if right {
                    ObjectDirection::Right
                } else {
                    ObjectDirection::Left
                },
                data: [],
            };
            o.stationary_creation = Some(Box::new(match index {
                20040 => StationaryCreation::Target(with_data(p, data)?),
                20053 => StationaryCreation::BlacheSwamp(with_data(p, data)?),
                BLACHE_BODY => StationaryCreation::Blache(with_data(p, data)?),
                _ => StationaryCreation::Empty(p, [u16::MAX, 0]),
            }));
        }
        Ok(())
    }

    /// 649280 共用怪物和角色的落点采样。79E76E 的雨区离开持续施法时停止生成。
    pub(super) fn update_ghost_objects(
        &mut self,
        r: &mut CharacterRuntime,
        fx: &mut PlayerEffects,
        w: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        map: Option<&CNRDMap>,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if r.has_kalla_contacts()
            && let Some(def) = self.objects.get(&20047)
        {
            w.create_kalla_fires(
                def,
                r,
                &fire_data(&mut Values {
                    skills: &r.skills,
                    modifier,
                }),
                now,
            )?;
        }
        self.advance_rasa(r, w, modifier)?;
        if let Some(s) = &mut self.ghost.shower {
            let casting = GetState(&r.action) == Action::Casting
                && r.casting
                    .is_some_and(|c| c.skill == skill_id::TOMBSTONE_RAIN && c.phase == CastingPhase::Casting);
            // 4E831A 将逻辑键 6 登记在 +2308，78DCCB 只允许出手期间用跳跃中止。
            let cancel = casting
                && IsMyControlObject(r)
                && crate::global::state::GetPauseType(&r.movement) != PauseKind::Full
                && crate::character::actions::CommonCommandMatches::from_checker(
                    &r.checker,
                    &r.bindings,
                )
                .jump;
            if cancel {
                AddSetStatePacketActiveObject(&mut r.queue, Action::Standing, vec![], 1, true);
            }
            // 649280..649411 先给到期的落碑一次生成机会，再处理超时、跳跃取消或施法中断。
            let rain = self.ghost.rain.as_ref().context("missing rain")?;
            let (next, expired) = if IsMyControlObject(r) && let Some(map) = map {
                s.advance(
                    rain,
                    now,
                    map,
                    r.combat_team().into(),
                    || r.damage.random_value(),
                )
            } else {
                (None, false)
            };
            let end = expired || !casting || cancel;
            if let Some((position, right)) = next {
                let mut v = Values {
                    skills: &r.skills,
                    modifier,
                };
                let parameter = rain.level;
                self.stationary_ghost(
                    r,
                    w,
                    &mut v,
                    OwnedSpawn {
                        index: 20015,
                        parameter,
                        right,
                        position,
                    },
                    None,
                    now,
                )?;
            }
            if end
                && let Some(shower) = self.ghost.shower.take()
                && let Some(o) = w
                    .instances
                    .iter_mut()
                    .find(|o| o.id == shower.id && !o.dead)
            {
                o.destroy()?;
            }
        }
        if GetState(&r.action).job::<State>() == Some(State::GhostStepSlash) {
            match self.ghost.phase {
                GHOST_PREPARE if IsMyControlObject(r)
                    && r.resources
                        .motions
                        .motion_snapshot()
                        .is_some_and(|m| m.finished) =>
                {
                    self.prepare_slash_move(r, w, map, modifier);
                }
                GHOST_RELEASE => self.ghost.slash.refresh_targets(r, w),
                GHOST_CUT => self.ghost.slash.advance(r, fx, w)?,
                _ => {}
            }
        }
        if GetState(&r.action).job::<State>() == Some(State::Kalla)
            && let Some(m) = r.resources.motions.motion_snapshot()
        {
            match self.ghost.phase {
                // 78A6D8..78A894 主体 73 到第 2 帧后独立创建一次爆炸，不附加攻击框。
                KALLA_FINISH if self.ghost.finisher == 3
                    && GetCurrentFrameIndex(&m) >= 2
                    && !self.ghost.shoot =>
                {
                    let right = GetDirection(&r.resources) == Direction::Right;
                    let [x, y, z] = r.position();
                    let origin = [x + if right { 89 } else { -89 }, y, z + 96];
                    for clip in &self.ghost.kalla_exp {
                        w.effects.push(clip.CreateDrawOnlyObject(now, origin, right)?);
                    }
                    self.ghost.shoot = true;
                }
                KALLA_FINISH if m.finished => self.kalla_finish(r, fx, modifier)?,
                phase @ (KALLA_GROUND_ATTACK | KALLA_AIR_ATTACK)
                    if IsMyControlObject(r)
                        && !self.ghost.shoot
                        && GetCurrentFrameIndex(&m) >= 3 - phase =>
                {
                    self.kalla_shadow(
                        crate::passive_object::kalla::SHADOWS[phase as usize],
                        r,
                        w,
                        &mut Values {
                            skills: &r.skills,
                            modifier,
                        },
                        now,
                        None,
                    )?;
                }
                _ => {}
            }
            // 78F7EA..78F8F0。触地优先于动画结束，未落地则回到原跳跃且不再施加起跳力。
            if self.ghost.phase == KALLA_AIR_ATTACK
                && IsMyControlObject(r)
                && crate::global::state::GetPauseType(&r.movement) != PauseKind::Full
            {
                let landed = r.vertical_motion == crate::physics::AxisMotionState::Blocked;
                if landed || m.finished {
                    let phase = if landed {
                        JumpPhase::Landing
                    } else {
                        JumpPhase::Airborne
                    };
                    AddSetStatePacketActiveObject(
                        &mut r.queue,
                        Action::Jump,
                        phase.arguments(JumpMode::Normal, 0),
                        0,
                        true,
                    );
                }
            }
        }
        if self.loaded.contains(&skill_id::BLACHE) && GetSkillLevel(&r.skills, skill_id::BLACHE) > 0 {
            self.update_blache(r, w, modifier, now)?;
        }
        Ok(())
    }

    /// 20053 与 20054 的视觉对象由各端本地创建，沿用当前客户端的特效档位和随机数。
    pub(crate) fn blache_particles(
        &mut self,
        world: &mut ObjectWorld,
        scene: &mut crate::particle_scene::ParticleScene,
        now: i32,
    ) -> Result<()> {
        let Some(swamp) = &mut self.ghost.swamp else {
            return Ok(());
        };
        let assets = self.ghost.blache.as_ref().context("missing Blache")?;
        let surfaced = swamp.spawned
            && self.ghost.body.is_none_or(|(id, _)| {
                world
                    .instances
                    .iter()
                    .find(|o| o.id == id && !o.dead)
                    .and_then(|o| o.animation.as_ref())
                    .is_none_or(|a| GetAnimationFrameIndex(a) >= Some(2))
            });
        if let Some(o) = world
            .instances
            .iter_mut()
            .find(|o| o.id == swamp.id && !o.dead)
        {
            if !swamp.visuals.started {
                assets.spread(o, scene, now)?;
                swamp.visuals.started = true;
            }
            assets.bubbles(o, scene, now, swamp.progress, surfaced)?;
        }
        if let Some((id, _)) = self.ghost.body
            && let Some(o) = world.instances.iter_mut().find(|o| o.id == id && !o.dead)
        {
            assets.surfacing(o, &mut swamp.visuals, scene, now)?;
        }
        Ok(())
    }

    /// 791294 施放前只数个数，63C02B 和 63B219 分别在沼泽和咬合时按权值重查。
    fn update_blache(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        modifier: &mut SkillModifierChain,
        now: i32,
    ) -> Result<()> {
        let right = GetDirection(&r.resources) == Direction::Right;
        let mut center = r.position();
        center[0] += if right {
            self.ghost.center_offset
        } else {
            -self.ghost.center_offset
        };
        let mut v = Values {
            skills: &r.skills,
            modifier,
        };
        let radius = v.fixed(skill_id::BLACHE, 2) / 2;
        let minimum = v.fixed(skill_id::BLACHE, 0).max(0) as usize;
        self.ghost.enough = spirits(r, w, center, radius).take(minimum).count() == minimum;
        let Some(swamp) = &mut self.ghost.swamp else {
            return Ok(());
        };
        if let Some(o) = w.instances.iter_mut().find(|o| o.id == swamp.id && !o.dead) {
            crate::passive_object::blache::Blache::floor_sound(o, &mut swamp.sounded);
            // 63C2DC 先等中心层播完，公共时钟清理完附层后再销毁沼泽。
            if swamp.spawned && self.ghost.body.is_none() && o.attached.is_empty() {
                o.destroy()?;
                self.ghost.swamp = None;
                return Ok(());
            }
        } else if self.ghost.body.is_none() {
            self.ghost.swamp = None;
            return Ok(());
        }
        let center = swamp.center;
        let low = v.fixed(skill_id::BLACHE, 7);
        let high = v.fixed(skill_id::BLACHE, 8);
        let interpolate = |a: i32, b: i32, weight: i32| {
            interpolate_range(a as f32, b as f32, weight - low, high - low)
        };
        // 63BBDE..63BC14 的两个 B2FA40 分别控制权值刷新和进度，+8B0 为静态列 6 的百分比。
        use crate::character::equipment_effects::scan_due;
        if !swamp.spawned && scan_due(&mut swamp.last_weight, now, 250) {
            let weight = spirits(r, w, center, radius)
                .map(|(col, _)| v.fixed(skill_id::BLACHE, col))
                .sum::<i32>();
            swamp.factor = interpolate_range(
                1., v.fixed(skill_id::BLACHE, 6) as f32 * 0.01, weight - low, high - low,
            ) as f32;
        }
        let previous = swamp.last;
        if !swamp.spawned && scan_due(&mut swamp.last, now, 100)
            && let Some(last) = previous
        {
            let Some(source) = w.instances.iter().find(|o| o.id == swamp.id && !o.dead) else {
                self.ghost.swamp = None;
                return Ok(());
            };
            let right = source.motion.right;
            swamp.progress = (f64::from(swamp.progress)
                + f64::from(now.wrapping_sub(last)) * 100. / f64::from(v.fixed(skill_id::BLACHE, 5))
                * f64::from(swamp.factor)) as f32;
            if IsMyControlObject(r) && swamp.progress >= 100. {
                let mut position = center;
                position[1] += 15;
                let parameter = v.damage(skill_id::BLACHE, 3);
                self.stationary_ghost(
                    r,
                    w,
                    &mut v,
                    OwnedSpawn {
                        index: BLACHE_BODY,
                        parameter,
                        right,
                        position,
                    },
                    None,
                    now,
                )?;
            }
        }
        if let Some(s) = &mut self.ghost.swamp
            && s.shake_stage < SECOND_SPLASH && (!s.spawned || self.ghost.body.is_some())
            && scan_due(&mut s.shake_at, now, 250)
        {
            let [threshold, initial, final_degree] = self.ghost.shake;
            if s.progress >= threshold as f32 {
                let degree = GetUniformVelocity(
                    initial as f32,
                    final_degree as f32,
                    s.progress as i32 - threshold,
                    100 - threshold,
                );
                SetShake(w, s.center, [degree, 250]);
            }
        }
        let Some((id, mut stage)) = self.ghost.body else {
            return Ok(());
        };
        let Some(body) = w.instances.iter().find(|o| o.id == id && !o.dead) else {
            self.ghost.body = None;
            if let Some(s) = self.ghost.swamp.take()
                && let Some(o) = w.instances.iter_mut().find(|o| o.id == s.id && !o.dead)
            {
                o.destroy()?;
            }
            return Ok(());
        };
        let clock = body.animation.as_ref().context("missing Blache body")?;
        let finished = IsEnd(clock);
        let frame = GetAnimationFrameIndex(clock).unwrap_or_default();
        // 63B43E 的阶段与 +8A4、+8A5 两次攻击换算分离，跨过多帧时每次只推进一段。
        if let Some(s) = &mut self.ghost.swamp
            && let Some(phase) = crate::passive_object::blache::surface_stage(&mut s.shake_stage, frame)
            && phase != FIRST_SPLASH
        {
            let shake = if phase == STOP_SHAKE { [0, 0] } else { [30, 300] };
            w.outputs.push((id, center, right, crate::action::Command::Shake(shake)));
        }
        for (step, threshold) in [(0, 7), (1, 9)] {
            if stage != step || frame < threshold && !finished {
                continue;
            }
            let targets: Vec<_> = spirits(r, w, center, radius).collect();
            let weight = targets.iter().map(|(col, _)| v.fixed(skill_id::BLACHE, *col)).sum();
            let damage = truncate_i32(interpolate(v.damage(skill_id::BLACHE, 4), v.damage(skill_id::BLACHE, 5), weight));
            let body = w.instances.iter_mut().find(|o| o.id == id).unwrap();
            self.ghost
                .blache
                .as_ref()
                .unwrap()
                .bite(body, damage, step == 0);
            if step == 1 {
                for (col, object) in targets {
                    if let Some(key) = object {
                        if let Some(field) = w.instances.iter_mut().find(|o| o.id == key) {
                            field.dismiss_field(now);
                        }
                    } else {
                        r.common_skills
                            .remove_effect([skill_id::KEIGA, skill_id::GHOST_STEP, skill_id::KALLA][(col - 13) as usize]);
                    }
                }
            }
            stage += 1;
            self.ghost.body = Some((id, stage));
        }
        if finished {
            if let Some(body) = w.instances.iter_mut().find(|o| o.id == id && !o.dead) {
                body.destroy()?;
            }
            if let Some(swamp) = self.ghost.swamp.as_ref()
                && let Some(o) = w.instances.iter_mut().find(|o| o.id == swamp.id && !o.dead)
            {
                crate::passive_object::blache::Blache::recede(o, now)?;
            }
            self.ghost.body = None;
        }
        Ok(())
    }
}

/// 固定大小的附加数据沿用现有静止对象封包。
fn with_data<const N: usize>(
    p: StationaryObjectPacket<0>,
    data: Vec<u8>,
) -> Result<StationaryObjectPacket<N>> {
    Ok(StationaryObjectPacket {
        owner: p.owner,
        identity: p.identity,
        index: p.index,
        position: p.position,
        direction: p.direction,
        parameter: p.parameter,
        data: data
            .try_into()
            .map_err(|_| anyhow::anyhow!("invalid creation data"))?,
    })
}

/// 先按对象约定的数据长度解包，再与本地技能表逐项比对。
fn unpack<const N: usize>(body: &[u8]) -> Result<([i32; 3], ObjectDirection, Vec<u8>)> {
    let p = StationaryObjectPacket::<N>::decode_body(body)?;
    Ok((p.position.map(i32::from), p.direction, p.data.to_vec()))
}
