//! 5C37C0 → 4F8E50 → 945CFC。同一次操纵可以分别通知施术者与装置。
use crate::jobs::constants::mage::{
    FUSION_CRAFT, HEATING_FURNACE as FURNACE_SKILL, MEGA_DRILL as DRILL_SKILL, FLUORE_COLLIDER,
};

use crate::character::movement_control::RateSource;
use crate::global::motion::GetUniformVelocity;
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::GetIntData;
use super::*;
use crate::passive_object::device;
use crate::{
    character::movement_control::MovementEnvironment, interval_timer::IntervalTimer,
    jobs::player::PlayerCharacter, numeric::truncate_i32,
};
use dnf_protocol::{nudp::PeerMessage, peer::SkillEffectPacket};

/// 4E4970 的速率经发送缓冲单精度存储再乘一千，两个端点按照 43F720 截断。
fn blend(first: i32, last: i32, rate: f32, limit: f32) -> i32 {
    let scale = |x: f32| truncate_i32(f64::from(x) * 1000.);
    GetUniformVelocity(first as f32, last as f32, scale(rate), scale(limit))
}

/// 73E927…73EA26。在施术者和炉体上各自使用完整的十九字节附加区。
pub(super) fn furnace_data(
    r: &CharacterRuntime,
    m: &mut SkillModifierChain,
    rate: f32,
    dirs: [u8; 2],
) -> [u8; 19] {
    let s = &r.skills.skills[&FURNACE_SKILL];
    let mut data = [0; 19];
    data[0] = 1;
    data[1..5].copy_from_slice(&rate.to_le_bytes());
    data[5..9].copy_from_slice(&(GetIntData(s, 7, Some(m)) as f32).to_le_bytes());
    for (col, word) in (8..=11).zip(data[9..17].chunks_exact_mut(2)) {
        word.copy_from_slice(&(GetIntData(s, col, Some(m)) as u16).to_le_bytes());
    }
    data[17..].copy_from_slice(&dirs);
    data
}

impl Devices {
    /// 公共发送队列与技能通知同时消费。没有联机身份时仍执行本机动作。
    pub(super) fn notify<const N: usize>(
        &mut self,
        identity: Option<[u16; 2]>,
        skill: u8,
        data: [u8; N],
    ) {
        if let Some(identity) = identity {
            self.notifications.push(
                SkillEffectPacket {
                    identity,
                    skill,
                    data,
                }
                .message(),
            );
        }
    }

    /// 73A252…73A529 的连按只影响重复攻击间隔、钻头和两组风，而不改主体速度。
    pub(super) fn drill_speed(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
        rate: f32,
    ) -> Result<()> {
        let s = &r.skills.skills[&DRILL_SKILL];
        let mut col = |i| GetIntData(s, i, Some(m));
        let base = col(6);
        let limit = col(8);
        let interval = blend(base, col(7), rate, limit as f32);
        ensure!(interval > 0, "invalid drill attack interval");
        if let Some(t) = &mut self.drill_hits {
            t.setParameter(interval, -1, false, false);
        }
        let scaled = truncate_i32(f64::from(rate) * 1000.);
        let start = col(14) * 1000;
        if scaled >= start {
            let great = self.grade == 2;
            let first = if great { 19 } else { 15 };
            let radius = col(if great { 24 } else { 23 }) / 2;
            let speed = std::array::from_fn(|i| {
                GetUniformVelocity(
                    col(first + i as i32) as f32,
                    col(first + i as i32 + 2) as f32,
                    scaled - start,
                    limit * 1000 - start)
            });
            let field = self
                .pull
                .get_or_insert_with(|| crate::global::motion::AttractToMe(radius, speed, 100));
            field.radius = radius;
            field.speed = speed;
        } else {
            self.pull = None;
        }
        self.layers.drill(
            e,
            r.resources.now_ms,
            self.pull.is_some(),
            (f64::from(base) * 100. / f64::from(interval)) as f32,
        )
    }

    /// 73E298 每次到期重开主体命中历史。73F4E8 的独立五百毫秒计时只在控制端写包。
    pub(super) fn drill_work(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        e: &mut PlayerEffects,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if self.drill_hits.as_mut().is_some_and(|t| t.isOnEvent(now)) {
            r.resources.motions.hit_history.reset_for_attack();
        }
        if IsMyControlObject(r) && self.refresh.as_mut().is_some_and(|t| t.isOnEvent(now)) {
            let rate = self.repeat.rate(now) as f32;
            let mut data = [0; 5];
            data[1..].copy_from_slice(&rate.to_le_bytes());
            self.notify(r.network_identity, DRILL_SKILL as u8, data);
            self.drill_speed(r, m, e, rate)?;
        }
        Ok(())
    }

    /// 73A461 使用 5AC4A0 的随身中心，位于角色面向前方七十，离地上限一百。
    pub(in crate::jobs) fn pull(
        &mut self,
        now: i32,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        actors: &[crate::character::pull::PullActor],
        out: &mut Vec<([u16; 2], [i32; 2])>,
    ) {
        // 碰撞机按物件顺序先于钻孔车提交牵引，死亡物件不能再采样。
        for o in &mut world.instances {
            if !o.dead && o.definition.index == device::FLUORE_COLLIDER {
                o.collider_pulls(now, actors, out);
            }
        }
        if let Some(field) = &mut self.pull
            && !r.hp.dead
            && GetState(&r.action).job::<MageState>() == Some(MegaDrill)
            && let Some(a) = actors
                .iter()
                .find(|a| Some(a.point.identity) == r.network_identity)
        {
            let mut center = a.point;
            center.position[0] += if GetDirection(&r.resources) == MovementDirection::Right {
                70
            } else {
                -70
            };
            field.advance(now, center, actors, out);
        }
    }

    /// 73A8C9 的目标数量从 S15 插值到 S16 或 S17，轮盘速度另取 100…200。
    pub(super) fn collider_speed(
        &self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        rate: f32,
    ) -> Result<()> {
        let skill = &r.skills.skills[&FLUORE_COLLIDER];
        let limit = GetIntData(skill, 14, Some(m)) as f32;
        let n = blend(
            GetIntData(skill, 15, Some(m)),
            GetIntData(skill, if self.grade == 2 { 17 } else { 16 }, Some(m)),
            rate,
            limit,
        );
        let speed = blend(100, 200, rate, limit);
        r.movement.SetStaticSpeedInfo([RateSource::Fixed as i32; 2],
            [1000, speed * 10],
            [1.; 2],
            &mut r.physics,
            &mut r.resources,
        )?;
        if let Some(o) = w
            .instances
            .iter_mut()
            .find(|o| !o.dead && o.definition.index == device::FLUORE_COLLIDER)
        {
            o.collider_speed(n, speed as f32, r.resources.now_ms)?;
        }
        Ok(())
    }

    /// 742BB5 失败档不接受加速。每次只给角色发四字节，角色接收时再找到机器。
    pub(super) fn collider_work(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if self.grade != 0 && self.refresh.as_mut().is_some_and(|t| t.isOnEvent(now)) {
            let rate = self.repeat.rate(now) as f32;
            self.notify(r.network_identity, FLUORE_COLLIDER as u8, rate.to_le_bytes());
            self.collider_speed(r, m, w, rate)?;
        }
        Ok(())
    }

    /// 73AA33、696510 前者只更新主体，后者还要改变所有附层及炉体独立时钟。
    pub(super) fn furnace_speed(
        &mut self,
        r: &mut CharacterRuntime,
        w: &mut ObjectWorld,
        data: &[u8; 19],
        object: Option<u32>,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        let rate = f32::from_le_bytes(data[1..5].try_into()?);
        let limit = f32::from_le_bytes(data[5..9].try_into()?);
        let word = |i: usize| i32::from(u16::from_le_bytes([data[i], data[i + 1]]));
        let speed = blend(word(9), word(11), rate, limit) as f32;
        let Some(id) = object else {
            return r.resources.set_animation_speed(speed);
        };
        let interval = blend(word(15), word(13), rate, limit);
        if let Some(t) = self.furnace.volley.as_mut() {
            t.setParameter(interval, -1, false, false);
        } else {
            self.furnace.volley = Some(IntervalTimer::new(interval, -1, false, false));
        }
        use MovementDirection::*;
        self.furnace.directions = [
            Some(match data[17] {
                0 => Left,
                1 => Right,
                _ => Stopped,
            }),
            Some(match data[18] {
                2 => Up,
                3 => Down,
                _ => Stopped,
            }),
        ];
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("furnace missing")?;
        if let Some(a) = &mut o.animation {
            a.setSpeedRate(speed, now)?;
        }
        for a in &mut o.attached {
            a.clock.setSpeedRate(speed, now)?;
        }
        Ok(())
    }

    /// 73F735 与 69DF 段的失败分支均由角色按有符号三坐标播放拆解。
    pub(super) fn drill_end(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        at: [i32; 3],
    ) -> Result<()> {
        let mut data = [0; 7];
        data[0] = 1;
        for (part, value) in data[1..].chunks_exact_mut(2).zip(at) {
            part.copy_from_slice(&(value as i16).to_le_bytes());
        }
        self.notify(r.network_identity, DRILL_SKILL as u8, data);
        if let Some(o) = w
            .instances
            .iter_mut()
            .rev()
            .find(|o| o.definition.index == device::MEGA_DRILL)
        {
            o.device_pieces(at, r.resources.now_ms);
        }
        self.explode(r, m, w, 23051, at)
    }
}

impl PlayerCharacter {
    /// 客户端按当前装置的实际牵引状态决定是否构造全场候选表。
    pub fn has_device_pull(&self) -> bool {
        self.profession.mage()
            .is_some_and(|m| m.devices.pull.is_some() || m.devices.active == Some(FLUORE_COLLIDER))
    }

    /// 05h 状态请求与 1Ah 变更共用角色发布器。
    pub(crate) fn take_device_effects(&mut self) -> Vec<PeerMessage> {
        self.profession.mage_mut().map_or_else(Vec::new, |mage| {
            std::mem::take(&mut mage.devices.notifications)
        })
    }

    /// 钻孔车、电鳗碰撞机、加热炉既可通知角色也可通知设备，其他同号效果仍按受体类型判定。
    pub(crate) const DEVICE_EFFECTS: std::ops::RangeInclusive<u8> = DRILL_SKILL as u8..=FURNACE_SKILL as u8;

    /// 同一席位先核对对象来源，再检查技能和动作，观察席不会在此入口重发 15h。
    pub fn receive_device_effect<'a>(&mut self, body: impl dnf_protocol::peer::ReadSkillEffect<'a>) -> Result<bool> {
        let Some(mage) = self.profession.mage_mut() else {
            return Ok(false);
        };
        let d = &mut mage.devices;
        let r = &mut self.runtime;
        let m = &mut self.skill_environment.modifier;
        if IsMyControlObject(r) || r.hp.dead || r.network_identity.is_none() {
            return Ok(false);
        }
        let w = &mut self.objects;
        let Ok(body) = body.read_skill_effect() else { return Ok(false) };
        let (header, data) = body.parts();
        match header.skill {
            device::GRAVITY_END if data.is_empty() => {
                return Ok(w
                    .instances
                    .iter_mut()
                    .find(|o| o.network_identity() == Some(header.identity))
                    .is_some_and(|o| o.receive_gravity_end()));
            }
            device::FACTORY_RATE if d.active == Some(FUSION_CRAFT) && data.len() == 1 => {
                let Some(o) = w.instances.iter_mut().find(|o| {
                    !o.dead
                        && !o.isMyControlObject()
                        && o.fusion_rate_source()
                        && o.network_identity() == Some(header.identity)
                }) else {
                    return Ok(false);
                };
                return o.device_rate(data[0], r.resources.now_ms);
            }
            device::FLUORE_TARGETS if d.active == Some(FUSION_CRAFT) => {
                let Ok(p) = dnf_protocol::peer::SkillTargetPacket::decode_body(body) else {
                    return Ok(false);
                };
                return Ok(w.receive_fluore_targets(p, r.resources.now_ms));
            }
            device::ADD_TARGETS | device::REMOVE_TARGETS if d.active == Some(FLUORE_COLLIDER) => {
                let Ok(p) = dnf_protocol::peer::SkillTargetPacket::decode_byte_count(body) else {
                    return Ok(false);
                };
                return Ok(w.receive_collider_targets(p));
            }
            id if i32::from(id) == DRILL_SKILL && d.active == Some(DRILL_SKILL) && !d.ended => {
                if let Some(p) = body.fixed::<5>() {
                    let rate = f32::from_le_bytes(p.data[1..].try_into()?);
                    if p.data[0] != 0
                        || GetState(&r.action).job::<MageState>() != Some(MegaDrill)
                        || Some(p.identity) != r.network_identity
                        || !rate.is_finite()
                        || rate < 0.
                    {
                        return Ok(false);
                    }
                    d.drill_speed(r, m, &mut self.effects, rate)?;
                    return Ok(true);
                }
                let Some(p) = body.fixed::<7>() else {
                    return Ok(false);
                };
                if p.data[0] != 1 || Some(p.identity) != r.network_identity {
                    return Ok(false);
                }
                let Some(o) = w
                    .instances
                    .iter_mut()
                    .rev()
                    .find(|o| !o.dead && o.definition.index == device::MEGA_DRILL)
                else {
                    return Ok(false);
                };
                let at = std::array::from_fn(|i| {
                    i32::from(i16::from_le_bytes([p.data[1 + i * 2], p.data[2 + i * 2]]))
                });
                o.device_pieces(at, r.resources.now_ms);
                d.ended = true;
            }
            id if i32::from(id) == FLUORE_COLLIDER
                && d.grade != 0
                    && GetState(&r.action).job::<MageState>() == Some(FluoreCollider) =>
            {
                let Some(p) = body.fixed::<4>() else {
                    return Ok(false);
                };
                let rate = f32::from_le_bytes(p.data);
                if Some(p.identity) != r.network_identity || !rate.is_finite() || rate < 0. {
                    return Ok(false);
                }
                d.collider_speed(r, m, w, rate)?;
            }
            id if i32::from(id) == FURNACE_SKILL
                && d.active == Some(FURNACE_SKILL)
                    && GetState(&r.action).job::<MageState>() == Some(HeatingFurnace) =>
            {
                if let Some(p) = body.fixed::<5>() {
                    let Some(o) = w.instances.iter_mut().find(|o| {
                        o.network_identity() == Some(p.identity)
                            && !o.dead
                            && o.definition.index == device::HEATING_FURNACE
                    }) else {
                        return Ok(false);
                    };
                    let Some((grade, _)) = o.furnace_data() else {
                        return Ok(false);
                    };
                    let index = if grade == 2 { 23061 } else { 23057 };
                    let mut valid = false;
                    for jump in [false, true] {
                        let (damage, size) = Devices::blast_data(r, m, index, 0, jump)?;
                        valid |= p.data[0] == 0
                            && p.data[1..3] == (damage as u16).to_le_bytes()
                            && p.data[3..] == size;
                    }
                    return Ok(valid && o.furnace_finish(r.resources.now_ms));
                }
                let Some(p) = body.fixed::<19>() else {
                    return Ok(false);
                };
                let rate = f32::from_le_bytes(p.data[1..5].try_into()?);
                let dirs = [p.data[17], p.data[18]];
                if !rate.is_finite()
                    || rate < 0.
                    || !matches!(dirs, [0 | 1 | 4, 2 | 3 | 4])
                    || furnace_data(r, m, rate, dirs) != p.data
                {
                    return Ok(false);
                }
                let object = if Some(p.identity) == r.network_identity {
                    None
                } else {
                    let Some(o) = w.instances.iter().find(|o| {
                        o.network_identity() == Some(p.identity)
                            && !o.dead
                            && o.definition.index == device::HEATING_FURNACE
                    }) else {
                        return Ok(false);
                    };
                    Some(o.id)
                };
                d.furnace_speed(r, w, &p.data, object)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

impl Devices {
    /// 66300C 先推进装置，再按实际物件类型提交碰撞机、技艺融合和重力烟雾的本帧图形。
    pub(in crate::jobs) fn advance_graphics(
        &self,
        world: &mut ObjectWorld,
        particles: &mut crate::particle_scene::ParticleScene,
        now_ms: i32,
    ) -> Result<()> {
        for o in &mut world.instances {
            if o.definition.index == device::FLUORE_COLLIDER {
                o.collider_graphics(particles, now_ms)?;
            }
            if matches!(o.definition.index, device::FLUORE_RASA | device::LANTERN_FACTORY | device::FROST_SPIN_MACHINE | device::FUSION_END) {
                o.fusion_graphics(particles, now_ms)?;
            }
            if o.gravity_direct() {
                o.gravity_smoke(particles, now_ms)?;
            }
        }
        Ok(())
    }
}
