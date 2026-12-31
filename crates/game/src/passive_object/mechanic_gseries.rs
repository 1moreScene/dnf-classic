//! 601470…601A50。G 系实例共享物件时钟、附层、命中表和控制席的创建与动作通知。
use crate::global::attack::SetAttackInfoHitDelayRateDamager;
use crate::global::animation::{AnimationProc, GetDelaySum, IsEnd};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackeDamageAct};
use crate::global::object::{GetYPos, GetZPos};
use super::*;
use crate::interval_timer::IntervalTimer;
use factory::Class;
mod at_mechanic;

/// 66EEF0、670CC0、672200 的管理者及子件状态。两种改装目标由当前形态决定。
pub(crate) const IDLE: u8 = crate::passive_object::state::FIRST_CUSTOM;
pub(crate) const ATTACKING: u8 = 3;
pub(crate) const ASSEMBLING: u8 = 4;
pub(crate) const SWITCHING: u8 = 5;
pub(crate) const TO_CORONA: u8 = 6;
pub(crate) const TO_OTHER: u8 = 7;
pub(crate) const TO_G0: u8 = 8;

/// 科罗纳还区分从G-3捕食者装入的初态，解体与合体编号各后移一位。
pub(crate) const FROM_RAPTOR: u8 = 6;
pub(crate) const CORONA_TO_THUNDER: u8 = 7;
pub(crate) const CORONA_TO_RAPTOR: u8 = 8;
pub(crate) const CORONA_TO_G0: u8 = 9;

/// 子弹仅接受飞行到爆炸的单向转换。
pub(super) const BULLET_FLYING: u8 = crate::passive_object::state::FIRST_CUSTOM;
pub(super) const BULLET_EXPLODE: u8 = 3;

/// 66FFCE 发往旋雷者物件的充电通知，取值属于物件协议。
pub(crate) const CHARGE_EFFECT: u8 = 2;

// 601470…601A50 主件、子弹、旋翼和无人机的 OBJ 号。
pub(crate) const CORONA_MANAGER: u32 = 22247;
pub(crate) const CORONA_BULLET: u32 = 22248;
pub(crate) const THUNDER_MANAGER: u32 = 22249;
pub(crate) const ROTOR: u32 = 22250;
pub(crate) const RAPTOR_MANAGER: u32 = 22251;
pub(crate) const DRONE: u32 = 22252;

/// 4FA3A0 的标识顺序是网络号在高位，序号在低位。
pub(crate) fn packed([net, uid]: Identity) -> i32 {
    (i32::from(net) << 16) | i32::from(uid)
}

pub(super) struct Resources {
    clips: Vec<AttachedClip>,
    extra: Option<AttackInfo>,
    muzzle: Option<EffectClip>,
    transform: Option<EffectClip>,
}

impl Resources {
    /// 六个构造器共用同一个 ETC 表。独立特效没有攻击资料，也不成为新物件。
    pub(super) fn load(
        a: &Archive,
        owner: &str,
        d: &PassiveObjectDocument,
        index: u32,
    ) -> Result<Self> {
        let clips = d
            .motions
            .iter()
            .map(|p| AttachedClip::load(a, owner, p, 0, 1))
            .collect::<Result<Vec<_>>>()?;
        let extra = if let Some(p) = d.attacks.first() {
            Some(
                ResourceCheck::default()
                    .attack(a, &relative(owner, p)?)?
                    .context("missing G-series ATK")?,
            )
        } else {
            None
        };
        let muzzle = (index == CORONA_MANAGER)
            .then(|| EffectClip::load(a, "passiveobject/character/gunner/animation/g1/attack2.ani"))
            .transpose()?;
        let transform = match index {
            CORONA_MANAGER => Some(EffectClip::load(
                a,
                "passiveobject/character/gunner/animation/g1/transformeffect.ani",
            )?),
            ROTOR => Some(EffectClip::load(
                a,
                "passiveobject/character/gunner/animation/g2/transformeffect.ani",
            )?),
            _ => None,
        };
        Ok(Self {
            clips,
            extra,
            muzzle,
            transform,
        })
    }
}

/// +374 读出的类型由对象号唯一决定。攻击加成写为有符号 WORD，可小于零。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Parameters {
    Corona {
        start: u8,
        count: u8,
        interval: [i32; 2],
        age: i32,
    },
    Bullet {
        hit: i32,
        react: bool,
        size: i32,
    },
    Thunder {
        start: u8,
        charge: i32,
        age: i32,
    },
    Rotor {
        parent: i32,
        period: i32,
        radius: i32,
        react: bool,
        charged: bool,
        bonus: [i32; 2],
    },
    Raptor {
        start: u8,
        radius: i32,
        age: i32,
        from: Option<[[i32; 3]; 3]>,
    },
    Drone {
        parent: i32,
        period: i32,
        recovery: i32,
        bonus: i32,
        hp: i32,
        reaction_interval: u8,
    },
}

impl Parameters {
    /// 66E750、66E3A0、66F530、670460、672060、6725E0。初次不追加累计时钟。
    pub(crate) fn read(id: u32, r: &mut dnf_protocol::Reader<'_>) -> Result<Self> {
        let age = |r: &mut dnf_protocol::Reader<'_>| -> Result<i32> {
            Ok(if r.finish().is_ok() {
                0
            } else {
                r.u32()?.try_into()?
            })
        };
        let word = |r: &mut dnf_protocol::Reader<'_>| -> Result<i32> { Ok(i32::from(r.u16()?)) };
        let signed =
            |r: &mut dnf_protocol::Reader<'_>| -> Result<i32> { Ok(i32::from(r.u16()? as i16)) };
        Ok(match id {
            CORONA_MANAGER => Self::Corona {
                start: r.u8()?,
                count: r.u8()?,
                interval: [word(r)?, word(r)?],
                age: age(r)?,
            },
            CORONA_BULLET => Self::Bullet {
                hit: word(r)?,
                react: r.u8()? != 0,
                size: word(r)?,
            },
            THUNDER_MANAGER => Self::Thunder {
                start: r.u8()?,
                charge: word(r)?,
                age: age(r)?,
            },
            ROTOR => Self::Rotor {
                parent: r.u32()? as i32,
                period: word(r)?,
                radius: word(r)?,
                react: r.u8()? != 0,
                charged: r.u8()? != 0,
                bonus: [signed(r)?, signed(r)?],
            },
            RAPTOR_MANAGER => {
                let start = r.u8()?;
                let radius = word(r)?;
                let age = age(r)?;
                let mut from = None;
                if start == SWITCHING {
                    let mut positions = [[0; 3]; 3];
                    for p in positions.iter_mut().flatten() {
                        *p = signed(r)?;
                    }
                    from = Some(positions);
                }
                Self::Raptor {
                    start,
                    radius,
                    age,
                    from,
                }
            }
            DRONE => Self::Drone {
                parent: r.u32()? as i32,
                period: word(r)?,
                recovery: word(r)?,
                bonus: signed(r)?,
                hp: r.u32()?.try_into()?,
                reaction_interval: r.u8()?,
            },
            _ => anyhow::bail!("unknown G-series OBJ"),
        })
    }
}

pub(super) struct Instance {
    pub(super) parameters: Parameters,
    pub(super) changed: i32,
    pub(super) argument: Option<i32>,
    target: Option<Key>,
    aim: Option<[i32; 3]>,
    charged: bool,
    charge_notified: bool,
    broken: Option<i32>,
    start: [i32; 3],
    endpoint: Option<[i32; 3]>,
    timer: Option<IntervalTimer>, // 6704E1 和 6725E0 的周期分别取 G2 S3、G3 S1。
    moving: bool,
    pending_shot: bool,
    g0_end: Option<[i32; 3]>,
}

impl Instance {
    /// 创建时只缓存本次的附加区，不修改同一模板的其它实例。
    pub(super) fn read(id: u32, r: &mut dnf_protocol::Reader<'_>) -> Result<Box<Self>> {
        let parameters = Parameters::read(id, r)?;
        Ok(Box::new(Self {
            parameters,
            changed: 0,
            argument: None,
            target: None,
            aim: None,
            charged: false,
            charge_notified: false,
            broken: None,
            start: [0; 3],
            endpoint: None,
            timer: None,
            moving: false,
            pending_shot: false,
            g0_end: None,
        }))
    }
}

impl ObjectWorld {
    /// 66F0AA 是 05 内的发射调用，先发布主对象的这条命令，再发布同帧的子弹。
    pub(crate) fn publish_g_shot(&mut self, out: &mut Vec<PeerMessage>) {
        let Some(manager) = self.instances.iter_mut().find(|o| o.definition.index == CORONA_MANAGER && !o.dead) else { return };
        let Some(id) = manager.peer_id
        else {
            return;
        };
        let fired = |m: &PeerMessage| {
            m.opcode == SET_STATE
                && SetStatePacket::decode_body(&m.body).is_ok_and(|p| {
                    [p.network_id, p.object_id] == id && p.state == ATTACKING && p.arguments == [0]
                })
        };
        if let Some(i) = self.messages.iter().position(fired) {
            out.push(self.messages.remove(i));
        } else if let Some(i) = manager.messages.iter().position(fired) {
            out.push(manager.messages.remove(i));
        }
    }

    /// 发布前管理者已分配席位和 UID，重新写子件的首 DWORD。不能使用创建前的本地号发给观察席。
    pub(crate) fn bind_g_manager(&mut self, i: usize) -> Result<()> {
        let Some(StationaryCreation::Additional(_, data)) =
            self.instances[i].stationary_creation.as_deref()
        else {
            return Ok(());
        };
        let parent = i32::from_le_bytes(data[..4].try_into()?);
        let manager = match self.instances[i].definition.index {
            ROTOR => THUNDER_MANAGER,
            DRONE => RAPTOR_MANAGER,
            _ => return Ok(()),
        };
        let id = self.instances[..i]
            .iter()
            .find(|o| o.definition.index == manager && packed([1, o.id as u16]) == parent)
            .and_then(|o| o.peer_id)
            .context("unpublished G-series manager")?;
        if let Some(StationaryCreation::Additional(_, data)) =
            self.instances[i].stationary_creation.as_deref_mut()
        {
            data[..4].copy_from_slice(&packed(id).to_le_bytes());
        }
        Ok(())
    }
}

impl PassiveObject {
    /// 66EEF0、670790、672200 用同一个时钟装配主动画和只参与显示的附层。
    fn g_motion(&mut self, slots: &[usize], now: i32) -> Result<()> {
        let def = self.definition.clone();
        let Class::GSeries(res) = &def.class else {
            anyhow::bail!("invalid G-series motion")
        };
        let Some((&i, layers)) = slots.split_first() else {
            return Ok(());
        };
        let clip = res.clips.get(i).context("missing G-series motion")?;
        self.install_motion(clip.path.clone(), Some(clip.clip.clone()), now)?;
        for (order, &n) in layers.iter().enumerate() {
            let mut layer = res
                .clips
                .get(n)
                .context("missing G-series layer")?
                .start(now, 0.)?;
            layer.layer = order as i32 + 1;
            self.attached.push(layer);
        }
        Ok(())
    }

    /// 66F078…66F112、66F1C5…66F1D5 的弹道与枪口图形共用同一个发射点。
    pub(crate) fn g_muzzle_position(&self) -> [i32; 3] {
        let [x, y, z] = self.position();
        [x + if self.motion.right { 30 } else { -30 }, y, z + 7]
    }

    /// 66EE92、66F1AB、670732 经 51F090 独立登记。机体只供排序，图形由场景推进至结束。
    fn g_effect(&mut self, clip: &EffectClip, now: i32, position: [i32; 3]) -> Result<()> {
        let reference = self.network_identity().map(|id| GraphicReference {
            object: GraphicObject::Network(id),
            before: false,
        });
        self.register_independent_effect(clip.referenced(
            now,
            position,
            self.motion.right,
            reference,
        )?);
        Ok(())
    }

    /// 66EDE0、670680 的改装动画在换动作时登记，旧机体注销后仍播完剩余帧。
    fn g_transform_effect(&mut self, now: i32) -> Result<()> {
        let def = self.definition.clone();
        if let Class::GSeries(res) = &def.class
            && let Some(clip) = &res.transform
        {
            self.g_effect(clip, now, self.position())?;
        }
        Ok(())
    }

    /// 66E750…6725E0 安装 +374 参数。子件的 level 是序号，绝不能当作攻击力。
    pub(super) fn begin_g(&mut self, inst: &mut Instance) -> Result<()> {
        let now = self.motion.spawn.at;
        self.vanish_on_collision = false;
        self.attack_enabled = false;
        inst.changed = now;
        inst.start = self.position();
        self.received_state = Some(match inst.parameters {
            Parameters::Corona { start, .. } => {
                self.g_motion(&[3], now)?;
                self.g_transform_effect(now)?;
                start
            }
            Parameters::Thunder { start, .. } | Parameters::Raptor { start, .. } => start,
            Parameters::Bullet { .. } => {
                self.attack_enabled = true;
                BULLET_FLYING
            }
            Parameters::Rotor {
                charged, period, ..
            } => {
                inst.charged = charged;
                inst.timer = Some(IntervalTimer::new(period, -1, false, false));
                self.g_motion(&[0], now)?;
                ASSEMBLING
            }
            Parameters::Drone {
                bonus, hp, period, ..
            } => {
                ensure!(period > 0, "invalid G3 interval");
                let attack = self.attack.as_mut().context("missing G3 ATK")?;
                SetCurrentAttackBonusRate(attack, bonus);
                inst.timer = Some(IntervalTimer::new(period, -1, false, false));
                self.hp = Some(hp);
                self.damage_box_enabled = true;
                self.g_motion(&[(self.level & 1) as usize], now)?;
                inst.moving = true;
                ASSEMBLING
            }
        });
        Ok(())
    }

    /// 66DF20、66DF60 由控制席在落地、受阻或接触时请求相同的 05。
    pub(super) fn g_bullet_contact(&mut self, now: i32) -> Result<()> {
        if self.definition.index == CORONA_BULLET
            && self.received_state == Some(BULLET_FLYING)
            && self.native_controls()
        {
            self.request_action(ActionTarget::Custom(1), now)?;
        }
        Ok(())
    }

    /// 66E210 的飞行与爆炸是同一物件。接收方等待状态与注销消息。
    pub(super) fn advance_g_bullet(&mut self, now: i32, finished: bool) -> Result<()> {
        if self.received_state == Some(BULLET_FLYING) && GetZPos(self) <= 0 {
            self.g_bullet_contact(now)?;
        } else if self.received_state == Some(BULLET_EXPLODE) && finished && self.native_controls() {
            self.destroy()?;
        }
        Ok(())
    }

    /// 66E510 根据当前 Z 更换 ETC ANI 与 ETC ATK，解除 PTL 后才允许第二阶段命中。
    pub(super) fn g_explode(&mut self, state: u8, now: i32) -> Result<()> {
        ensure!(
            self.received_state == Some(BULLET_FLYING) && state == BULLET_EXPLODE,
            "invalid G1 bullet transition"
        );
        let Parameters::Bullet { hit, react, size } = self.g_parameters()? else {
            anyhow::bail!("missing G1 bullet data")
        };
        let Class::GSeries(res) = &self.definition.class else {
            unreachable!()
        };
        let mut attack = res.extra.clone().context("missing G1Exp")?;
        SetCurrentAttackBonusRate(&mut attack, self.level);
        SetAttackInfoHitDelayRateDamager(&mut attack, hit as f32 * 0.01);
        if !react {
            SetCurrentAttackeDamageAct(&mut attack, 0);
        }
        self.particle = None;
        self.pending_impact = false;
        self.awaiting_removal = false;
        self.motion.velocity = [0.; 3];
        self.g_motion(&[usize::from(GetZPos(self) <= 0)], now)?;
        let scale = size as f32 * 0.01;
        self.additional.scale = Some(scale);
        if let Some(clock) = &mut self.animation {
            Arc::make_mut(&mut clock.clip).scale_boxes(scale);
        }
        self.attack = Some(attack);
        self.attack_enabled = true;
        self.received_state = Some(BULLET_EXPLODE);
        self.history.reset_for_attack();
        Ok(())
    }

    /// 三个主对象和两个子件的 05 不走 ACT 自定义状态表。
    pub(crate) fn g_actor(&self) -> bool {
        self.additional.gseries.is_some() && self.definition.index != CORONA_BULLET
    }

    /// 05 的参数个数由各发送点决定。2 的自然复位和旋雷者子件的 3 由主件本地传播。
    pub(crate) fn accepts_g_state(&self, state: u8, args: &[i32]) -> bool {
        match (self.definition.index, state, args) {
            (CORONA_MANAGER, ATTACKING, [0]) => {
                matches!(self.received_state, Some(IDLE | ASSEMBLING..=FROM_RAPTOR)) && !self.g_shot_pending()
            }
            (CORONA_MANAGER, CORONA_TO_THUNDER..=CORONA_TO_G0, []) => matches!(self.received_state, Some(IDLE..=FROM_RAPTOR)),
            (CORONA_BULLET, BULLET_EXPLODE, []) => self.received_state == Some(BULLET_FLYING),
            (THUNDER_MANAGER, ATTACKING, [elapsed]) => {
                *elapsed >= 0 && matches!(self.received_state, Some(IDLE | ASSEMBLING | SWITCHING))
            }
            (THUNDER_MANAGER | RAPTOR_MANAGER, TO_CORONA..=TO_G0, []) => matches!(self.received_state, Some(IDLE..=SWITCHING)),
            (DRONE, IDLE, [] | [0..=359]) => matches!(self.received_state, Some(IDLE..=SWITCHING)),
            (DRONE, ATTACKING, [id]) => {
                matches!(self.received_state, Some(IDLE..=SWITCHING))
                    && self
                        .scene
                        .iter()
                        .any(|entry| entry.alive && entry.network.map(packed) == Some(*id))
            }
            (DRONE, 1, [_, remaining, _, _, _, net, uid]) => {
                self.g_max_hp().is_some_and(|hp| *remaining <= hp)
                    && u16::try_from(*net).is_ok()
                    && u16::try_from(*uid).is_ok()
            }
            _ => false,
        }
    }

    /// +374 与实际消费者之间只保留一份被解析过的参数。
    pub(crate) fn g_parameters(&self) -> Result<Parameters> {
        Ok(self
            .additional
            .gseries
            .as_ref()
            .context("missing G-series data")?
            .parameters)
    }

    /// 向同一控制席的队列提交状态和参数，单机也经过相同的本机接收。
    pub(crate) fn g_command(&mut self, state: u8, arguments: Vec<i32>, now: i32) -> Result<()> {
        ensure!(!self.remote, "remote G-series command");
        self.g_state(state, &arguments, now)?;
        if let Some([network_id, object_id]) = self.peer_id {
            self.messages.push(
                dnf_protocol::peer::ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state,
                    arguments,
                })
                .message()?,
            );
        }
        Ok(())
    }

    /// 66EEF0、66F410、670CC0、672200。出手和改装由控制席同步，待机按本地动作结束恢复。
    pub(crate) fn g_state(&mut self, state: u8, args: &[i32], now: i32) -> Result<()> {
        let id = self.definition.index;
        let pos = self.position();
        let params = self.g_parameters()?;
        let current = self.received_state;
        match (id, state, args) {
            (CORONA_MANAGER, IDLE, []) => self.g_motion(&[0, 1], now)?,
            (CORONA_MANAGER, ATTACKING, [0]) if matches!(current, Some(IDLE | ASSEMBLING..=FROM_RAPTOR)) => {
                self.g_motion(&[2], now)?;
                self.class_sound("G1_SHOT");
                let def = self.definition.clone();
                if let Class::GSeries(res) = &def.class
                    && let Some(clip) = &res.muzzle
                {
                    self.g_effect(clip, now, self.g_muzzle_position())?;
                }
                self.additional.gseries.as_mut().unwrap().pending_shot = true;
            }
            (CORONA_MANAGER, CORONA_TO_THUNDER | CORONA_TO_RAPTOR, []) => {
                self.g_motion(&[4], now)?;
                self.g_transform_effect(now)?;
            }
            (THUNDER_MANAGER, IDLE, []) => self.play_motion_sound(10000, "G2_LOOP"),
            (THUNDER_MANAGER, ATTACKING, [_]) => self.class_sound("THUNDERC_LIGHTNING"),
            (RAPTOR_MANAGER, IDLE, []) => self.play_motion_sound(10000, "G3_LOOP"),
            (THUNDER_MANAGER | RAPTOR_MANAGER, TO_CORONA | TO_OTHER, []) => self.stop_motion_sound(),
            (ROTOR, IDLE, []) => {
                let Parameters::Rotor { bonus, react, .. } = params else {
                    unreachable!()
                };
                let mut atk = self.definition.attack.clone().context("missing G2Body")?;
                SetCurrentAttackBonusRate(&mut atk, bonus[0]);
                if !react {
                    SetCurrentAttackeDamageAct(&mut atk, 0);
                }
                self.attack = Some(atk);
                let s = self.additional.gseries.as_mut().unwrap();
                s.timer.as_mut().unwrap().reset();
                s.charge_notified = false;
                let charged = s.charged;
                self.attack_enabled = charged;
                self.g_motion(if charged { &[2, 3] } else { &[0, 1] }, now)?;
            }
            (ROTOR, ATTACKING, []) => {
                let Parameters::Rotor { bonus, .. } = params else {
                    unreachable!()
                };
                let Class::GSeries(def) = &self.definition.class else {
                    unreachable!()
                };
                let mut attack = def.extra.clone().context("missing G2Spark")?;
                SetCurrentAttackBonusRate(&mut attack, bonus[1]);
                self.attack = Some(attack);
                self.additional.gseries.as_mut().unwrap().charged = false;
                self.g_motion(&[4, 5, 9, 8], now)?;
            }
            (ROTOR, ASSEMBLING | TO_CORONA, []) => {
                self.attack_enabled = false;
                self.g_motion(&[0], now)?;
            }
            (ROTOR, SWITCHING | TO_OTHER, []) => {
                self.attack_enabled = false;
                self.g_motion(&[if state == SWITCHING { 6 } else { 7 }], now)?;
                self.g_transform_effect(now)?;
            }
            (DRONE, IDLE, [] | [0..=359]) | (DRONE, ATTACKING, [_]) | (DRONE, TO_CORONA | TO_OTHER, []) => {
                self.attack_enabled = false;
                self.native_hits.clear();
                self.g_motion(&[(self.level & 1) as usize], now)?;
                self.additional.gseries.as_mut().unwrap().moving = true;
                self.class_sound("G3_MOVE");
            }
            (CORONA_MANAGER, CORONA_TO_G0, []) | (THUNDER_MANAGER..=DRONE, TO_G0, []) => self.g0_motion(now)?,
            _ => anyhow::bail!("invalid G-series state"),
        }
        self.received_state = Some(state);
        if id == DRONE {
            // 672200 召回、重选、改装都会撤销之前受体的直击资格。
            self.notified_contacts = None;
        }
        self.history.reset_for_attack();
        let s = self.additional.gseries.as_mut().unwrap();
        s.argument = args.first().copied();
        s.target = None;
        s.aim = None;
        s.changed = now;
        s.start = pos;
        s.endpoint = None;
        Ok(())
    }

    /// 944F0D 组队收发只消费与当前出手对应的那一发。
    pub(crate) fn g_shot_pending(&self) -> bool {
        self.additional
            .gseries
            .as_ref()
            .is_some_and(|s| s.pending_shot)
    }

    /// 发射成功才消费资格，非法的运动块不能吞掉正确的一发。
    pub(crate) fn g_shot_delivered(&mut self) {
        if let Some(s) = &mut self.additional.gseries {
            s.pending_shot = false;
        }
    }

    /// 主体的状态、状态参数和进入时间供同一所有者的子件读取。
    pub(crate) fn g_phase(&self) -> (u8, Option<i32>, i32) {
        let s = self.additional.gseries.as_ref().unwrap();
        (self.received_state.unwrap(), s.argument, s.changed)
    }

    /// 66F7C0 只允许已经充能且在待机的旋雷者放电。
    pub(crate) fn g_charged(&self) -> bool {
        self.received_state == Some(IDLE)
            && self.additional.gseries.as_ref().is_some_and(|s| s.charged)
    }

    /// 66FFCE 先发通知，66F8B0 再检查是否已满。预充子件也会收到一次，不应再次播放充电效果。
    pub(crate) fn receive_g_charge(&mut self, now: i32) -> Result<bool> {
        if self.received_state != Some(IDLE) || !self.remote {
            return Ok(false);
        }
        let Some(s) = self.additional.gseries.as_mut() else { return Ok(false) };
        if s.charge_notified {
            return Ok(false);
        }
        s.charge_notified = true;
        self.g_charge(now)?;
        Ok(true)
    }

    /// 66FFCE 经 5C37C0 对第 count-1 台发送 1A。首次预充不发，已充满时 66F8B0 直接返回。
    pub(crate) fn g_charge(&mut self, now: i32) -> Result<()> {
        if !self.remote
            && let Some(identity) = self.network_identity()
        {
            self.messages.push(
                dnf_protocol::peer::SkillEffectPacket {
                    identity,
                    skill: CHARGE_EFFECT,
                    data: [],
                }
                .message(),
            );
        }
        if self.g_charged() {
            return Ok(());
        }
        let s = self.additional.gseries.as_mut().unwrap();
        s.charged = true;
        s.timer.as_mut().unwrap().reset();
        self.attack_enabled = true;
        self.class_sound("G2_CHARGE");
        self.g_motion(&[2, 3, 9], now)
    }

    /// 670352 仅对处于 2 且已充电的旋雷者重置命中记录。
    pub(crate) fn g_rotor(&mut self, now: i32) {
        if self.g_charged()
            && self
                .additional
                .gseries
                .as_mut()
                .unwrap()
                .timer
                .as_mut()
                .unwrap()
                .isOnEvent(now)
        {
            self.history.reset_for_attack();
        }
    }

    /// 组装、解体和放电均等待实际主体动画结束。
    pub(crate) fn g_finished(&self) -> bool {
        self.animation.as_ref().is_some_and(|a| IsEnd(a))
    }

    /// 671C30 的位置在动作更新前写入，使用与普通物件相同的世界坐标和方向。
    pub(crate) fn g_follow(&mut self, pos: [i32; 3], right: bool, now: i32, travel: i32) {
        let inst = self.additional.gseries.as_ref().unwrap();
        let elapsed = now.wrapping_sub(inst.changed);
        self.motion.position = std::array::from_fn(|i| {
            if travel <= 0 || elapsed >= travel {
                pos[i] as f32
            } else {
                let (a, b) = (inst.start[i] as f32, pos[i] as f32);
                let x = if matches!(self.received_state, Some(ASSEMBLING..=TO_G0)) {
                    crate::random::interpolate_curve(a, b, elapsed.max(0), travel, false)
                } else {
                    crate::random::interpolate_range(a, b, elapsed.max(0), travel)
                };
                crate::numeric::truncate_i32(x) as f32
            }
        });
        // 671D1E 对移动中的捕食者比较起终点 X，671EE7 绕行阶段固定朝右。
        self.motion.right = if self.definition.index == DRONE {
            (elapsed >= travel && !matches!(self.received_state, Some(TO_CORONA..=TO_G0)))
                || inst.start[0] < pos[0]
        } else {
            right
        };
    }

    /// 670AA6、670BA5、672424、672491 在进入状态时只取一次变形终点，后续帧不能重新跟随角色。
    pub(crate) fn g_transform(&mut self, to: [i32; 3], now: i32, travel: i32) {
        let s = self.additional.gseries.as_mut().unwrap();
        let dest = *s.endpoint.get_or_insert(to);
        let right = dest[0] >= s.start[0];
        self.g_follow(dest, right, now, travel);
    }

    /// 671440 在移动段结束前阻止二次指令，原状态 2、3 共用相同的 SD 时长。
    pub(crate) fn g_in_transit(&self) -> bool {
        self.additional.gseries.as_ref().is_some_and(|s| s.moving)
    }

    /// 6725E0 根据 L1 为每个捕食者独立装配耐久。
    pub(super) fn g_max_hp(&self) -> Option<i32> {
        if let Parameters::Drone { hp, .. } = self.additional.gseries.as_ref()?.parameters {
            Some(hp)
        } else {
            None
        }
    }

    /// 05 指向哪个目标，随后 13 就只能由该受体消费。
    pub(super) fn g_accepts(&self, key: Key) -> bool {
        self.definition.index != DRONE
            || self
                .additional
                .gseries
                .as_ref()
                .is_some_and(|s| s.target == Some(key) && s.broken.is_none())
    }

    /// 6712C0…67134B 把 Broken 作为 ETC 6 附层，保留本体绕行帧。672E09 在追踪时另选声组。
    fn g_damage_overlay(&mut self, now: i32, broken: bool, tracking: bool) -> Result<()> {
        let Class::GSeries(res) = &self.definition.class else {
            unreachable!()
        };
        let overlay = &res.clips[6];
        if broken {
            if !self.attached.iter().any(|layer| overlay.owns(&layer.clock)) {
                self.attached.push(overlay.start(now, 0.)?);
            }
        } else {
            self.attached.retain(|layer| !overlay.owns(&layer.clock));
        }
        let group = if tracking {
            Some(if broken { 10001 } else { 10000 })
        } else {
            None
        };
        if self.motion_sound_group.map(|(id, _)| id) != group {
            if let Some(id) = group {
                self.play_motion_sound(
                    id,
                    if broken {
                        "G3_DAMAGE_LOOP"
                    } else {
                        "G3_SHOT_LOOP"
                    },
                );
            } else {
                self.stop_motion_sound();
            }
        }
        Ok(())
    }

    /// 672D60…672D78。收件时按同一台捕食者对当前受体已经交付的轮次决定硬直，
    /// 不让本机显示用的随机起始偏移改变同一批 13h 的反应。
    pub(super) fn received_drone_reaction(&mut self, count: usize) {
        if let Some(Parameters::Drone { reaction_interval, .. }) =
            self.additional.gseries.as_ref().map(|s| s.parameters)
            && reaction_interval != 0
            && let Some(attack) = &mut self.attack
        {
            SetCurrentAttackeDamageAct(
                attack,
                i32::from(count.is_multiple_of(usize::from(reaction_interval))),
            );
        }
    }

    /// 672BE1…672DE2。损坏时保留实例，修复后重新进入绕行。到达受体才提交直接命中。
    pub(crate) fn g_drone(
        &mut self,
        now: i32,
        travel: i32,
        [angle, period]: [i32; 2],
        target: Option<(Key, [i32; 3])>,
        attack_end: Option<i32>,
        random: impl FnOnce() -> u32,
    ) -> Result<()> {
        let Parameters::Drone {
            recovery,
            hp,
            reaction_interval,
            period: interval,
            ..
        } = self.g_parameters()?
        else {
            unreachable!()
        };
        let s = self.additional.gseries.as_mut().unwrap();
        let previous = s.broken.is_some();
        if let Some(at) = s.broken {
            if now.wrapping_sub(at) >= recovery {
                s.broken = None;
                self.hp = Some(hp);
                self.damage_box_enabled = true;
            }
        } else if self.hp.is_some_and(|v| v <= 0) {
            s.broken = Some(now);
            self.damage_box_enabled = false;
            self.attack_enabled = false;
            self.native_hits.clear();
            self.notified_contacts = None;
        }
        let broken = s.broken.is_some();
        if now.wrapping_sub(s.changed) < travel {
            if previous || broken {
                self.g_damage_overlay(now, broken, false)?;
            }
            return Ok(());
        }
        let arrived = s.moving;
        let enabled = target.is_some() && attack_end.is_some() && !broken;
        if enabled && !self.attack_enabled {
            // 671250 每次重新开始攻击时都按当前时钟和随机偏移重启，包括耐久恢复。
            let delay = (random() % 200) as i32;
            s.timer.as_mut().unwrap().resetInstant(now.wrapping_add(delay));
        }
        if arrived {
            s.moving = false;
            if matches!(self.received_state, Some(ASSEMBLING | SWITCHING)) {
                self.received_state = Some(IDLE);
            }
            self.g_motion(&[2], now)?;
        }
        if enabled
            && !self.attack_enabled
            && let Class::GSeries(def) = &self.definition.class
        {
            // 671480 先按投影位置绘制光束和目标层，再调用 4A8550 绘制本体。
            self.attached
                .retain(|layer| !def.clips[3..=5].iter().any(|clip| clip.owns(&layer.clock)));
            for i in [3, 5, 4] {
                let mut layer = def.clips[i].start(now, 0.)?;
                layer.clock.detach_on_finish = false;
                layer.layer = -1;
                self.attached.push(layer);
            }
        }
        if arrived || broken || previous != broken {
            self.g_damage_overlay(now, broken, target.is_some())?;
        }
        // B2FA40 非立即触发。总时长来自管理者，S1 来自该机体的 +374。
        // 不用观察席随机偏移或本地到达时间缩短发射席仍可交付的次数。
        if !enabled {
            self.notified_contacts = None;
        } else if !self.attack_enabled && let Some(end) = attack_end {
            self.begin_contact_series((end.max(0) / interval) as usize);
        }
        // 671E26 已在 ETC 2 时跳过定位。进入 Round 只定位一次，后续由公共 ANI 时钟推进。
        if arrived
            && let Some(clock) = &mut self.animation
            && period > 0
        {
            let speed = clock.clip.duration_ms() as f32 * 100. / period as f32;
            if speed > 0. && clock.speed_percent != speed {
                // install_motion 已启动实例，按 671E88 的 ADE170 更改速度。
                clock.setSpeedRate(speed, now)?;
            }
            clock.seek_elapsed(GetDelaySum(clock).wrapping_mul(angle) / 360, now)?;
            // Round 帧没有事件。立即定位受击框并避免后续重复分配过渡帧列表。
            AnimationProc(clock, now)?;
        }
        let s = self.additional.gseries.as_mut().unwrap();
        s.target = target.map(|(key, _)| key);
        s.aim = target.map(|(_, p)| p);
        self.attack_enabled = enabled;
        let timer = s.timer.as_mut().unwrap();
        if self.attack_enabled
            && timer.isOnEvent(now)
            && let Some((key, pos)) = target
        {
            // 672D60…672D78 的 S5 是反应周期，零保留原 G3.atk，非零按 +10 触发计数取余。
            if reaction_interval != 0
                && let Some(attack) = &mut self.attack
            {
                SetCurrentAttackeDamageAct(
                    attack,
                    i32::from(timer.count() % i32::from(reaction_interval) == 0),
                );
            }
            // 672BE1 每一轮攻击均有自己的命中历史，接收席只等 13，不重新排队。
            self.history.reset_for_attack();
            if !self.remote && self.native_hits.is_empty() {
                self.native_hits.push(NativeHit {
                    target: key,
                    contact: crate::collision::CollisionBox {
                        origin: pos.map(|v| v as f32),
                        size: [0.; 3],
                    },
                    flags: [1, 1],
                });
            }
        }
        Ok(())
    }

    /// 6714DE…6716CB 匹配实例所用的 ETC 动画，返回本次绘制的目标与是否为光束。
    /// 出手标记关闭后不再绘制命中层，后侧的机体只绘制光束。
    pub fn g3_layer(&self, clock: &CNRDAnimation) -> Option<([i32; 3], bool, bool)> {
        if self.definition.index != DRONE {
            return None;
        }
        let Class::GSeries(res) = &self.definition.class else {
            return None;
        };
        let beam = res.clips[3].owns(clock);
        if !beam && !res.clips[4].owns(clock) && !res.clips[5].owns(clock) {
            return None;
        }
        let aim = self.additional.gseries.as_ref()?.aim?;
        Some((
            aim,
            beam,
            self.attack_enabled && (beam || GetYPos(self) >= aim[1]),
        ))
    }
}
