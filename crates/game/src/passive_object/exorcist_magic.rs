//! 615AD9、615F67、616015、61604F。定点物件使用各自的附加区和动作表。
//! 4FA3A0、94500B 共用创建入口；05 与 1A 只在创建后的该物件上生效。

const MAGIC_START: u8 = crate::passive_object::state::FIRST_CUSTOM;
const MAGIC_ACTIVE: u8 = 3;
const BIRDS_FINISH: u8 = 4;
const BIRDS_LEAVE: u8 = 5;

use crate::character::active_status::ActiveStatus;
use crate::jobs::constants::{job, priest as skill_id};
use crate::global::animation::{GetAnimationFrameIndex, GetDelaySum, GetFrameStartTime, IsEnd};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackPower, setAttackInfoType};
use crate::global::effects::flashScreen;
use crate::global::motion::{GetOppositeDirection, GetUniformVelocity};
use crate::global::object::{GetCastSpeed, GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{
    GetAttackBonusRate, GetIntData, GetLevelData, GetPower, GetSkill, GetSkillLevel,
};
use super::equipment_creation::EquipmentCreation;
use super::*;
use crate::{
    attack::AttackActiveStatus,
    character::action_effects::FlashScreen,
    character::{player_skill_environment::PlayerSkillEnvironment, runtime::CharacterRuntime},
    interval_timer::IntervalTimer,
    jobs::player::PlayerEffects,
    numeric::truncate_i32,
    particle_scene::{GraphicSource, MotionEmitter},
    random::interpolate_range,
};
use dnf_protocol::peer::{
    ObjectDirection, SkillEffectPacket, StationaryObjectPacket, passive_network,
};

mod bird;
mod dragon;
mod paths;
pub(crate) use dragon::Dragons;

pub(crate) const NIRVANA: u16 = 24009;
pub(crate) const DRAGON: u16 = 24030;
pub(crate) const DARKNESS: u16 = 24033;
pub(crate) const SHIKIGAMI: u16 = 24034;

struct Delivery {
    local_view: bool,
    shake: Option<[i32; 2]>,
    packet: StationaryObjectPacket<0>,
    bytes: Vec<u8>,
}

struct Resources {
    def: Arc<ObjectDefinition>,
    clips: Vec<AttachedClip>,
    bird: Vec<EffectClip>,
    dragons: Vec<EffectClip>,
    explosion: Option<AttackInfo>,
    particle: Vec<Arc<GraphicSource>>,
}

pub(crate) struct MagicObjects {
    sources: BTreeMap<u16, Arc<Resources>>,
    sd: dnf_pvf::sd::Document,
    expected: Option<(i32, Option<bool>)>,
    darkness: Option<Box<EquipmentCreation<StationaryObjectPacket<0>>>>,
    released: Vec<super::equipment_creation::Released<StationaryObjectPacket<0>>>,
    nirvana: Option<u32>,
    birds: Option<u32>,
    flashes: BTreeMap<u32, FlashScreen>,
}

impl MagicObjects {
    /// 615AD9 等的物件类别按 LST 解析，不改变 OBJ 内部 ETC 下标。
    pub(crate) fn load(a: &Archive) -> Result<Self> {
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/priest.sd")?)?;
        let mut sources = BTreeMap::new();
        for index in [NIRVANA, DRAGON, DARKNESS, SHIKIGAMI] {
            let def = Arc::new(ObjectDefinition::load(a, index.into())?);
            let clips = def
                .document
                .motions
                .iter()
                .map(|path| AttachedClip::load(a, &def.owner, path, 0, 0))
                .collect::<Result<_>>()?;
            let explosion = if index == SHIKIGAMI {
                def.additional_attack(a, 0)?
            } else {
                None
            };
            let particle = match index {
                DRAGON => vec![crate::global::particle::CreateParticleCreater(
                    a,
                    &relative(&def.owner, "Particle/BlueDragonTotemStone.ptl")?,
                )?],
                SHIKIGAMI => {
                    let feather = |name: &str| -> Result<Arc<GraphicSource>> {
                        let image =
                            |i| relative(&def.owner, &format!("Animation/Shikigami/{name}{i}.ani"));
                        let pairs = (0..4)
                            .map(|i| Ok((image(i + 1)?, image(i + 3)?)))
                            .collect::<Result<Vec<_>>>()?;
                        GraphicSource::paired_animations(
                            a,
                            &relative(&def.owner, &format!("Particle/Shikigami{name}.ptl"))?,
                            &pairs,
                            1,
                        )
                    };
                    vec![
                        feather("Feather")?,
                        crate::global::particle::CreateParticleCreater(
                            a,
                            &relative(&def.owner, "Particle/ShikigamiExpPiece.ptl")?,
                        )?,
                        feather("ExpFeather")?,
                        feather("FinalExpFeather")?,
                    ]
                }
                _ => vec![],
            };
            sources.insert(
                index,
                Arc::new(Resources {
                    def,
                    clips,
                    explosion,
                    particle,
                    dragons: if index == DRAGON {
                        dragon::load(a)?
                    } else {
                        vec![]
                    },
                    bird: if index == SHIKIGAMI {
                        bird::load(a)?
                    } else {
                        vec![]
                    },
                }),
            );
        }
        Ok(Self {
            sources,
            sd,
            expected: None,
            darkness: None,
            released: Vec::new(),
            nirvana: None,
            birds: None,
            flashes: BTreeMap::new(),
        })
    }

    /// 766022、76AA36、767A9A、778428。字节序由 4F2E70、5E0940、5C42C0 分别决定。
    fn delivery(
        &self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        skill: i32,
        physical: Option<bool>,
    ) -> Result<Delivery> {
        let s = GetSkill(&r.skills, skill)
            .filter(|s| s.level > 0)
            .context("missing priest magic skill")?;
        let m = &mut env.modifier;
        let facing = GetDirection(&r.resources);
        let right = facing == MovementDirection::Right;
        let dir = if right { 1 } else { -1 };
        let mut pos = r.position();
        let mut bytes = Vec::new();
        let word = |v: i32| (v as u16).to_le_bytes();
        let (index, parameter, direction) = match skill {
            skill_id::NIRVANA_KILL => {
                bytes.extend(word(GetIntData(s, 1, Some(m))));
                bytes.push(GetIntData(s, 3, Some(m)) as u8);
                bytes.extend((GetLevelData(s, 1, s.level, Some(m)) as f32 * 0.1).to_le_bytes());
                bytes.extend((GetLevelData(s, 2, s.level, Some(m)) as f32).to_le_bytes());
                bytes.extend(GetLevelData(s, 3, s.level, Some(m)).to_le_bytes());
                for col in [4, 5] {
                    bytes.extend(word(GetLevelData(s, col, s.level, Some(m))));
                }
                pos[0] += dir * self.sd.int("en x offset")?;
                pos[2] += self.sd.int("en z offset")?;
                (
                    NIRVANA,
                    GetAttackBonusRate(s, 0, Some(m)).wrapping_sub(100),
                    ObjectDirection::Neutral,
                )
            }
            skill_id::BLUE => {
                bytes.push(physical.context("missing BlueDragon branch")? as u8);
                for v in pos {
                    bytes.extend(word(v));
                }
                let [x, y] = r.resources.input_directions;
                let col = if x == facing {
                    3
                } else if x == GetOppositeDirection(facing) {
                    2
                } else {
                    1
                };
                pos[0] += dir * GetIntData(s, col, Some(m));
                let dy = GetIntData(s, 4, Some(m));
                pos[1] += match y {
                    MovementDirection::Up => -dy,
                    MovementDirection::Down => dy,
                    _ => 0,
                };
                pos[2] = 0;
                (DRAGON, GetPower(s, 1, Some(m)), right.into())
            }
            skill_id::CUT => {
                pos[0] += dir * 195;
                pos[2] += 60;
                (
                    DARKNESS,
                    GetAttackBonusRate(s, 2, Some(m)).wrapping_sub(100),
                    right.into(),
                )
            }
            skill_id::BIRDS => {
                for col in 1..=4 {
                    bytes.extend(word(GetIntData(s, col, Some(m))));
                }
                bytes.extend(GetPower(s, 1, Some(m)).to_le_bytes());
                bytes.extend(word(GetCastSpeed(&r.resources.attributes)));
                pos[0] += dir * self.sd.int("skgm x offset")?;
                pos[1] -= 1;
                pos[2] = 0;
                (SHIKIGAMI, GetPower(s, 0, Some(m)), ObjectDirection::Neutral)
            }
            _ => anyhow::bail!("unknown priest magic object skill"),
        };
        Ok(Delivery {
            local_view: IsMyControlObject(r) && env.modifier.ai.is_none(),
            shake: if matches!(skill, skill_id::BLUE | skill_id::BIRDS) && IsMyControlObject(r) && env.modifier.ai.is_none()
            {
                s.shake_screen(-1)
            } else {
                None
            },
            packet: StationaryObjectPacket {
                index,
                parameter,
                direction,
                position: pos.map(|v| v as i16),
                owner: r.network_identity,
                identity: [u16::MAX; 2],
                data: [],
            },
            bytes,
        })
    }

    /// 同一组角色 05 和创建 15 可能先于观察端下一次推进。进入对应出手状态时登记一次。
    pub(crate) fn expect(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        skill: i32,
        physical: Option<bool>,
    ) -> Result<()> {
        if !IsMyControlObject(r) {
            ensure!(
                env.job == job::PRIEST && r.skills.skills.get(&skill).is_some_and(|s| s.level > 0),
                "unlearned priest magic skill"
            );
            // 767A64 满蓄松手到附层结束仍可换装，记录本次出手时已在场的第一组 L2。
            self.darkness = if skill == skill_id::CUT {
                Some(Box::new(EquipmentCreation::new((
                    self.delivery(r, env, skill, physical)?.packet,
                    (),
                ))))
            } else {
                None
            };
            self.expected = Some((skill, physical));
        }
        Ok(())
    }

    /// 4FA3A0 控制角色在实际出手帧创建物件，观察者只消费 15。
    pub(crate) fn cast(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        skill: i32,
        physical: Option<bool>,
    ) -> Result<()> {
        if !IsMyControlObject(r) {
            if skill == skill_id::CUT && self.darkness.is_some() && GetSkillLevel(&r.skills, skill) > 0 {
                let d = self.delivery(r, env, skill, physical)?;
                if let Some(expect) = &mut self.darkness {
                    expect.remember((d.packet, ()));
                }
            }
            return Ok(());
        }
        let d = self.delivery(r, env, skill, physical)?;
        if w.permits_creation(
            r.network_identity.map(Key::Character),
            d.packet.index.into(),
        ) {
            self.create(
                w,
                d,
                r.resources.now_ms,
                true,
                GetDirection(&r.resources) == MovementDirection::Right,
            )?;
        }
        Ok(())
    }

    /// 94500B 区分技能参数与控制侧坐标，身份、网络域、有效技能和宽度必须同时匹配。
    pub(crate) fn receive(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
        body: &[u8],
        seat: u8,
        now: i32,
    ) -> Result<bool> {
        if IsMyControlObject(r) || r.hp.dead {
            return Ok(false);
        }
        let Some((skill, physical)) = self.expected else {
            return Ok(false);
        };
        let Ok((p, data)) = StationaryObjectPacket::<0>::decode_stationary_data(body) else {
            return Ok(false);
        };
        if GetSkillLevel(&r.skills, skill) <= 0 {
            return Ok(false);
        }
        let d = self.delivery(r, env, skill, physical)?;
        if skill == skill_id::CUT {
            let Some(expect) = &mut self.darkness else {
                return Ok(false);
            };
            // 767AF7 的 24033 是无附加区的定点物件。仅 L2 可能因为频道穿戴晚到而需要重验。
            if p.index != DARKNESS
                || !data.is_empty()
                || !expect.authorized(r, w, &p, seat)
                || self
                    .released
                    .iter()
                    .any(|s| s.packet.identity == p.identity)
            {
                return Ok(false);
            }
            if expect.resolve(&p, &(d.packet.clone(), ())).is_none() {
                if p.direction == d.packet.direction {
                    expect.wait(p, seat, now);
                }
                return Ok(false);
            }
        } else if p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.owner.is_none()
            || p.owner != r.network_identity
            || w.instances.iter().any(|o| o.peer_id == Some(p.identity))
            || !p.matches_creation(&d.packet)
            || data.len() != d.bytes.len()
            || if p.index == DRAGON {
                data.first() != d.bytes.first()
            } else {
                data != d.bytes
            }
        {
            return Ok(false);
        }
        self.accept_packet(r, w, p, data, now)?;
        Ok(true)
    }

    /// 定点剑气在 767AF7 已创建，767B4A 回到站立后仍须占用该 15h 的身份直到确认或注销。
    pub(crate) fn pending_darkness(&self) -> impl Iterator<Item = (u16, [u16; 2])> + '_ {
        self.darkness
            .as_ref()
            .and_then(|s| s.pending_identity())
            .into_iter()
            .chain(self.released.iter().map(|s| s.packet.identity))
            .map(|id| (DARKNESS, id))
    }

    /// 17h 或编号冲突只撤销对应实例。
    pub(crate) fn cancel_pending_darkness(&mut self, id: [u16; 2]) -> bool {
        if self.darkness.as_ref().and_then(|s| s.pending_identity()) == Some(id) {
            self.clear_expected();
            return true;
        }
        let before = self.released.len();
        self.released.retain(|s| s.packet.identity != id);
        self.released.len() != before
    }

    /// 已收到的 24033 交给物件生命周期，取消动作和未发射的出手不得继续收包。
    pub(crate) fn finish_action(&mut self, next: crate::character::state::CharacterState) {
        use crate::character::state::CharacterState;
        if next == CharacterState::Standing
            && let Some(shot) = self.darkness.take()
            && let Some(p) = shot.release()
        {
            self.released.push(p);
        }
        if next == CharacterState::Dead {
            self.released.clear();
        }
        self.clear_expected();
    }

    /// 767AAD、767AE7 使用当级 L2。穿戴确认后再次核对，不能用原先松键时的等级替代此次运算。
    pub(crate) fn confirm_darkness(
        &mut self,
        r: &CharacterRuntime,
        env: &mut PlayerSkillEnvironment,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        for mut s in std::mem::take(&mut self.released) {
            if !s.valid(r, w) || GetSkillLevel(&r.skills, crate::jobs::priest::exorcist_magic::CUT) <= 0 {
                continue;
            }
            let mut d = self.delivery(r, env, skill_id::CUT, None)?;
            // 收包时已按原释放方向校验，频道回执时施法者可能已转身。
            d.packet.direction = s.packet.direction;
            if s.packet.matches_creation(&d.packet) {
                let right = s.packet.direction == ObjectDirection::Right;
                d.packet = s.packet;
                self.create(w, d, s.at, false, right)?;
            } else if s.retry(d.packet) {
                self.released.push(s);
            }
        }
        let Some(shot) = &self.darkness else {
            return Ok(());
        };
        if !shot.belongs_to(r)
            || self.expected != Some((skill_id::CUT, None))
            || GetSkillLevel(&r.skills, crate::jobs::priest::exorcist_magic::CUT) <= 0
            || GetState(&r.action).job::<crate::jobs::priest::PriestState>()
                != Some(crate::jobs::priest::PriestState::CuttingDarkness)
        {
            self.clear_expected();
            return Ok(());
        }
        let current = self.delivery(r, env, skill_id::CUT, None)?.packet;
        if let Some((p, (), now)) = self
            .darkness
            .as_mut()
            .and_then(|shot| shot.confirm(r, w, (current, ())))
        {
            self.accept_packet(r, w, p, &[], now)?;
        }
        Ok(())
    }

    /// 94500B 只提交一次。直接收包和迟到的装备重验走同一个物件工厂，沿用控制席的方向和落点。
    fn accept_packet(
        &mut self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        data: &[u8],
        now: i32,
    ) -> Result<()> {
        self.create(
            w,
            Delivery {
                packet: p,
                local_view: false,
                shake: None,
                bytes: data.to_vec(),
            },
            now,
            false,
            GetDirection(&r.resources) == MovementDirection::Right,
        )?;
        self.clear_expected();
        Ok(())
    }

    /// 6A7FF0、6A6180、6AF850 先解析完整参数，登记后用相同的状态二入口安装攻击和层。
    fn create(
        &mut self,
        w: &mut ObjectWorld,
        d: Delivery,
        now: i32,
        control: bool,
        right: bool,
    ) -> Result<()> {
        let index = d.packet.index;
        let res = self.sources[&index].clone();
        let instance = MagicInstance::read(res.clone(), &d)?;
        let publish = control && d.packet.owner.is_some();
        let id = crate::global::projectile::SendCreatePassiveObjectPacket(
            w,             res.def.clone(),
            d.packet,
            d.bytes,
            now,
            control,
            |o, _| {
                if publish {
                    o.action_requests = Some(Vec::new());
                }
                if matches!(index, NIRVANA | SHIKIGAMI) {
                    o.motion.right = right;
                }
                o.additional.priest_magic = Some(Box::new(instance));
                o.priest_magic_state(MAGIC_START, now)
            },
        )?;
        if index == NIRVANA {
            self.nirvana = Some(id);
        }
        if index == SHIKIGAMI {
            self.birds = Some(id);
        }
        Ok(())
    }

    /// 6A7BE8、6B0B72 只让创建者提供按键快照，间隔和转向时限由物件维护。
    pub(crate) fn input(
        &mut self,
        w: &mut ObjectWorld,
        held: bool,
        rate: u8,
        y: MovementDirection,
    ) {
        if self.nirvana.is_none() && self.birds.is_none() {
            return;
        }
        for id in [&mut self.nirvana, &mut self.birds] {
            let Some(n) = *id else { continue };
            let Some(o) = w.instances.iter_mut().find(|o| o.id == n && !o.dead) else {
                *id = None;
                continue;
            };
            if o.remote {
                continue;
            }
            let Some(magic) = o.additional.priest_magic.as_mut() else {
                *id = None;
                continue;
            };
            match &mut magic.mode {
                Mode::Charm { released, .. } => *released |= !held,
                Mode::Birds(b) => {
                    b.input = [rate, y as u8];
                }
                _ => {}
            }
        }
    }

    /// 76688F 按人物动作的实际帧推进，不在观察席读取输入。
    pub(crate) fn fly(
        &self,
        flight: &mut Dragons,
        w: &mut ObjectWorld,
        r: &mut CharacterRuntime,
        frame: i32,
    ) -> Result<()> {
        flight.cast(w, &self.sources[&DRAGON].dragons, r, frame)
    }

    /// 76AD9E 仅在式神仍处于准备或连击阶段保持角色动作。
    pub(crate) fn channeling(&self, w: &ObjectWorld) -> bool {
        self.birds.is_some_and(|id| {
            w.instances
                .iter()
                .any(|o| o.id == id && !o.dead && matches!(o.received_state, Some(MAGIC_START | MAGIC_ACTIVE)))
        })
    }

    /// 6AF510 角色被打断会让已创建的式神转入终结分支。
    pub(crate) fn end_channel(&mut self, w: &mut ObjectWorld) {
        let Some(id) = self.birds.take() else { return };
        if let Some(o) = w.instances.iter_mut().find(|o| o.id == id)
            && let Some(m) = o.additional.priest_magic.as_mut()
            && let Mode::Birds(b) = &mut m.mode
        {
            b.channel = false;
        }
    }

    /// 离开角色动作后不再接受本次创建的补包。已创建的物件仍自行结束。
    pub(crate) fn clear_expected(&mut self) {
        self.expected = None;
        self.darkness = None;
    }

    /// 6AF3B4、6AF3D2。物件从场景注销时，对原 8D8 指向的闪屏跳到最后一段。
    pub(crate) fn feedback(&mut self, w: &mut ObjectWorld, fx: &mut PlayerEffects, now: i32) {
        self.flashes.retain(|id, flash| {
            if crate::global::object::IsExistObject(w, *id) {
                return true;
            }
            fx.finish_screen_flash(*flash, Some(now));
            false
        });
        for o in &mut w.instances {
            if o.dead {
                continue;
            }
            if let Some(m) = o.additional.priest_magic.as_mut()
                && let Mode::Birds(b) = &mut m.mode
                && let Some(current) = b.flash.take()
            {
                if let Some(old) = self.flashes.insert(o.id, current) {
                    fx.finish_screen_flash(old, Some(now));
                }
                flashScreen(fx, false, current);
            }
        }
    }

    /// 跨房清空短命对象的本地编号和未消费的 15。
    pub(crate) fn reset(&mut self) {
        self.clear_expected();
        self.released.clear();
        self.nirvana = None;
        self.birds = None;
        self.flashes.clear();
    }
}

pub(super) struct MagicInstance {
    res: Arc<Resources>,
    mode: Mode,
    phase_at: i32,
    emitted: u8,
    damage: i32,
}
enum Mode {
    Charm {
        rate: f32,
        count: i32,
        slow: AttackActiveStatus,
        released: bool,
        timer: Option<IntervalTimer>,
    },
    Dragon {
        physical: bool,
        local_view: bool,
        from: [i32; 3],
        flight: Dragons,
        shake: Option<[i32; 2]>,
    },
    Slash,
    Birds(Birds),
}
struct Birds {
    interval: [i32; 2],
    duration: i32,
    turn: i32,
    local_view: bool,
    shake: Option<[i32; 2]>,
    flash: Option<FlashScreen>,
    explosion: i32,
    speed: f32,
    channel: bool,
    input: [u8; 2],
    direction: u8,
    changed: Option<i32>,
    flock: bird::Flock,
    hit: IntervalTimer,
    repeat: IntervalTimer,
}

impl MagicInstance {
    /// 原构造函数的单精度、整数和窄整数并存，附加尾部不作自动填充。
    fn read(res: Arc<Resources>, d: &Delivery) -> Result<Self> {
        let mut r = dnf_protocol::Reader::new(&d.bytes);
        let mode = match d.packet.index {
            NIRVANA => {
                let rate = f32::from(r.u16()?) * 0.01;
                let count = i32::from(r.u8()?);
                ensure!(count > 0, "invalid EnteringNirvana hit count");
                let slow = AttackActiveStatus {
                    status: ActiveStatus::Slow as i32,
                    probability: f32::from_bits(r.u32()?),
                    level: truncate_i32(f64::from(f32::from_bits(r.u32()?))),
                    duration: r.u32()? as i32,
                    parameters: vec![i32::from(r.u16()?), i32::from(r.u16()?)],
                };
                Mode::Charm {
                    rate,
                    count,
                    slow,
                    released: false,
                    timer: None,
                }
            }
            DRAGON => {
                let physical = r.u8()? != 0;
                let mut from = [0; 3];
                for v in &mut from {
                    *v = i32::from(r.u16()? as i16);
                }
                Mode::Dragon {
                    physical,
                    local_view: d.local_view,
                    from,
                    flight: Default::default(),
                    shake: d.shake,
                }
            }
            DARKNESS => Mode::Slash,
            SHIKIGAMI => {
                let interval = [i32::from(r.u16()?), i32::from(r.u16()?)];
                let duration = i32::from(r.u16()?);
                let turn = i32::from(r.u16()?);
                let explosion = r.u32()? as i32;
                let speed = f32::from(r.u16()?) * 0.1;
                ensure!(
                    speed > 0. && interval.iter().all(|v| *v > 0),
                    "invalid Shikigami clock"
                );
                Mode::Birds(Birds {
                    interval,
                    duration,
                    turn,
                    local_view: d.local_view,
                    shake: d.shake,
                    flash: None,
                    explosion,
                    speed,
                    channel: true,
                    input: [0, 4],
                    direction: 4,
                    changed: None,
                    flock: bird::Flock::new(),
                    hit: IntervalTimer::new(interval[0], -1, false, true),
                    repeat: IntervalTimer::new(500, -1, true, true),
                })
            }
            _ => anyhow::bail!("unexpected magic object"),
        };
        r.finish()?;
        Ok(Self {
            res,
            mode,
            phase_at: 0,
            emitted: 0,
            damage: d.packet.parameter,
        })
    }
}

impl Resources {
    /// 6A6888、6B12C2、6B1494、6B14F8、6B1859 将 PTL 的 +28 起点放在施放者投影方向。
    fn emit(&self, o: &mut PassiveObject, i: usize, offset: [i32; 3], now: i32) {
        let [x, y, z] = o.position();
        let [dx, dy, dz] = offset;
        let at = [x + if o.motion.right { dx } else { -dx }, y + dy, z + dz];
        crate::global::particle::AddParticleObject(MotionEmitter::new(&self.particle[i], at, 1., now), &mut o.motion_emitters);
    }

    /// 4A9E60 清理旧层和旧 PTL 后安装同一个 ANI 实例作为渲染与碰撞主体。
    fn body(&self, o: &mut PassiveObject, i: usize, now: i32) -> Result<()> {
        let c = &self.clips[i];
        o.install_motion(c.path.clone(), Some(c.clip.clone()), now)
    }

    /// 4A8C30、4BA080 在实例时钟上设置翻转。附层不会生成额外攻击体。
    fn layer(
        &self,
        o: &mut PassiveObject,
        i: usize,
        z: i32,
        offset: [i32; 2],
        now: i32,
    ) -> Result<()> {
        let mut layer = self.clips[i].start(now, 0.)?;
        layer.layer = z;
        layer.offset = offset;
        layer.clock.detach_on_finish = false;
        let flip = match (self.def.index as u16, i) {
            (NIRVANA, 3) | (DRAGON, 21 | 26..=33) | (SHIKIGAMI, 18..=20 | 28..=32) => 3,
            (DRAGON, 18..=25) | (SHIKIGAMI, 24..=27) => 1,
            (SHIKIGAMI, 12 | 13) => 4,
            _ => 0,
        };
        if flip != 0 {
            layer.clock.set_flip_type(flip);
        }
        if self.def.index == u32::from(DRAGON) && i >= 26
            || self.def.index == u32::from(SHIKIGAMI) && (18..=21).contains(&i)
        {
            layer.ground = true;
        }
        o.attached.push(layer);
        Ok(())
    }
}

impl Birds {
    /// 6B11BB、6B1832、6B0ECB、6B0F3C 均在本人屏幕创建，连续转色先结束上一份。
    fn switch_flash(&mut self, o: &PassiveObject, now: i32, stage: usize) {
        if !self.local_view {
            return;
        }
        use dnf_pvf::town::Layer::{Bottom, Cover};
        let (spans, rgba, effect, layer) = [
            ([160, 60000, 0], [0, 0, 0, 100], 0, Bottom),
            ([0, 10000, 0], [255, 255, 255, 200], 2, Cover),
            ([0, 10000, 0], [0, 0, 0, 150], 0, Cover),
            ([0, 0, 240], [255, 255, 255, 150], 2, Cover),
        ][stage];
        self.flash = Some(FlashScreen {
            origin: o.position(),
            start: now,
            spans,
            rgba,
            effect,
            layer,
        });
    }

    /// 6AF6D0 用当前层的结束标志替换法阵。4、7、10 的终止时间均取实际实例。
    fn square(
        &self,
        o: &mut PassiveObject,
        res: &Resources,
        i: usize,
        z: i32,
        now: i32,
    ) -> Result<()> {
        res.layer(o, i, z, [-350, -200], now)?;
        o.attached
            .last_mut()
            .unwrap()
            .clock
            .setSpeedRate(self.speed, now)?;
        Ok(())
    }

    /// 6AF400。1A 的子号 0 表示连按百分比，1 表示方向。换判定主体时保留已过去的时间。
    fn effect(
        &mut self,
        o: &mut PassiveObject,
        res: &Resources,
        kind: u8,
        value: u8,
        now: i32,
    ) -> Result<()> {
        match (kind, value) {
            (0, 0..=100) => {
                let term = GetUniformVelocity(
                    self.interval[0] as f32,
                    self.interval[1] as f32,
                    i32::from(value),
                    100);
                self.hit.setParameter(term, -1, false, true);
                self.flock.configure(value.into());
            }
            (1, 2..=4) => {
                self.direction = value;
                self.changed = Some(now);
                let elapsed = o
                    .animation
                    .as_ref()
                    .map_or(0, |a| a.frame_start_ms + a.frame_elapsed_ms());
                // 6AF4F6 更换主体后仍由 6B1A0D 结束组 10000，羽毛发射器 8F0 也不换代。
                let group = o.motion_sound_group.take();
                let emitters = std::mem::take(&mut o.motion_emitters);
                let layers = std::mem::take(&mut o.attached);
                res.body(
                    o,
                    match value {
                        2 => 1,
                        3 => 2,
                        _ => 0,
                    },
                    now,
                )?;
                o.attached = layers;
                o.motion_sound_group = group;
                o.motion_emitters = emitters;
                o.animation.as_mut().unwrap().sample_elapsed(elapsed, now)?;
            }
            _ => anyhow::bail!("invalid Shikigami effect"),
        }
        Ok(())
    }

    /// 6B0B72、6B0BEA。按控制物件身份广播，纯单机沿用同一接收逻辑。
    fn notify(&mut self, o: &mut PassiveObject, res: &Resources, kind: u8, now: i32) -> Result<()> {
        let value = self.input[usize::from(kind)];
        self.effect(o, res, kind, value, now)?;
        if let Some(identity) = o.peer_id {
            o.messages.push(
                SkillEffectPacket {
                    identity,
                    skill: kind,
                    data: [value],
                }
                .message(),
            );
        }
        Ok(())
    }
}

impl MagicInstance {
    /// +2A0 只允许各物件实际登记的后继动作，24033 没有第二个动作。
    fn accepts(&self, old: Option<u8>, state: u8) -> bool {
        match (old, state) {
            (None, MAGIC_START) => true,
            (Some(MAGIC_START), MAGIC_ACTIVE) => !matches!(&self.mode, Mode::Slash),
            (Some(MAGIC_START | MAGIC_ACTIVE), BIRDS_FINISH) | (Some(BIRDS_FINISH), BIRDS_LEAVE) => matches!(&self.mode, Mode::Birds(_)),
            _ => false,
        }
    }

    /// 6A7D00、6A6540、5EC3D0、6B0FB0。状态变更不重置角色时钟，重入检查先于动画和历史变更。
    fn enter(&mut self, o: &mut PassiveObject, state: u8, now: i32) -> Result<()> {
        ensure!(
            self.accepts(o.received_state, state),
            "invalid priest object state transition"
        );
        let res = &self.res;
        match (&mut self.mode, state) {
            (Mode::Charm { slow, .. }, MAGIC_START) => {
                let a = o
                    .attack
                    .as_mut()
                    .context("missing EnteringNirvana attack")?;
                SetCurrentAttackBonusRate(a, self.damage);
                a.active_status[0] = slow.clone();
                o.native_hit_pause = Some(false);
                res.layer(o, 0, 1, [0; 2], now)?;
            }
            (Mode::Charm { count, timer, .. }, MAGIC_ACTIVE) => {
                let a = o
                    .animation
                    .as_ref()
                    .context("missing EnteringNirvana motion")?;
                let t = a.frame_start_ms + a.frame_elapsed_ms();
                let duration = GetDelaySum(a);
                let shift = |end| GetUniformVelocity(0., end, t, duration) as f32;
                o.motion.position[0] += if o.motion.right {
                    shift(180.)
                } else {
                    -shift(180.)
                };
                o.motion.position[1] -= shift(20.);
                res.body(o, 1, now)?;
                res.layer(o, 2, -1, [0; 2], now)?;
                res.layer(o, 3, -2, [0; 2], now)?;
                o.class_sound("BUDD_LIGHTBALL");
                let a = o.animation.as_ref().unwrap();
                let start = GetFrameStartTime(a, 2);
                let mut hits = IntervalTimer::new(
                    (GetFrameStartTime(a, 11) - start) / *count,
                    *count - 1,
                    false,
                    false,
                );
                hits.resetInstant(start);
                *timer = Some(hits);
                o.attack_enabled = true;
            }
            (Mode::Slash, MAGIC_START) => {
                o.attack
                    .as_mut()
                    .context("missing CuttingDarkness ATK")?
                    .damage_bonus = self.damage;
                res.layer(o, 0, -1, [0; 2], now)?;
            }
            (Mode::Dragon { physical, from, .. }, MAGIC_START) => {
                let attack = o.attack.as_mut().context("missing BlueDragonTotem ATK")?;
                SetCurrentAttackPower(attack, self.damage as f32);
                setAttackInfoType(attack, i32::from(!*physical));
                o.native_hit_pause = Some(false);
                o.attack_enabled = false;
                let [x, y, _] = o.position();
                let dx = if o.motion.right {
                    x - from[0] + 1
                } else {
                    from[0] + 1 - x
                };
                let dy = y + from[2] + 20 - from[1];
                let angle = -crate::global::math::Atan2(f64::from(dy), f64::from(dx)) as f32;
                for i in 1..=3 {
                    res.layer(o, i, i as i32 - 1, [0; 2], now)?;
                    o.attached.last_mut().unwrap().clock.rotation = angle;
                }
            }
            (
                Mode::Dragon {
                    physical,
                    local_view,
                    shake,
                    ..
                },
                MAGIC_ACTIVE,
            ) => {
                // 6A6833 仅本人视口读取 93 的震屏与 600F60。物件自身的位置供绘制器投影。
                if *local_view {
                    if let Some(shake) = *shake {
                        o.outputs.push((
                            o.id,
                            o.position(),
                            o.motion.right,
                            crate::action::Command::Shake(shake),
                        ));
                    }
                    o.flash_check_view = false;
                    o.pending_flash = Some(crate::character::action_effects::FlashScreen {
                        origin: o.position(),
                        start: now,
                        spans: [0, 0, 240],
                        rgba: [255, 255, 255, 150],
                        effect: 2,
                        layer: dnf_pvf::town::Layer::Cover,
                    });
                }
                res.body(o, 0, now)?;
                for (i, layer, y) in [
                    (4, 2, 0),
                    (5, 2, 0),
                    (18, 3, 0),
                    (19, 3, 0),
                    (20, 3, -115),
                    (21, 3, -115),
                    (22, 3, -85),
                    (23, 20, -46),
                    (24, 20, -132),
                    (25, 20, -218),
                ] {
                    res.layer(o, i, layer, [0, y], now)?;
                }
                let floor = if *physical { 26 } else { 30 };
                for i in floor..floor + 4 {
                    res.layer(o, i, 1, [0; 2], now)?;
                }
                res.emit(o, 0, [0, 1, 50], now);
                o.attack_enabled = true;
            }
            (Mode::Birds(b), MAGIC_START) => {
                o.attack.as_mut().context("missing Shikigami ATK")?.damage = self.damage as f32;
                o.attack_enabled = false;
                o.native_hit_pause = Some(false);
                for i in 4..=7 {
                    b.square(o, res, i, i as i32 - 3, now)?;
                }
            }
            (Mode::Birds(b), MAGIC_ACTIVE) => {
                let layers = std::mem::take(&mut o.attached);
                res.body(o, 0, now)?;
                o.attached = layers;
                b.hit.resetInstant(200);
                o.attack_enabled = false;
                b.switch_flash(o, now, 0);
                o.play_motion_sound(10000, "SHIKIGAMI_BIRD_ATK");
            }
            (Mode::Birds(b), BIRDS_FINISH) => {
                // 6B1349 仅清空主体，组 10000 由 6B1A0D 在爆炸时停止。
                o.motion_emitters.clear();
                o.animation = None;
                o.motion_path = None;
                o.attack_enabled = false;
                for i in 11..=13 {
                    res.layer(o, i, i as i32 - 6, [-350, -200], now)?;
                }
                let dy = match b.direction {
                    2 => -30,
                    3 => 30,
                    _ => 0,
                };
                for (i, z) in [(14, 9), (15, 10), (16, 8), (17, 10)] {
                    res.layer(o, i, z, [0, dy], now)?;
                }
            }
            (Mode::Birds(b), BIRDS_LEAVE) => {
                // 切换到爆炸主体时由公共动作入口关闭上一声道。
                res.body(o, 3, now)?;
                b.switch_flash(o, now, 1);
                if o.native_controls()
                    && let Some(shake) = b.shake
                {
                    o.outputs.push((
                        o.id,
                        o.position(),
                        o.motion.right,
                        crate::action::Command::Shake(shake),
                    ));
                }
                o.motion.position[1] += match b.direction {
                    2 => -50.,
                    3 => 50.,
                    _ => 0.,
                };
                for (i, z) in (18..=33).zip([1, 2, 3, 4, 1, 2, 2, 3, 3, 3, 4, 5, 6, 7, 8, 9]) {
                    let y = match i {
                        28 | 29 => -20,
                        30..=33 => -60,
                        _ => 0,
                    };
                    res.layer(o, i, z, [0, y], now)?;
                }
                res.emit(o, 3, [0, 0, 100], now);
                o.attack = res.explosion.clone();
                o.attack
                    .as_mut()
                    .context("missing Shikigami explosion ATK")?
                    .damage = b.explosion as f32;
                o.attack_enabled = true;
            }
            _ => anyhow::bail!("invalid object phase"),
        }
        o.received_state = Some(state);
        o.history.reset_for_attack();
        self.phase_at = now;
        self.emitted = 0;
        Ok(())
    }

    /// 6A7BA0、6A6330、6B08B0。更新阶段先读取主体及附层，再由本机请求下一状态。
    /// 6A7C78、6A63E7、6B0F8C 均走 +170(0)，副本等待 9459A1 的 17h。
    fn advance(&mut self, o: &mut PassiveObject, now: i32) -> Result<Option<u8>> {
        let res = &self.res;
        if let Mode::Birds(b) = &mut self.mode {
            let active = o.received_state == Some(MAGIC_ACTIVE);
            b.flock.advance(o, res, active, b.direction, now)?;
        }
        let done = o.animation.as_ref().is_some_and(|a| IsEnd(a));
        let elapsed = now.wrapping_sub(self.phase_at);
        let layer = |o: &PassiveObject, i: usize| {
            o.attached
                .iter()
                .any(|l| res.clips[i].owns(&l.clock) && IsEnd(&l.clock))
        };
        match (&mut self.mode, o.received_state) {
            (Mode::Charm { released, .. }, Some(MAGIC_START)) if done || *released => return Ok(Some(MAGIC_ACTIVE)),
            (
                Mode::Charm {
                    timer: Some(timer), ..
                },
                Some(MAGIC_ACTIVE),
            ) => {
                let a = o.animation.as_ref().unwrap();
                if timer.isOnEvent(a.frame_start_ms + a.frame_elapsed_ms()) {
                    o.history.reset_for_attack();
                }
                if done {
                    o.request_native_removal()?;
                }
            }
            (Mode::Dragon { from, .. }, Some(MAGIC_START)) => {
                let [x, y, _] = o.position();
                let dx = if o.motion.right {
                    x - from[0] + 1
                } else {
                    from[0] + 1 - x
                };
                let dy = y + from[2] + 20 - from[1];
                let distance = truncate_i32(f64::from(dx).hypot(f64::from(dy))) - 174;
                for l in &mut o.attached {
                    l.clock.image_position_offset[0] = match GetAnimationFrameIndex(&l.clock) {
                        Some(0) => -distance,
                        Some(1) => -(distance / 2),
                        _ => 0,
                    };
                }
                if o.attached
                    .first()
                    .is_some_and(|l| IsEnd(&l.clock) || GetAnimationFrameIndex(&l.clock) >= Some(2))
                {
                    return Ok(Some(MAGIC_ACTIVE));
                }
            }
            (Mode::Dragon { flight, .. }, Some(MAGIC_ACTIVE)) => {
                flight.explosion(o, &res.dragons, elapsed, now)?;
                if done {
                    o.request_native_removal()?;
                }
            }
            (Mode::Birds(b), Some(MAGIC_START)) => {
                if layer(o, 4) {
                    o.attached
                        .retain(|l| !res.clips[4].owns(&l.clock) && !res.clips[5].owns(&l.clock));
                    b.square(o, res, 8, 1, now)?;
                    b.square(o, res, 9, 2, now)?;
                }
                if layer(o, 7)
                    && o.attached.iter().any(|l| res.clips[8].owns(&l.clock))
                    && !o.attached.iter().any(|l| res.clips[10].owns(&l.clock))
                {
                    b.square(o, res, 10, 5, now)?;
                }
                if layer(o, 10) {
                    return Ok(Some(if b.channel && b.duration > 0 { MAGIC_ACTIVE } else { BIRDS_FINISH }));
                }
            }
            (Mode::Birds(b), Some(MAGIC_ACTIVE)) => {
                if elapsed >= 600 && self.emitted == 0 {
                    self.emitted = 1;
                    res.emit(o, 0, [-50, 0, 100], now);
                }
                if b.hit.isOnEvent(elapsed) {
                    o.attack_enabled = true;
                    o.history.reset_for_attack();
                }
                if !o.remote {
                    if b.repeat.isOnEvent(elapsed) {
                        b.notify(o, res, 0, now)?;
                    }
                    if b.direction != b.input[1]
                        && b.changed.is_none_or(|t| now.wrapping_sub(t) >= b.turn)
                    {
                        b.notify(o, res, 1, now)?;
                    }
                    if !b.channel || elapsed >= b.duration {
                        return Ok(Some(BIRDS_FINISH));
                    }
                }
            }
            (Mode::Birds(b), Some(BIRDS_FINISH)) => {
                let frame = o
                    .attached
                    .iter()
                    .find(|l| res.clips[14].owns(&l.clock))
                    .and_then(|l| GetAnimationFrameIndex(&l.clock))
                    .unwrap_or(0);
                let dy = match b.direction {
                    2 => -30,
                    3 => 30,
                    _ => 0,
                };
                if frame >= 1 && self.emitted == 0 {
                    self.emitted = 1;
                    res.emit(o, 1, [-350, dy, 200], now);
                }
                if frame >= 2 && self.emitted == 1 {
                    self.emitted = 2;
                    res.emit(o, 2, [-280, dy, 270], now);
                }
                if layer(o, 11) {
                    o.attached
                        .retain(|l| !(4..=10).any(|i| res.clips[i].owns(&l.clock)));
                }
                if layer(o, 14) {
                    return Ok(Some(BIRDS_LEAVE));
                }
            }
            (Mode::Birds(b), Some(BIRDS_LEAVE)) => {
                let frame = o
                    .attached
                    .iter()
                    .find(|l| res.clips[22].owns(&l.clock))
                    .and_then(|l| GetAnimationFrameIndex(&l.clock))
                    .unwrap_or(0);
                if self.emitted == 0 && frame >= 1 {
                    self.emitted = 1;
                    b.switch_flash(o, now, 2);
                }
                if self.emitted == 1 && frame >= 2 {
                    self.emitted = 2;
                    b.switch_flash(o, now, 3);
                }
                if done {
                    o.request_native_removal()?;
                }
            }
            _ => {}
        }
        Ok(None)
    }
}

impl PassiveObject {
    /// 在实际收包前校验空参数和阶段，重复通知不得重置动作与本次命中。
    pub(crate) fn accepts_priest_magic_state(&self, state: u8, args: &[i32]) -> Option<bool> {
        let m = self.additional.priest_magic.as_deref()?;
        Some(args.is_empty() && m.accepts(self.received_state, state))
    }

    /// 942C54 和本机 +2A0 共用物件的阶段检查，重复的 05 不重新创建攻击。
    pub(super) fn priest_magic_state(&mut self, state: u8, now: i32) -> Result<()> {
        let mut m = self.additional.priest_magic.take().unwrap();
        let result = m.enter(self, state, now);
        self.additional.priest_magic = Some(m);
        result
    }

    /// 通用对象阶段更新后取各 ANI 的实际结束位，观察席不自行转换攻击阶段。
    pub(super) fn update_priest_magic(&mut self, now: i32) -> Result<()> {
        let mut m = self.additional.priest_magic.take().unwrap();
        let next = m.advance(self, now);
        self.additional.priest_magic = Some(m);
        if let Some(next) = next?
            && !self.remote
        {
            self.request_action(ActionTarget::Custom(usize::from(next - 2)), now)?;
            // 6B0B95、6B0C12 的 1A 先于 6B0C35 请求 05。若二者同帧，按回调的原顺序放入同一批消息。
            if !self.messages.is_empty() {
                let mut pending = std::mem::take(&mut self.messages);
                self.publish_action_requests(&mut pending, Some(next))?;
                self.messages = pending;
            }
        }
        Ok(())
    }
}

impl ObjectWorld {
    /// 945CFC 将 1A 分派至创建物件的 6AF400，角色的同编号技能不在此消费。
    pub fn receive_shikigami(&mut self, p: SkillEffectPacket<1>, now: i32) -> Result<bool> {
        if !matches!((p.skill, p.data[0]), (0, 0..=100) | (1, 2..=4)) {
            return Ok(false);
        }
        let Some(o) = self.instances.iter_mut().find(|o| {
            o.remote
                && !o.dead
                && o.peer_id == Some(p.identity)
                && o.definition.index == u32::from(SHIKIGAMI)
                && o.received_state == Some(MAGIC_ACTIVE)
        }) else {
            return Ok(false);
        };
        let Some(mut m) = o.additional.priest_magic.take() else {
            return Ok(false);
        };
        let result = match &mut m.mode {
            Mode::Birds(b) => b.effect(o, &m.res, p.skill, p.data[0], now).map(|_| true),
            _ => Ok(false),
        };
        o.additional.priest_magic = Some(m);
        result
    }
}

#[cfg(test)]
#[path = "exorcist_magic/exorcist_magic_test.rs"]
mod tests;

impl PassiveObject {
    /// 6A7EF0 到 6A7F50 的倍率仅作用于本次受体。多个分类命中仍只乘一次。
    pub(crate) fn nirvana_category_attack(&self, attack: &mut AttackInfo, categories: &[usize]) {
        if let Some(m) = self.additional.priest_magic.as_deref()
            && let Mode::Charm { rate, .. } = &m.mode
            && crate::combat::target_kind::is_undead_devil_or_spirit(categories)
        {
            attack.damage_rate_percent *= *rate;
        }
    }
}
