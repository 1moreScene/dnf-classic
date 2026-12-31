//! 63E8B0、63F2D0、63F830、63FAF0。预警结束后由 CNEpidemicRasa 管理命中、附身和到期。

const WARNING: u8 = 0;
const SEEKING: u8 = 1;
const BINDING: u8 = 2;
const BOUND: u8 = 3;

use dnf_pvf::equipment::change_status as stat;
use crate::character::active_status::ActiveStatus;
use crate::jobs::constants::swordman::EPIDEMIC_RASA;
use crate::global::animation::IsEnd;
use crate::global::skill::{GetIntData, GetSkill};
use super::*;
use crate::attack::AttackActiveStatus;
use crate::combat::target_kind::TargetKind;
use crate::random::room_random;
use crate::skill::SkillSource;
use dnf_protocol::peer::ObjectMessage;
use dnf_pvf::equipment::ChangeStatus;

pub(super) struct Motions {
    pub(super) marker: Arc<ObjectDefinition>,
    pub(super) warning: AttachedClip,
    clips: Vec<AttachedClip>,
}

impl Motions {
    /// 6CBF00 的预警动作一和 20042 的七个额外动作在角色载入时一起读取。
    pub(super) fn load(a: &Archive, owner: &str, names: &[String]) -> Result<Box<Self>> {
        ensure!(names.len() == 7, "invalid CNEpidemicRasa motions");
        let marker = Arc::new(ObjectDefinition::load(a, warning::MAGIC_TARGET_WARNING)?);
        let name = marker
            .document
            .motions
            .get(1)
            .context("missing Rasa warning")?;
        let warning = AttachedClip::load(a, &marker.owner, name, 0, 0)?;
        let clips = names
            .iter()
            .map(|n| AttachedClip::load(a, owner, n, 0, 1))
            .collect::<Result<_>>()?;
        Ok(Box::new(Self {
            marker,
            warning,
            clips,
        }))
    }
}

#[derive(Clone)]
pub(crate) struct Parameters {
    pub(crate) data: [u8; 12],
    pub(crate) seed: u32,
}

const DRAW: u32 = 0x14a6c9a;

/// 63F3F6..63F751 按抽取顺序记录异常及概率起始列，收发两端用同一张表。
const STATUSES: [(ActiveStatus, i32); 3] = [
    (ActiveStatus::Poison, 6),
    (ActiveStatus::Blind, 10),
    (ActiveStatus::Bleeding, 15),
];

/// 只接受罗刹能发出的异常，其他异常和空槽不能驱动这次攻击。
pub(super) fn status_columns(id: i32) -> Option<(ActiveStatus, i32)> {
    STATUSES.into_iter().find(|(kind, _)| *kind as i32 == id)
}

impl Parameters {
    /// 63F176 每次从同一个房间种子编号取方向。
    pub(crate) fn right(&self) -> bool {
        room_random(self.seed, DRAW, 2) != 0
    }
}

impl SkillSource<'_> {
    /// 63E9F0 对特殊怪物、领主等分别取对应比例，其余目标直接取原值。
    fn changes(&mut self, kind: TargetKind, [source, target]: [f32; 2]) -> [ChangeStatus; 3] {
        // 63EA41、63EA75、63EAB3 和 63EAF5 的 562570 所有者参数为零。
        let rate_at = |column| {
            GetSkill(self.skills, EPIDEMIC_RASA)
                .map_or(0, |s| GetIntData(s, column, None))
        };
        let rate = match kind {
            TargetKind::Champion => rate_at(2),
            TargetKind::Special => rate_at(3),
            TargetKind::Hell => rate_at(4),
            TargetKind::Boss => rate_at(5),
            TargetKind::Normal | TargetKind::HumanArmor => 100,
        };
        std::array::from_fn(|i| {
            let mut n = self.level(EPIDEMIC_RASA, i as i32 + 2).wrapping_mul(rate) / 100;
            if i == 1 {
                // 63FD4E..63FD6A 只对物理防御应用 44ABC0 返回的类别一倍率。
                let scaled = (f64::from(n) * f64::from(source)) as f32;
                n = crate::numeric::truncate_i32(f64::from(scaled) / f64::from(target));
            }
            crate::global::status::CreateChangeStatus([stat::ATTACK_SPEED, stat::PHYSICAL_DEFENSE, stat::HIT_RECOVERY][i], false, -n as f32)
        })
    }
    /// 63F3F6..63F751 的各组以概率、等级、持续时间开头。失明有两个附加参数。
    fn status(&mut self, status: i32) -> Result<AttackActiveStatus> {
        let (kind, first) = status_columns(status).context("invalid Rasa status")?;
        let count = kind.parameter_count() as i32;
        Ok(AttackActiveStatus {
            status,
            probability: self.level(EPIDEMIC_RASA, first) as f32 * 0.1,
            level: self.level(EPIDEMIC_RASA, first + 1),
            duration: self.level(EPIDEMIC_RASA, first + 2),
            parameters: (0..count).map(|i| self.level(EPIDEMIC_RASA, first + 3 + i)).collect(),
        })
    }
}

pub(super) struct Child {
    params: Box<Parameters>,
    expires: i32,
    next: i32,
    interval: i32,
    phase: u8,
    bound: Option<Binding>,
}

struct Binding {
    target: Identity,
    slot: usize,
    effects: [ChangeStatus; 3],
    offset: [i32; 2],
    goal: [i32; 2],
    step: i32,
}

impl ObjectWorld {
    /// 63E8B0 开始计时。预警等待时间不占用对象寿命。
    pub(super) fn start_rasa(&mut self, id: u32, params: Box<Parameters>, now: i32) -> Result<()> {
        let o = self
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing Rasa")?;
        let [a, b, c, d, ..] = params.data;
        let lifetime = i32::from(u16::from_le_bytes([a, b]));
        let interval = i32::from(u16::from_le_bytes([c, d]));
        ensure!(
            lifetime > 0 && interval > 0 && o.attack.is_some(),
            "invalid Rasa data"
        );
        let factory::Class::CNEpidemicRasa(src) = &o.definition.class else {
            anyhow::bail!("invalid Rasa class")
        };
        o.attached.push(src.clips[0].start(now, 0.)?);
        o.rasa = Some(Box::new(Child {
            params,
            expires: now.wrapping_add(lifetime),
            next: now.wrapping_add(interval),
            interval,
            phase: WARNING,
            bound: None,
        }));
        Ok(())
    }
    /// 63EF20、63FB20 统计房间内已经附在同一目标的对象，预警与尚未命中的罗刹不计数。
    pub(crate) fn rasa_occupancy(&self) -> std::collections::HashMap<Identity, [bool; 3]> {
        let mut slots = self
            .shared_triggers
            .as_ref()
            .and_then(|t| t.rasa.get())
            .map(|table| table.lock().unwrap().clone())
            .unwrap_or_default();
        for o in &self.instances {
            if !o.dead
                && let Some((target, n)) = o.rasa_binding()
            {
                slots.entry(target).or_default()[n] = true;
            }
        }
        slots
    }
    /// 63FE33 附身后的三个变化跟随目标，不依赖阵的距离和存续时间。
    pub(crate) fn collect_rasa(
        &self,
        changes: &mut Vec<(Identity, ChangeStatus)>,
        fields: &mut crate::character::equipment_effects::AuraChanges,
    ) {
        for o in &self.instances {
            if !o.dead
                && let Some(r) = &o.rasa
                && let Some(b) = &r.bound
            {
                // 63FDDC 经 +58 取 this+4，63FDF4 再加 3Ch，先写期限再经 +50 挂接。
                for change in &b.effects {
                    fields.register(b.target, change, Some(r.expires));
                    changes.push((b.target, change.clone()));
                }
            }
        }
    }
}

impl PassiveObject {
    /// 6C11D0 的火球始终提交地面标记；63E83F..63E854 的罗刹仅在待机未附身时提交。
    pub fn shows_flying_monster_mark(&self) -> bool {
        !self.dead
            && (matches!(self.definition.class, factory::Class::CNCosmoFiendFireBall(_)) || self
                .rasa
                .as_ref()
                .is_some_and(|r| r.phase == SEEKING && r.bound.is_none()))
    }

    /// 63FB85、63FB8D 同时读出绑定目标和已占用的位置。
    pub(crate) fn rasa_binding(&self) -> Option<(Identity, usize)> {
        let b = self.rasa.as_ref()?.bound.as_ref()?;
        Some((b.target, b.slot))
    }
    /// 63F8A4、63FF07、63F339 使用相邻的主动作、附层动作替换上一组。
    fn rasa_motion(&mut self, n: usize, now: i32) -> Result<()> {
        let factory::Class::CNEpidemicRasa(src) = &self.definition.class else {
            anyhow::bail!("invalid Rasa motion")
        };
        let body = &src.clips[n];
        let layer = src.clips[n + 1].start(now, 0.)?;
        self.install_motion(body.path.clone(), Some(body.clip.clone()), now)?;
        self.attached.push(layer);
        Ok(())
    }
    /// 63FAF0 只在第一次成功命中活动对象时占位。后续异常直击不重启寿命。
    pub(crate) fn bind_rasa(
        &mut self,
        id: Identity,
        kind: TargetKind,
        scales: [f32; 2],
        height: i32,
        now: i32,
        source: &mut SkillSource<'_>,
    ) -> Result<()> {
        let Some(r) = self.rasa.as_mut().filter(|r| r.bound.is_none()) else {
            return Ok(());
        };
        let table = self.state.flags.room.rasa.get_or_init(Default::default);
        let slot = {
            let mut map = table.lock().unwrap();
            let slots = map.entry(id).or_default();
            if slots.iter().all(|&v| v) {
                return Ok(());
            }
            let mut draw = DRAW;
            let n = loop {
                let n = room_random(r.params.seed, draw, 3) as usize;
                if !slots[n] {
                    break n;
                }
                draw = draw.wrapping_add(1);
            };
            slots[n] = true;
            n
        };
        r.phase = BINDING;
        r.expires = now.wrapping_add(source.level(EPIDEMIC_RASA, 19));
        self.motion.right = slot != 1;
        // 63FEAD 取 stay 第 0 帧，AD6285 用 ANI 的 X 加 IMG 裁剪起点和宽度。
        // Citris-60 s-01 第 12 帧的原始记录与独立核对见 epidemic-rasa.md。
        let reach = (-47 + 31 + 32) / 2;
        let dx = if self.motion.right { -reach } else { reach };
        r.bound = Some(Binding {
            target: id,
            slot,
            effects: source.changes(kind, scales),
            offset: [0; 2],
            goal: [dx, (height / 4) * slot as i32 - 48],
            step: now,
        });
        self.attack_enabled = false;
        self.rasa_motion(3, now)
    }
    /// 63F79F..63F7F7 按目标当前位置和高度构造接触，禁止使用附身动画的坐标向周围溅射。
    pub fn rasa_contact(
        &self,
        id: Identity,
        [x, y, z]: [i32; 3],
        height: i32,
    ) -> Option<crate::collision::CollisionBox> {
        if self.remote || self.dead || !self.attack_enabled || self.rasa_binding()?.0 != id {
            return None;
        }
        Some(crate::collision::CollisionBox::from_bounds([
            x,
            y,
            z + height / 2,
            0,
            0,
            0,
        ]))
    }
    /// 63F2D0 空向量进入附身循环，单项向量只改当前对象的 ATK 第一个异常槽。
    pub(crate) fn rasa_state(
        &mut self,
        args: &[i32],
        now: i32,
        source: Option<&mut SkillSource<'_>>,
    ) -> Result<()> {
        let r = self.rasa.as_mut().context("missing Rasa state")?;
        match args {
            [] if r.phase == BINDING => {
                r.phase = BOUND;
                self.rasa_motion(5, now)?;
            }
            [status] if r.phase == BOUND => {
                self.attack
                    .as_mut()
                    .context("missing Rasa ATK")?
                    .active_status[0] = source.context("missing Rasa caster")?.status(*status)?;
                self.history.reset_for_attack();
                self.attack_enabled = true;
            }
            _ => anyhow::bail!("invalid Rasa state"),
        }
        self.received_state = Some(crate::passive_object::state::FIRST_CUSTOM);
        Ok(())
    }
    /// 63F918、63F9C5 控制端先发布状态，命中时双方读到相同的 ATK。
    fn request_rasa_state(
        &mut self,
        args: &[i32],
        now: i32,
        source: Option<&mut SkillSource<'_>>,
    ) -> Result<()> {
        self.rasa_state(args, now, source)?;
        if let Some([network_id, object_id]) = self.peer_id {
            self.messages.push(
                ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state: crate::passive_object::state::FIRST_CUSTOM,
                    arguments: args.to_vec(),
                })
                .message()?,
            );
        }
        Ok(())
    }
    /// 63F830..63FAD3，附身前依赖阵，附身后依赖受击者。仅控制端请求状态和周期攻击。
    pub(super) fn advance_rasa_child(
        &mut self,
        now: i32,
        alive: bool,
        field_alive: bool,
        source: Option<&mut SkillSource<'_>>,
    ) -> Result<()> {
        let Some(r) = self.rasa.as_mut() else {
            return Ok(());
        };
        if !alive || r.bound.is_none() && !field_alive || now.wrapping_sub(r.expires) >= 0 {
            return self.destroy();
        }
        let finished = self.animation.as_ref().is_some_and(|a| IsEnd(a));
        if let Some(b) = &mut r.bound {
            let Some(c) = self.scene.iter().find(|c| {
                c.alive && c.network == Some(b.target) && !matches!(c.kind, Kind::Passive(_))
            }) else {
                return self.destroy();
            };
            if r.phase == BOUND && now.wrapping_sub(b.step) >= 0 {
                for (v, g) in b.offset.iter_mut().zip(b.goal) {
                    *v += (g - *v).signum();
                }
                b.step = now.wrapping_add(10);
            }
            let [x, y, z] = c.position;
            self.motion.position =
                [x + b.offset[0], y + b.slot as i32 + 1, z + b.offset[1]].map(|v| v as f32);
            if !self.remote {
                self.attack_enabled = false;
            }
        }
        match r.phase {
            WARNING if finished => {
                r.phase = SEEKING;
                self.rasa_motion(1, now)?;
            }
            BINDING if !self.remote && finished => self.request_rasa_state(&[], now, source)?,
            BOUND if !self.remote && now.wrapping_sub(r.next) >= 0 => {
                r.next = r.next.wrapping_add(r.interval);
                let i = room_random(r.params.seed, DRAW, STATUSES.len() as u32);
                let (status, _) = STATUSES[i as usize];
                self.request_rasa_state(&[status as i32], now, source)?;
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
include!("epidemic_rasa_test.rs");
