//! CNGrenade 5F7950。2 飞行、3 滚动、4 爆炸均保留同一个物件和创建时钟。
/// 5F7950 手雷由飞行转为滚动，短引信可从飞行直接引爆。
const FLYING: u8 = crate::passive_object::state::FIRST_CUSTOM;
const ROLLING: u8 = 3;
pub(super) const EXPLODING: u8 = 4;
/// 618112、6753E6 和 675532 都按同一模板号区分 MOB 手雷。
pub(super) const STATUE_GRENADE: u32 = 30536;

use crate::global::animation::AnimationSetPause;
use crate::global::attack::SetCurrentAttackPower;
use crate::global::object::GetZPos;
use super::*;
use crate::{attack::AttackActiveStatus, character::active_status::ActiveStatus};

/// 6756D0 的附加数据只属于这枚手雷。状态写入爆炸 ETC ATK 0，不能污染飞行 ATK。
pub(super) struct Parameters {
    fuse: u16,
    diameter: u16,
    status: Option<AttackActiveStatus>,
}

impl Parameters {
    /// 67578A…675C22 在两个 WORD 后按类型读感电或冰冻，等级在报文中是单精度数。
    pub(super) fn read(r: &mut dnf_protocol::Reader<'_>) -> Result<Box<Self>> {
        let fuse = r.u16()?;
        let diameter = r.u16()?;
        let status = if r.finish().is_ok() {
            None
        } else {
            let kind = ActiveStatus::from_id(i32::from(r.u8()?))?;
            ensure!(
                matches!(kind, ActiveStatus::Freeze | ActiveStatus::Lightning),
                "invalid grenade status"
            );
            let probability = f32::from_bits(r.u32()?);
            let level = f32::from_bits(r.u32()?);
            ensure!(
                probability.is_finite() && level.is_finite(),
                "invalid grenade parameters"
            );
            let duration = r.u32()? as i32;
            let parameters = (0..kind.parameter_count())
                .map(|_| Ok(r.u32()? as i32))
                .collect::<Result<Vec<_>>>()?;
            Some(AttackActiveStatus {
                status: kind as i32,
                probability,
                level: crate::numeric::truncate_i32(f64::from(level)),
                duration,
                parameters,
            })
        };
        Ok(Box::new(Self {
            fuse,
            diameter,
            status,
        }))
    }
}

pub(super) struct Resources {
    rolling: AttachedClip,
    blast: Blast,
    ice_layers: Option<[AttachedClip; 2]>,
    explosion: AttackInfo,
    sound: String,
}

/// 每组先存 +FC 的主体，再存 +104 的负一层。675532 的固定组合与高度无关。
enum Blast {
    Fixed { fuse: i32, layers: [AttachedClip; 2] },
    ByHeight { air: [AttachedClip; 2], ground: [AttachedClip; 2] },
}

impl Resources {
    /// 67548F 从 +1D8(0) 取固定引信，67552C 按模板选择 ETC。仅主层参与攻击。
    pub(super) fn load(pvf: &Archive, owner: &str, d: &PassiveObjectDocument, index: u32) -> Result<Self> {
        let layer = |slot: usize, n| {
            AttachedClip::load(
                pvf,
                owner,
                d.motions.get(slot).context("missing CNGrenade ANI")?,
                0,
                n,
            )
        };
        let path = relative(owner, d.attacks.first().context("missing CNGrenade ATK")?)?;
        Ok(Self {
            rolling: layer(0, 0)?,
            blast: if index == STATUE_GRENADE {
                Blast::Fixed {
                    fuse: *d.int_data.first().context("missing CNGrenade fuse")?,
                    layers: [layer(1, 0)?, layer(2, -1)?],
                }
            } else {
                Blast::ByHeight {
                    air: [layer(2, 0)?, layer(1, -1)?],
                    ground: [layer(4, 0)?, layer(3, -1)?],
                }
            },
            // 67558F…6755D9 仅 22221 另挂 ETC 6 和 5，分别处于 -2 和 -3。
            ice_layers: if d.motions.len() == 7 {
                Some([layer(6, -2)?, layer(5, -3)?])
            } else {
                None
            },
            explosion: ResourceCheck::default()
                .attack(pvf, &path)?
                .context("missing grenade explosion")?,
            sound: d
                .string_data
                .first()
                .context("missing CNGrenade sound")?
                .clone(),
        })
    }

    /// 67549B 与 67571D 均写入 +87C，角色手雷由附加区提供，石像由 OBJ 提供。
    fn fuse(&self, additional: Option<&Parameters>) -> Option<i32> {
        match self.blast {
            Blast::Fixed { fuse, .. } => Some(fuse),
            Blast::ByHeight { .. } => additional.map(|p| i32::from(p.fuse)),
        }
    }
}
impl PassiveObject {
    /// 675468 初始化飞行状态，675062 只播放一次循环；换动作、销毁都取消同组声音。
    pub(super) fn start_grenade(&mut self) {
        if matches!(self.definition.class, factory::Class::CNGrenade(_)) {
            self.received_state = Some(FLYING);
            self.vanish_on_collision = false;
            self.play_motion_sound(10000, "THROW_GRENADE_LOOP");
        }
    }

    /// 6754C0 飞行可直接爆炸，着地后只能从滚动进入爆炸。
    pub(crate) fn grenade_transition(&self, state: u8) -> bool {
        matches!(self.definition.class, factory::Class::CNGrenade(_))
            && matches!(
                (self.getState(), state),
                (Some(FLYING), ROLLING | EXPLODING) | (Some(ROLLING), EXPLODING)
            )
    }

    /// 675120 在 STUCK 检查之前处理短引信的直接接触，爆炸二次命中不再进入此分支。
    pub(super) fn short_fuse_contact(&self) -> bool {
        self.getState() == Some(FLYING)
            && self.grenade_fuse().is_some_and(|fuse| fuse < 1000)
    }

    /// 飞行与滚动共用出生时钟，675120、674A90 和 6750F4 读取同一引信。
    fn grenade_fuse(&self) -> Option<i32> {
        let factory::Class::CNGrenade(data) = &self.definition.class else { return None };
        data.fuse(self.additional.grenade.as_deref())
    }

    /// 675642 首次弹跳由 05 两端各自重置 PTL；674B20 后续落地通过 09 同步。
    fn rebound(&mut self, now: i32, initial: bool, received: Option<&[u8; 103]>) -> Result<bool> {
        let Some(mut doc) = self.particle.clone() else {
            return Ok(false);
        };
        let block = Arc::make_mut(&mut doc);
        if !initial && block.axes[0].first[0] < 10 {
            // 停滚分支不生成 09h，重放旧包不能提前把接收席的运动时钟截断。
            if received.is_some() {
                return Ok(false);
            }
            self.particle = None;
            self.motion.velocity = [0.; 3];
            if let Some(clock) = &mut self.animation {
                AnimationSetPause(clock, true, now)?;
            }
            return Ok(false);
        }
        block.axes[0].first[0] /= 2;
        let z = block.axes[2].first[0];
        let speed = if initial || z <= 0 { 100 } else { z / 2 };
        let [x, y, _] = if received.is_some() {
            self.particle_position_at(now)?
        } else {
            self.position()
        };
        let pos = crate::global::particle::SetObjectBounding(block, [x, y], speed);
        if initial {
            let m = moving::movement(&doc, pos, self.motion.right)?;
            self.motion = moving::initial_motion(&m, now);
            self.particle = Some(doc);
            Ok(true)
        } else {
            self.restart_particle(doc, pos, self.motion.right, now, received)
        }
    }

    /// 674C80 障碍只消去首段 X、Z，保留 PTL 重力。674B20 接收端以原运动块核验每次衰减。
    pub(super) fn grenade_particle(&mut self, bytes: &[u8; 103], now: i32) -> Result<bool> {
        if self.getState() == Some(ROLLING) {
            return self.rebound(now, false, Some(bytes));
        }
        if self.getState() != Some(FLYING) {
            return Ok(false);
        }
        let Some(mut doc) = self.particle.clone() else {
            return Ok(false);
        };
        let doc_mut = Arc::make_mut(&mut doc);
        if doc_mut.axes[0].first[0] == 0 && doc_mut.axes[2].first[0] == 0 {
            return Ok(false);
        }
        doc_mut.axes[0].first[0] = 0;
        doc_mut.axes[2].first[0] = 0;
        let pos = std::array::from_fn(|i| {
            i32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
        });
        let [x, y, z] = self.position();
        if pos[2] != z || x.abs_diff(pos[0]) > 100 || y.abs_diff(pos[1]) > 100 {
            return Ok(false);
        }
        self.restart_particle(doc, pos, self.motion.right, now, Some(bytes))
    }

    /// 674D1E 使用 +B8、+BC 原点检查。限飞行阶段，滚动不再重复碰撞修正。
    pub(super) fn grenade_blocked(
        &mut self,
        map: Option<&crate::world::CNRDMap>,
        bodies: &[MovementBody],
        now: i32,
    ) -> Result<()> {
        if self.getState() != Some(FLYING) || !self.native_controls() {
            return Ok(());
        }
        let Some(mut doc) = self.particle.clone() else {
            return Ok(());
        };
        let Some(pos) = self.particle_origin(map, bodies) else {
            return Ok(());
        };
        let axes = &mut Arc::make_mut(&mut doc).axes;
        if axes[0].first[0] == 0 && axes[2].first[0] == 0 {
            return Ok(());
        }
        axes[0].first[0] = 0;
        axes[2].first[0] = 0;
        self.restart_particle(doc, pos, self.motion.right, now, None)?;
        Ok(())
    }

    /// 67551D 以 Z 严格大于三十切到空中图层。675628 安装 ETC ATK 0，清飞行命中记录。
    pub(super) fn grenade_state(&mut self, state: u8, now: i32) -> Result<bool> {
        if !matches!(self.definition.class, factory::Class::CNGrenade(_)) {
            return Ok(false);
        }
        ensure!(self.grenade_transition(state), "invalid CNGrenade state");
        let def = self.definition.clone();
        let factory::Class::CNGrenade(data) = &def.class else {
            unreachable!()
        };
        self.received_state = Some(state);
        if state == ROLLING {
            // 675081 控制席先推进飞行轨迹再发 05。提前收到时补齐落地这一段，避免滚动原点落后。
            if self.remote && self.last < now && let Some(doc) = &self.particle {
                self.motion.step(doc, now)?;
            }
            self.rebound(now, true, None)?;
            let body = &data.rolling;
            self.install_motion(body.path.clone(), Some(body.clip.clone()), now)?;
        } else {
            // 6753E6 直接跳至 675468，固定组合保留 ETC ATK 0 的原伤害和动画尺寸。
            let mut attack = data.explosion.clone();
            let ([body, effect], scale) = match &data.blast {
                Blast::Fixed { layers, .. } => (layers, 1.),
                Blast::ByHeight { air, ground } => {
                    let params = self.additional.grenade.take().context("missing grenade parameters")?;
                    SetCurrentAttackPower(&mut attack, self.level as f32 * self.fixed_damage_scale);
                    if let Some(status) = params.status {
                        attack.active_status[0] = status;
                    }
                    (if GetZPos(self) > 30 { air } else { ground }, f32::from(params.diameter) * (1. / 300.))
                }
            };
            self.particle = None;
            self.motion.velocity = [0.; 3];
            self.pending_impact = false;
            self.awaiting_removal = false;
            self.install_motion(body.path.clone(), Some(body.clip.clone()), now)?;
            for clip in std::iter::once(effect).chain(data.ice_layers.iter().flatten())
            {
                let mut layer = clip.start(now, 0.)?;
                layer.scale = scale;
                self.attached.push(layer);
            }
            if scale != 1. {
                self.scale_motion(scale)?;
            }
            self.class_sound(&data.sound);
            self.attack = Some(attack);
            self.attack_enabled = true;
            self.history.reset_for_attack();
        }
        Ok(true)
    }

    /// 674A90 长引信的末五百毫秒改变着色，不修改动画模板。
    pub(super) fn grenade_color(&self) -> Option<[u8; 4]> {
        let fuse = self.grenade_fuse()?;
        let remaining = fuse - self.last.wrapping_sub(self.last_class_reset);
        if self.getState() == Some(EXPLODING) || fuse < 1000 || remaining >= 500 {
            return None;
        }
        let alpha = crate::random::interpolate_range(255., 0., remaining, 500);
        Some([255, 0, 0, crate::numeric::truncate_i32(alpha) as u8])
    }

    /// 675081 先检查落地，再检查物件总年龄。改轴不能重置引信。副本等待 05、17。
    pub(super) fn advance_grenade(&mut self, now: i32, finished: bool) -> Result<bool> {
        if !matches!(self.definition.class, factory::Class::CNGrenade(_)) {
            return Ok(false);
        }
        if self.getState() == Some(EXPLODING) {
            if finished && self.native_controls() {
                self.destroy()?;
            }
            return Ok(true);
        }
        let fuse = self.grenade_fuse().unwrap_or_default();
        if GetZPos(self) <= 0 {
            if self.getState() == Some(FLYING) && self.native_controls() {
                self.request_action(ActionTarget::Custom(1), now)?;
            } else if self.getState() == Some(ROLLING)
                && (self.native_controls()
                    || self
                        .particle
                        .as_ref()
                        .is_some_and(|d| d.axes[0].first[0] < 10))
            {
                self.rebound(now, false, None)?;
            }
        }
        if self.native_controls() && now.wrapping_sub(self.last_class_reset) >= fuse {
            self.request_action(ActionTarget::Custom(2), now)?;
        }
        Ok(true)
    }
}
