//! 602D59、600768、600858 的三种枪炮师物件。飞行和爆炸使用同一个网络身份。
/// 飞行后主弹分离，子弹着地爆炸。
pub(super) const STINGER_FLYING: u8 = crate::passive_object::state::FIRST_CUSTOM;
pub(super) const STINGER_IMPACT: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UraniumPhase {
    Falling,
    Impact,
    Explosion,
}

use crate::character::active_status::ActiveStatus;
use crate::global::animation::{GetAnifRotateAngle, IsEnd};
use crate::global::attack::{
    SetCurrentAttackBonusRate, SetCurrentAttackPower, SetCurrentAttacknUpForce,
};
use crate::global::object::GetZPos;
use crate::global::skill::{GetLevelData, GetSkill};
use super::*;
use crate::{attack::AttackActiveStatus, skill::SkillSource};
use factory::Class;
use std::cell::RefCell;
mod footprint;
pub(super) use footprint::CNDrawFootprint;

/// 6865E0 的构造参数。首次落地只进行中间爆炸，随后才切换 ATK 和命中历史。
pub(super) struct Uranium {
    clips: [AttachedClip; 5],
    explosion: AttackInfo,
    physics: [i32; 5],
    shake: [[i32; 2]; 2],
}

/// 683170、683B00 保留飞行、分离和裂开的三层动画。
pub(super) struct Main {
    clips: [AttachedClip; 3],
    smoke: Vec<EffectClip>,
}

/// 6832E0 触地后把 ETC 2 切成主体，另外挂普通和地面层。
pub(super) struct Sub {
    clips: [AttachedClip; 5],
    sound_period: i32,
}

/// 按 OBJ 原有槽和相对路径预读附层。非反射攻击使用未修改的共享剪辑。
fn clips<const N: usize>(
    a: &Archive,
    owner: &str,
    d: &PassiveObjectDocument,
    layers: [i32; N],
) -> Result<[AttachedClip; N]> {
    let clips = layers
        .into_iter()
        .enumerate()
        .map(|(i, layer)| {
            AttachedClip::load(
                a,
                owner,
                d.motions.get(i).context("missing gunner bomb motion")?,
                0,
                layer,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    clips
        .try_into()
        .map_err(|_| anyhow::anyhow!("invalid gunner bomb motion count"))
}

impl Uranium {
    /// 6866E4…6867B9 读前五列，两段震屏各取两列。爆炸 ATK 对应 686987 的 ETC 0。
    pub(super) fn load(a: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        let &[vz, az, vx, ax, dx, mag1, ms1, mag2, ms2, ..] = d.int_data.as_slice() else {
            anyhow::bail!("incomplete UraniumBomb integer data")
        };
        let attack = d.attacks.first().context("missing UraniumBomb explosion")?;
        Ok(Box::new(Self {
            clips: clips(a, owner, d, [1, 0, -1, -3, -2])?,
            explosion: ResourceCheck::default()
                .attack(a, &relative(owner, attack)?)?
                .context("missing UraniumBomb ATK")?,
            physics: [vz, az, vx, ax, dx],
            shake: [[mag1, ms1], [mag2, ms2]],
        }))
    }
}

impl Main {
    /// D7D844 的 ETC 0、1、2 分别用于飞行附层、分离附层与分离后的主体。
    pub(super) fn load(a: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Box<Self>> {
        Ok(Box::new(Self {
            clips: clips(a, owner, d, [1, 2, 0])?,
            smoke: [
                "passiveobject/character/gunner/animation/stinger/smoke1.ani",
                "passiveobject/character/gunner/animation/stinger/smoke2.ani",
                "passiveobject/character/gunner/animation/stinger/smoke3.ani",
            ]
            .into_iter()
            .map(|path| EffectClip::load(a, path))
            .collect::<Result<_>>()?,
        }))
    }
}
impl Sub {
    /// 683343、68336A、683391 的原层序分别为 -1、1、2。
    pub(super) fn load(
        a: &Archive,
        owner: &str,
        d: &PassiveObjectDocument,
        female: bool,
    ) -> Result<Box<Self>> {
        Ok(Box::new(Self {
            // 6837D0 在 CNStingerSub 构造参数为 1 时每四枚响一次。
            sound_period: if female { 4 } else { 2 },
            clips: clips(a, owner, d, [1, -1, 0, 1, 2])?,
        }))
    }
}

pub(super) enum Flight {
    Uranium {
        ax: i32,
        damage: i32,
        scale: f32,
        phase: UraniumPhase,
    },
    Main {
        release: bool,
        window: [i32; 2],
        split: Option<i32>,
        emitted: bool,
        pending: bool,
        tail: RefCell<CNDrawFootprint>,
    },
    Sub,
}
impl PassiveObject {
    /// 68660A…6866CF。弹体增幅取预警后真正创建时的角色值，爆炸伤害已在发射时结算。
    pub(crate) fn start_uranium(&mut self, rate: f32, data: &[u8]) -> Result<()> {
        let Class::CNUraniumBomb(c) = &self.definition.class else {
            anyhow::bail!("unexpected UraniumBomb factory")
        };
        ensure!(data.len() == 7 && data[0] <= 1, "invalid UraniumBomb data");
        let sign = if data[0] == 1 { 1 } else { -1 };
        let [vz, az, vx, ax, dx] = c.physics;
        self.motion.position[0] -= (sign * dx) as f32;
        self.motion.velocity = [(vx * sign) as f32, 0., vz as f32];
        self.z_acceleration = Some(az);
        self.vanish_on_collision = false;
        self.attack
            .as_mut()
            .context("missing UraniumBomb ATK")?
            .damage = f32::from(u16::from_le_bytes([data[1], data[2]])) * rate;
        self.launcher_bomb = Some(Box::new(Flight::Uranium {
            ax: ax * sign,
            damage: i32::from(u16::from_le_bytes([data[3], data[4]])),
            scale: f32::from(u16::from_le_bytes([data[5], data[6]])) * 0.0025,
            phase: UraniumPhase::Falling,
        }));
        self.bomb_sound("DROP_04");
        Ok(())
    }

    /// 6867B9 用方向符号修正水平加速度，686C39 在落地时归零。
    pub(super) fn uranium_acceleration(&self) -> Option<i32> {
        match self.launcher_bomb.as_deref() {
            Some(Flight::Uranium { ax, .. }) => Some(*ax),
            _ => None,
        }
    }

    /// 683490 与 683620 共用附加字节，子弹的固定值为 DWORD，母弹从创建参数取得。
    pub(crate) fn start_stinger(&mut self, data: &[u8]) -> Result<()> {
        let now = self.last;
        // 683260 仅子弹调用 676060，6830F0 的母弹沿用 ANI 自带的倾角。
        let angle = if matches!(self.definition.class, Class::CNStingerSub(_)) {
            crate::particle::screen_rotation([
                self.motion.spawn.rotation[0],
                self.motion.spawn.rotation[1],
            ])
        } else {
            0.
        };
        let (flight, layer) = match &self.definition.class {
            Class::CNStinger(c) => {
                ensure!(matches!(data.len(), 9 | 13), "invalid Stinger arguments");
                let lo = u16::from_le_bytes([data[5], data[6]]);
                let hi = u16::from_le_bytes([data[7], data[8]]);
                ensure!(lo <= hi && data[4] != 0, "invalid Stinger split");
                (
                    Flight::Main {
                        release: false,
                        window: [lo.into(), hi.into()],
                        split: None,
                        emitted: false,
                        pending: false,
                        tail: RefCell::new(CNDrawFootprint::new(
                            f32::from_bits(0x3f48_f5c3),
                            self.random,
                        )),
                    },
                    &c.clips[0],
                )
            }
            Class::CNStingerSub(c) => {
                ensure!(matches!(data.len(), 8 | 12), "invalid StingerSub arguments");
                let atk = self.attack.as_mut().context("missing StingerSub ATK")?;
                SetCurrentAttackPower(atk, u32::from_le_bytes(data[..4].try_into()?) as f32);
                SetCurrentAttackBonusRate(atk, i16::from_le_bytes(data[4..6].try_into()?).into());
                SetCurrentAttacknUpForce(atk, i16::from_le_bytes(data[6..8].try_into()?).into());
                if data.len() == 12 {
                    atk.stuck = f32::from_le_bytes(data[8..12].try_into()?)
                }
                (Flight::Sub, &c.clips[0])
            }
            _ => anyhow::bail!("unexpected Stinger factory"),
        };
        self.received_state = Some(STINGER_FLYING);
        self.attack_enabled = false;
        self.attached.push(layer.start(now, angle)?);
        self.animation
            .as_mut()
            .context("missing Stinger basic motion")?
            .rotation = angle;
        self.launcher_bomb = Some(Box::new(flight));
        if matches!(self.definition.class, Class::CNStingerSub(_)) && self.level == 0 {
            self.bomb_sound("STINGER_DROP");
        }
        Ok(())
    }

    /// 6FFA00 只有角色本人仍持有发动键组时才允许继续飞行。
    pub(crate) fn stinger_release(&mut self, release: bool) {
        if let Some(Flight::Main { release: out, .. }) = self.launcher_bomb.as_deref_mut() {
            *out = release;
        }
    }

    /// 683D9E 主控只创建一批子弹。普通场景特效由两席分别取一次。
    pub(crate) fn take_stinger_split(&mut self) -> bool {
        if let Some(Flight::Main { pending, .. }) = self.launcher_bomb.as_deref_mut() {
            return std::mem::take(pending);
        }
        false
    }

    /// 4A5FA5 统一保留本次动画实际声源和朝向。
    fn bomb_sound(&mut self, tag: &str) {
        self.outputs.push((
            self.id,
            self.position(),
            self.motion.right,
            Command::Sound(tag.into()),
        ));
    }

    /// 683170、6832E0。主弹在状态三仍沿原 PTL 飞到分离附层结束；子弹在状态三直接进入爆炸。
    pub(super) fn stinger_state(&mut self, state: u8, now: i32) -> Result<bool> {
        let def = self.definition.clone();
        if !matches!(def.class, Class::CNStinger(_) | Class::CNStingerSub(_)) {
            return Ok(false);
        }
        ensure!(
            self.received_state == Some(STINGER_FLYING) && state == STINGER_IMPACT,
            "invalid Stinger state"
        );
        self.received_state = Some(STINGER_IMPACT);
        match (&def.class, self.launcher_bomb.as_deref_mut()) {
            (Class::CNStinger(c), Some(Flight::Main { split, .. })) => {
                *split = Some(now);
                let mut layer = c.clips[1].start(
                    now,
                    self.animation
                        .as_ref()
                        .map_or(0., |a| GetAnifRotateAngle(a)),
                )?;
                layer.clock.detach_on_finish = false;
                self.attached.push(layer);
            }
            (Class::CNStingerSub(c), Some(Flight::Sub)) => {
                self.motion.position[2] = 0.;
                self.motion.velocity = [0.; 3];
                self.particle = None;
                let body = &c.clips[2];
                self.install_motion(body.path.clone(), Some(body.clip.clone()), now)?;
                for i in [1, 3, 4] {
                    let mut layer = c.clips[i].start(now, 0.)?;
                    layer.ground = i > 1;
                    self.attached.push(layer);
                }
                self.attack_enabled = true;
                if self.level % c.sound_period == 0 {
                    self.bomb_sound("BOMB_03");
                }
            }
            _ => anyhow::bail!("missing Stinger flight"),
        }
        Ok(true)
    }

    /// 686934…686B88 在中间爆炸 ANI 结束时按创建等级读取感电四列，缩放同时作用于判交框和图层。
    fn uranium_explosion(
        &mut self,
        now: i32,
        source: &mut SkillSource<'_>,
        damage: i32,
        scale: f32,
    ) -> Result<()> {
        let def = self.definition.clone();
        let Class::CNUraniumBomb(c) = &def.class else {
            anyhow::bail!("invalid UraniumBomb explosion")
        };
        let skill = GetSkill(source.skills, crate::jobs::gunner::URANIUM).context("missing UraniumBomb skill")?;
        let mut col = |n| GetLevelData(skill, n, self.level, Some(source.modifier));
        let mut atk = c.explosion.clone();
        SetCurrentAttackPower(&mut atk, damage as f32);
        crate::global::attack::SetChangeStatusIntoAttackInfoWithEtc(
            &mut atk,
            0,
            AttackActiveStatus {
                status: ActiveStatus::Lightning as i32,
                probability: col(1) as f32 * 0.1,
                level: col(2),
                duration: col(3),
                parameters: vec![col(4)],
            },
        );
        self.history.reset_for_attack();
        self.attack = Some(atk);
        let body = &c.clips[1];
        self.install_motion(body.path.clone(), Some(body.clip.clone()), now)?;
        self.scale_motion(scale)?;
        for i in [2, 3, 4] {
            let mut layer = c.clips[i].start(now, 0.)?;
            if i == 2 {
                layer.clock.set_flip_type(1);
            }
            layer.scale = scale;
            self.attached.push(layer);
        }
        self.bomb_sound("BOMB_06");
        self.outputs.push((
            self.id,
            self.position(),
            self.motion.right,
            Command::Shake(c.shake[1]),
        ));
        Ok(())
    }

    /// 683B00、683430 和 686880 由物件时钟推进；接收席只接受已登记身份的状态与销毁。
    pub(super) fn advance_launcher_bomb(
        &mut self,
        now: i32,
        source: Option<&mut SkillSource<'_>>,
    ) -> Result<()> {
        let controlling = self.native_controls();
        let z = GetZPos(self);
        let def = self.definition.clone();
        let done = self.animation.as_ref().is_some_and(|a| IsEnd(a));
        match (self.launcher_bomb.as_deref_mut(), &def.class) {
            (
                Some(Flight::Main {
                    release,
                    window: [lo, hi],
                    split,
                    emitted,
                    pending,
                    ..
                }),
                Class::CNStinger(c),
            ) => {
                let age = now.wrapping_sub(self.motion.spawn.at);
                if let Some(t) = *split {
                    if !*emitted
                        && self
                            .attached
                            .iter()
                            .any(|s| s.layer == 2 && IsEnd(&s.clock))
                    {
                        *emitted = true;
                        *pending = true;
                        let body = &c.clips[2];
                        self.install_motion(body.path.clone(), Some(body.clip.clone()), now)?;
                        self.bomb_sound("STINGER_SEPARATE");
                    } else if *emitted && controlling && (now.wrapping_sub(t) >= 700 || z <= 0) {
                        self.destroy()?;
                    }
                } else if controlling && (age >= *hi || age >= *lo && *release) {
                    self.request_action(ActionTarget::Custom(1), now)?;
                }
            }
            (Some(Flight::Sub), Class::CNStingerSub(_)) => {
                if controlling && self.received_state == Some(STINGER_FLYING) && z <= 0 {
                    self.request_action(ActionTarget::Custom(1), now)?;
                } else if controlling && self.received_state == Some(STINGER_IMPACT) && done {
                    self.destroy()?;
                }
            }
            (
                Some(Flight::Uranium {
                    ax,
                    damage,
                    scale,
                    phase,
                }),
                Class::CNUraniumBomb(c),
            ) => match *phase {
                UraniumPhase::Falling if z <= 0 => {
                    *ax = 0;
                    *phase = UraniumPhase::Impact;
                    self.motion.position[2] = 0.;
                    self.motion.velocity = [0.; 3];
                    self.z_acceleration = Some(0);
                    let mut layer = c.clips[0].start(now, 0.)?;
                    layer.scale = *scale;
                    layer.clock.detach_on_finish = false;
                    self.attached.push(layer);
                    self.bomb_sound("BOMB_EXPLOSION");
                    self.outputs.push((
                        self.id,
                        self.position(),
                        self.motion.right,
                        Command::Shake(c.shake[0]),
                    ));
                }
                UraniumPhase::Impact if self
                    .attached
                    .iter()
                    .any(|v| v.layer == 1 && IsEnd(&v.clock)) =>
                {
                    *phase = UraniumPhase::Explosion;
                    let (damage, scale) = (*damage, *scale);
                    self.uranium_explosion(
                        now,
                        source.context("missing UraniumBomb source")?,
                        damage,
                        scale,
                    )?;
                }
                UraniumPhase::Explosion if controlling && done => self.destroy()?,
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }
}
impl PassiveObject {
    /// 683060 在普通绘制遍之后记录状态二坐标，6838C5 关闭低档，DC2FE4 乘中、高档的间距率。
    pub fn draw_stinger_footprint(
        &self,
        quality: usize,
        now: i32,
        draw: impl FnMut(usize, &WorldAnimation) -> Result<()>,
    ) -> Result<()> {
        if quality == 0 {
            return Ok(());
        }
        let (Some(Flight::Main { tail, split, .. }), Class::CNStinger(c)) =
            (self.launcher_bomb.as_deref(), &self.definition.class)
        else {
            return Ok(());
        };
        let factor = *[2., 1.5, 1.]
            .get(quality)
            .context("invalid Stinger quality")?;
        tail.borrow_mut().draw(
            split.is_none().then(|| self.position()),
            (22. * factor) as i32,
            now,
            &c.smoke,
            draw,
        )
    }

    /// 683B9B 的母弹状态通知必须先于子弹的创建。
    pub(crate) fn stinger_splitting(&self) -> bool {
        !self.dead
            && matches!(self.definition.class, Class::CNStinger(_))
            && self.received_state == Some(STINGER_IMPACT)
    }
}
