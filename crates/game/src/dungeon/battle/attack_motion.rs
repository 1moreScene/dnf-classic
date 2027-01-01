//! 怪物在原攻击槽内换主体或定位帧。控制端负责速度和状态，接收端跟随 04 的高度、速度和 05。
use crate::jobs::constants::job;
use crate::global::animation::{
    AnimationProc, CreateAnimation, GetAniFrameNumber, GetAnimationFrameIndex, IsEnd,
    ProcAnimation,
};
use crate::global::attack::IsGrabable;
use crate::global::motion::{GetVelocity, SetVelocity, SetZVelocityByHeight};
use crate::global::object::{GetState, GetXPos, GetZPos, getJob};
use super::*;
// 05 的抓咬与班图抛摔各有起止状态，和树精扎根的同号状态按对象分派。
pub(super) const BITE_START: u8 = FIRST_CUSTOM_STATE;
pub(super) const BITE_RELEASE: u8 = 18;
pub(super) const BANTU_THROW: u8 = 19;
pub(super) const BANTU_RELEASE: u8 = 20;
mod attached;
mod tree_grab;
pub(super) mod zepplin;
mod bantu;
pub(super) mod ice_tiger;
use crate::physics::{AxisMotionState, BASE_GRAVITY, MotionAxis, control::PhysicsControlState};

/// 8174F0 的 CNSwordStatue 按原攻击槽取附加动作。4BBD80 末参为一，附层随主体攻速播放。
pub(super) fn attack_layers(
    pvf: &Archive,
    mob: &Doc,
    path: &str,
    id: u16,
    index: usize,
    motion: &mut Motion,
) -> Result<()> {
    // 85BE4F、853B2F、85F5A2 在第 3 帧调用 +1AC，和 ACT 清命中共用同一入口。
    if matches!(id, 5001..=5003 | 50000) && index == 0 {
        motion.resets.insert(3);
    }
    // 861B03…861B75 在 6…9、10…14、15…18 各执行一次 +1AC。
    if matches!(id,50085|50088|50089|50503) && index==3 {
        motion.resets.extend([6,10,15]);
    }
    // 8678D7 首次到第 5 帧清命中，攻击零的派生类同样走 867880。
    if index==0 && matches!(id,1012|1014|50079|50085|50088|50089|50503|55009) {
        motion.resets.insert(5);
    }
    let layers: &[(usize, i32, i32)] = match (id, index) {
        // 849DEC..849E22 在投弹动作开始时将第零条 ETC 挂到 100 层。
        (900, 6) => &[(0, 100, 0)],
        // 7F4AAB、7F4AE1、7F4B1F 的末参一使附层随动作速度推进。
        (904,0) => &[(3,1,0),(4,2,0)],
        (904,1) => &[(5,2,0)],
        (904,5) => &[(7,1,0)],
        (84, 0) => &[(1, 20, 0), (2, 30, 0)],
        // 828BBD 用 ETC 0，82670F、8265BF 分别在主体第三、第六帧挂上对应斩光。
        (604 | 60020, 1) => &[(0, 1, 0)],
        (605 | 60023, 0) => &[(0, 1, 3)],
        (605 | 60023, 1) => &[(1, 1, 6)],
        // 860804、86082B、86088B 在蓄火和发射时分别挂上两个及一个 ETC 层。
        (60030, 2) => &[(0, 1, 1),(1, 2, 1),(2, 3, 8)],
        _ => return Ok(()),
    };
    let extra = mob.field("[etc motion]")?;
    for &(slot, layer, frame) in layers {
        let sub = crate::action::SubAnimation {
            path: extra.values.get(slot).context("missing [etc motion] slot")?.clone(),
            frame,
            layer,
            offset: if (id,index)==(904,5) {[30,-85]} else {[0; 2]},
        };
        if let Some(clip) = crate::passive_object::AttachedClip::for_motion(pvf, path, &sub)? {
            motion.attached.push(motion_scale::Layer::extra(clip, sub.offset, motion.motion_scale));
        }
    }
    motion.attached.sort_by_key(|layer| layer.clip.frame);
    Ok(())
}

/// 847AFB 的投石在第 2 帧之后。83832C 的眼球只在第 6 帧创建，方向差见 837B42。
pub(super) fn projectiles(
    pvf: &Archive,
    id: u16,
    index: usize,
    throws: &mut Vec<Throw>,
) -> Result<()> {
    let (object, path, offset, after_frame) = match (id, index) {
        // 84831C…84833E 初始化 30075，7B5925 在派生构造器覆盖为 30076。
        (_, 0) if native_rtti::gero(id) => (
            if id == 50004 { 30076 } else { 30075 },
            "monster/goblin/particle/fastthrowstone.ptl",
            [20, 0, 60],
            2,
        ),
        (_, 2) if native_rtti::hollow_eye(id) => (
            30004,
            "monster/zombie/particle/zombieeye.ptl",
            [30, 0, 50],
            5,
        ),
        _ => return Ok(()),
    };
    let object = Projectile::load_with_attack(pvf, object, path, native_rtti::hollow_eye(id).then_some(0))?;
    let life = object.lifetime().context("missing projectile lifetime")?;
    throws.push(Throw {
        reverse: None,
        object,
        life,
        offset,
        after_frame,
        yaw: 0,
    });
    Ok(())
}

#[derive(Clone, Copy)]
enum Landing {
    Frame(i32),
    Roll { slot: usize, up: i32, down: i32 },
}

#[derive(Clone, Copy)]
struct Leap {
    start: usize,
    horizontal: [f32; 2],
    vertical: f32,
    gravity: i32,
    landing: Landing,
}

#[derive(Default)]
pub(super) struct AttackMotion {
    // 4C5BD0 在装备能力后安装附加，动作途中附加到期不回改已装入的 ATK。
    pub(super) enchantments: Vec<CNEnchantWeapon>,
    pub(super) axes: Option<[MotionAxis; 3]>,
    pub(super) extra: Option<usize>,
    pub(super) underground: Option<burrow::Underground>,
    pub(super) emerging: bool,
    landed: bool,
    pub(super) started: i32,
    cannon: zepplin::Cannon,
    pub(super) emitted: usize,
    pub(super) spirit: Option<Box<higher_spirit::Cast>>,
    pub(super) spirit_contacts: Vec<summoner::explosion::ContactExplosion>,
    pub(super) line: Option<i32>,
    pub(super) eye_seed: Option<u32>,
    pub(super) dash_end: Option<i32>,
    bite: Option<([u16; 2], i32)>,
    pub(super) bite_hits: i32,
    tree_limit: i32,
    last_bite_hit: Option<Box<dnf_protocol::peer::HitPacket>>,
    attachment: Option<Box<attached::Binding>>,
    releasing: bool,
}

#[derive(Clone, Copy)]
struct JumpAttack {
    collision: Option<usize>,
    start: usize,
    end: i32,
    speed: f32,
    rate: f32,
    limits: [f32; 2],
}

#[derive(Clone, Copy)]
struct Dash {
    shake: Option<[i32; 2]>,
    first: usize,
    ready: i32,
    duration: i32,
    speed: i32,
    diagonal: bool,
}

impl Template {
    /// +3B0 读取单一附加动作表，原生控制器已装载时不再重复装载。
    pub(super) fn extra_motion(&self, index:usize)->Option<&Motion>{
        self.attack_motion.extra.get(&index).or_else(|| self.native.as_ref()?.extra.get(&index))
    }
}
impl AttackMotion {
    /// 附加动作的帧事件和绘制使用同一份模板。
    pub(super) fn body<'a>(&self, data: &'a Template, state: State) -> &'a Motion {
        self.extra
            .and_then(|i| data.extra_motion(i))
            .unwrap_or_else(|| data.motion(state))
    }
}

pub(super) struct Parameters {
    pub(super) bantu: Option<Box<bantu::Parameters>>,
    pub(super) king: Option<Box<starfish::KingData>>,
    pub(super) devourer_heal: Option<Box<underfoot::Heal>>,
    pub(super) hold_warp: Option<Box<hold_warp::Parameters>>,
    ready: BTreeMap<usize, Vec<crate::passive_object::AttachedClip>>,
    jumps: BTreeMap<usize, JumpAttack>,
    dashes: BTreeMap<usize, Dash>,
    pub(super) extra: BTreeMap<usize, Motion>,
    pub(super) jump: Option<(i32, i32)>,
    tiger: Option<Box<ice_tiger::Parameters>>,
    bites: i32,
    bite_attacks: BTreeMap<usize, AttackInfo>,
    pub(super) eye_smoke: Option<Arc<crate::particle_scene::GraphicSource>>,
    pub(super) eye_level: Option<i32>,
    pub(super) icicle_level: Option<i32>,
    pub(super) skeleton: Option<[i32; 2]>,
    pub(super) kane: Option<[i32; 3]>,
    glaia: Option<[i32; 4]>,
    pub(super) effects: Vec<(String, Arc<AnimationClip>)>,
    pub(super) lotus: Option<[i32; 4]>,
    pub(super) lotus_smoke: Option<Arc<crate::particle_scene::GraphicSource>>,
    pub(super) kinol: Option<(i32, i16)>,
    pub(super) mine_level: i32,
    pub(super) stationary: BTreeMap<u16, Arc<crate::passive_object::ObjectDefinition>>,
}

/// 派生类的 +268 成功命中回调，原攻击下标与数组中的紧凑下标分开。
fn bite_slot(id: u16, index: usize) -> bool {
    match id {
        500..=502 => matches!(index,1|2),
        1039 => index == 0,
        _ if ice_tiger::family(id) => index == 1,
        _ if crate::passive_object::native_rtti::attached_contact(id.into()) => index == 0,
        17 => index == 4,
        _ if native_rtti::zombie(id) => index == 1,
        5001..=5003 | 50000 => index == 3,
        5004 | 5005 | 5007 | 50072 => matches!(index, 3 | 4), // 85DCAF、85DCBB、85610F、857E5F、85A2EF
        _ if matches!(id, 250 | 251) || native_rtti::devourer(id) => matches!(index, 0 | 2 | 6),
        _ => false,
    }
}

impl Parameters {
    /// 接收 17 前先区分有抓咬能力的派生类与其他状态表。
    pub(super) fn can_bite(&self) -> bool {
        self.bites > 0 || self.bantu.is_some()
    }

    /// 按 +194 和 +238 使用的附加槽装入主体，缺失的空槽保持原下标。
    pub(super) fn load(
        info: &MapMonster,
        mob: &Doc,
        pvf: &Archive,
        path: &str,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
    ) -> Result<Self> {
        let id = info.monster_index;
        let slots: &[usize] = match id {
            280 | 55007 => &[6,7],
            281 => &[0,1,2,3,6,7,8,9],
            1085=>&[8,9,10,11,12,13],
            904=>&[0,1,2,6],
            500 | 502 => &[0,1,2,3,4,5,6,7],
            501 => &[0,1,2,3,4,5,6,7,8],
            1038 => &[0,1,2],
            1039 => &[0],
            50079 => &[1],
            _ if ice_tiger::family(id) => &[0],
            _ if crate::passive_object::native_rtti::attached_contact(id.into()) => &[1],
            _ if crime_buffalo::normal(id) => &[0, 4],
            _ if knights::expeller_start(id).is_some() => &[0, 4],
            80..=84 | 60002 | 60019 => &[0],
            // 7CB1B7、7CBAF8 和 7CA3C0 通过 +3B0 读取各自的 ETC 槽位。
            _ if thief::family(id) => &[1], // 87BD29 追击使用 [etc motion] 1
            60003 => &[0,1],
            60004 => &[0,1,2,3,4,5,6,7,8,9],
            711 => &[0, 1],
            _ if matches!(id, 50064 | 50065 | 50067) || native_rtti::guard_block(id) => &[0, 1, 2, 3, 4],
            50068 => &[0, 1, 2, 3, 4, 5],
            _ if native_rtti::hollow_eye(id) => &[0, 1, 2, 3],
            _ if native_rtti::zombie(id) || native_rtti::devourer(id) => &[0, 1],
            _ if get_up::can_jump(id) => &[0], // 81BEF0 的吐毒附层
            5003 => &[0, 1, 2],
            5001 | 5002 | 5004 | 5005 | 50000 | 50072 | 50095 | 50071 | 17 => &[0, 1],
            5007 => &[0, 1, 2, 3, 4, 5, 6, 7, 8],
            60011 => &[0, 1, 2],
            60013 => &[0,1,2],
            60014 | 60015 => &[0,1,2,3],
            60016 | 60017 => &[0,1,2,3,4],
            60018 => &[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14],
            60041 => &[0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],
            60025 => &[0,1,2,3,4,5,6,7,8,9,10],
            250 | 252 => &[0, 1, 2, 3],
            251 => &[0, 1, 2, 3, 4, 5, 6],
            _ if native_rtti::rolling_spider(id) || native_rtti::araclotho(id) => &[1, 2],
            _ if native_rtti::evil_eye(id) => &[0, 1, 2, 3, 5],
            1006 | 50073..=50076 => &[0, 1],
            3002 => lotus::MOTIONS,
            _ => &[],
        };
        let mut extra = BTreeMap::new();
        for &slot in slots {
            if let Some(m) = motion("[etc motion]", slot)? {
                extra.insert(slot, m);
            }
        }
        let level = info.monster_level.into();
        // 7D05BF…7D06AE 选 ETC 动作 1 和 ETC ATK 0，伤害留给机体从本次技能快照赋值。
        if matches!(id, 60018 | 60041) {
            let file = mob.resource(path, "[etc attack info]", 0)?.context("missing Tempester dash ATK")?;
            let info = AttackInfo::from_monster_script(&pvf.read(&file)?, level)?;
            extra.get_mut(&1).context("missing Tempester dash ANI")?.frame_attacks.insert(0, Arc::new(info));
        }
        // 82DEAB 和 81CDF3 在滚动前切换 ETC ATK，换到落地 ETC 时未改写。
        if let Some((start, info)) = match id {250..=252=>Some((2,1)),50095=>Some((0,0)),_=>None} {
            let rolling = mob.resource(path, "[etc attack info]", info)?
                .context("missing rolling attack info")?;
            let attack = Arc::new(AttackInfo::from_monster_script(&pvf.read(&rolling)?, level)?);
            for slot in [start, start+1] {
                let body = extra.get_mut(&slot).context("missing rolling motion")?;
                body.frame_attacks.insert(0, Arc::clone(&attack));
            }
        }
        let hold_warp = hold_warp::Parameters::load(pvf, mob, path, level, &mut extra, &motion)?;
        // 905F4F、504D4B 按原槽查第一组，即使为空也不跳到同槽下一组。
        let mut ready = BTreeMap::new();
        if mob.last("[ready action]").is_some() {
            for item in mob.additional() {
                let (_, dnf_pvf::monster::additional::Field::Ready(index, effects)) = item? else {continue};
                let Ok(index) = usize::try_from(index) else {continue};
                if ready.contains_key(&index) {continue;}
                let mut layers = Vec::new();
                for (name, layer) in effects {
                    let sub = crate::action::SubAnimation{path:name.to_owned(),frame:0,layer,offset:[0;2]};
                    if let Some(clip) = crate::passive_object::AttachedClip::for_motion(pvf, path, &sub)? {
                        layers.push(clip);
                    }
                }
                ready.insert(index, layers);
            }
        }
        let mut jumps = BTreeMap::new();
        let mut dashes = BTreeMap::new();
        if mob.last("[jump attack]").is_some() || mob.last("[dash attack]").is_some() {
            use dnf_pvf::monster::additional::{Argument, Field};
            for row in mob.additional() {
                let (row, Field::Special { fields, .. }) = row? else {
                    continue;
                };
                if !matches!(row.tag.as_str(), "[jump attack]" | "[dash attack]") {
                    continue;
                }
                let value = |tag: &str| {
                    fields
                        .iter()
                        .find_map(|(name, v)| match v {
                            Argument::Value(n) if *name == tag => Some(*n),
                            _ => None,
                        })
                        .with_context(|| format!("missing {} {tag}", row.tag))
                };
                let index = usize::try_from(value("[attack index]")?)?;
                if row.tag == "[jump attack]" {
                    if value("[jump type]")? != 0 {
                        continue;
                    }
                    let rate = fields
                        .iter()
                        .find_map(|(_, v)| {
                            if let Argument::Rate(r) = v {
                                Some(*r)
                            } else {
                                None
                            }
                        })
                        .context("missing jump rate")?;
                    let speed = value("[jump speed]")? as f32;
                    let limits = [
                        value("[limited x cood]")? as f32,
                        value("[limited y cood]")? as f32,
                    ];
                    ensure!(
                        speed > 0. && limits.iter().all(|x| *x >= 0.),
                        "invalid jump attack"
                    );
                    // 508287 按原始下标读 +3B0。1016 的附加槽 2 缺失，不借用相邻动作。
                    let collision = usize::try_from(value("[on collision custom animation index]")?).ok();
                    if let Some(slot)=collision && !extra.contains_key(&slot)
                        && let Some(body)=motion("[etc motion]",slot)? {
                        extra.insert(slot,body);
                    }
                    jumps.insert(
                        index,
                        JumpAttack {
                            collision: collision.filter(|slot| extra.contains_key(slot)),
                            start: usize::try_from(value("[start frame index]")?)?,
                            end: value("[end frame index]")?,
                            speed,
                            rate,
                            limits,
                        },
                    );
                } else {
                    let first = usize::try_from(value("[animation first index]")?)?;
                    let [min, max] = mob
                        .last("[level]")
                        .context("missing dash levels")?
                        .numbers()?;
                    let speed = crate::random::interpolate_range(
                        value("[first speed]")? as f32,
                        value("[last speed]")? as f32,
                        level - min,
                        max - min,
                    ) as i32;
                    for slot in first..=first + 2 {
                        let mut body =
                            motion("[etc motion]", slot)?.context("missing dash motion")?;
                        // 7AF4DC、7AF88F 设置准备与碰壁的循环，7AF7C1 重启冲刺动作。
                        if !body.clip.looping {
                            Arc::make_mut(&mut body.clip).looping = true;
                        }
                        extra.insert(slot, body);
                    }
                    dashes.insert(
                        index,
                        Dash {
                            // 9065CE 的开关、时长、强度经 7AFFA0 写到 +30、+18、+1C。
                            shake: fields.iter().find_map(|(key, arg)| match arg {
                                Argument::Triple([enabled, duration, strength])
                                    if *key == "[shakeable]" && *enabled != 0 => Some([*strength, *duration]),
                                _ => None,
                            }),
                            first,
                            speed,
                            ready: value("[dash ready time]")?,
                            duration: value("[dash time]")?,
                            diagonal: value("[function index]")? == 1,
                        },
                    );
                }
            }
        }
        let jump = if get_up::has_jump_motion(id) {
            Some((
                mob.scaled("[jump power]", level)?,
                // 904618、904633 的两端点缺省值均为 100，909F35…909F55 同时检查两项。
                match mob.last("[jump speed]") {
                    Some(_) => mob.scaled("[jump speed]", level)?,
                    None => 100,
                },
            ))
        } else {
            None
        };
        // 83859F、85C254、82ED48 取前两列 int data，838C27 另取后两列作为眼球参数。
        let scaled = |n| -> Result<i32> {
            let values = mob.last("[int data]").context("missing bite parameters")?;
            let [min, max] = mob
                .last("[level]")
                .context("missing monster levels")?
                .numbers()?;
            Ok(crate::random::interpolate_range(
                values.integer(n)? as f32,
                values.integer(n + 1)? as f32,
                level - min,
                max - min,
            ) as i32)
        };
        let mut bite_attacks = BTreeMap::new();
        let eye_level = native_rtti::hollow_eye(id).then(|| scaled(2)).transpose()?;
        let bites = if (0..=3).any(|i| bite_slot(id, i)) {
            // 819DF5/819EA6 给两种抓取分别安装 ETC ATK 0、1。
            let attacks = if dendroid::family(id) {[(4,0),(5,1)]} else {[(0,0),(6,2)]};
            for (slot, index) in attacks {
                if extra.contains_key(&slot)
                    && let Some(owner) = mob.resource(path, "[etc attack info]", index)?
                {
                    let attack = AttackInfo::from_monster_script(&pvf.read(&owner)?, level)?;
                    // 82F0FD…82F12F 给主体安装附加 ATK。13 回放和本机都只取这一份。
                    if matches!(id,250 | 251 | 5001..=5003 | 50000) || dendroid::family(id) || native_rtti::zombie(id) || ice_tiger::family(id) {
                        extra.get_mut(&slot).unwrap().frame_attacks.insert(0, Arc::new(attack));
                    } else {
                        bite_attacks.insert(slot, attack);
                    }
                }
            }
            if dendroid::family(id) {8} else if id == 1039 { mob.field("[int data]")?.integer(0)? } else { scaled(0)? }
        } else {
            0
        };
        Ok(Self {
            bantu: bantu::Parameters::load(pvf,mob,path,level,id)?,
            king: (id == 251).then(||starfish::KingData::load(pvf, mob)).transpose()?,
            devourer_heal: native_rtti::devourer(id).then(||underfoot::Heal::load(pvf)).transpose()?,
            extra,
            jump,
            tiger: ice_tiger::Parameters::load(pvf, mob, id)?,
            bites,
            bite_attacks,
            eye_level,
            // 850B48…850BB2 按当前等级和 MOB 等级上下限在整数 0、1 间插值。
            icicle_level: native_rtti::sharedo(id).then(|| scaled(0)).transpose()?,
            eye_smoke: native_rtti::evil_eye(id)
                .then(|| crate::global::particle::CreateParticleCreater(pvf, death::SMOKE))
                .transpose()?,
            skeleton: if native_rtti::skeleton_jump(id) {
                let row = mob.field("[int data]")?;
                Some([row.integer(0)?, row.integer(1)?])
            } else {
                None
            },
            // 7D98A9、7D98B7、7D98CA 依次读取光环半径、期限和移动速度百分比。
            kane: if id == 1090 {
                let row = mob.field("[int data]")?;
                Some([row.integer(3)?, row.integer(4)?, row.integer(5)?])
            } else {
                None
            },
            glaia: if id == 50098 {
                Some(mob.field("[int data]")?.numbers()?)
            } else {
                None
            },
            effects: salvo::effects(pvf, id)?,
            // 820960…82099C 从 +1D8 依次读取四个整数。
            lotus_smoke: (id == 3002).then(|| crate::global::particle::CreateParticleCreater(
                pvf, "monster/lotus/particle/diesmoke.ptl")).transpose()?,
            lotus: if id == 3002 {
                Some(mob.field("[int data]")?.numbers()?)
            } else {
                None
            },
            kinol: if native_rtti::lightning_kinol(id) {
                Some((scaled(4)?, mob.field("[int data]")?.integer(6)?.try_into()?))
            } else {
                None
            },
            mine_level: if id == 50096 {
                mob.last("[int data]")
                    .map(|r| r.integer(0))
                    .transpose()?
                    .unwrap_or_default()
            } else {
                0
            },
            hold_warp,
            ready,
            stationary: salvo::stationary(pvf, id)?,
            jumps,
            dashes,
        })
    }
}

impl Monster {
    /// 508278…5082AC 在本体 +268 里换动画并重播，保留攻击槽、冷却和物理轴。
    pub(super) fn jump_contact(&mut self,now:i32)->Result<bool> {
        let State::Attack(i)=self.state else{return Ok(false)};
        if let Some(slot)=self.data.attack_motion.jumps.get(&self.data.skills[i].index).and_then(|p|p.collision){
            self.set_extra(slot,now,&mut Vec::new())?;
            return Ok(true);
        }
        Ok(false)
    }

    /// 50F9DE → 504D00 只启动当前攻击槽的准备层，状态退出交给共用附层回收。
    pub(super) fn enter_ready_layers(&mut self, now:i32)->Result<()> {
        let State::Attack(i)=self.state else{return Ok(())};
        let slot=self.data.skills[i].index;
        if let Some(layers)=self.data.attack_motion.ready.get(&slot){
            // 504DB4…504DDA 的 +104 末参为一，4BBDBF 按当前动作速度调速。
            // 第七参为零，保留末帧到 50EFDC 或 50F945 显式摘除。
            for clip in layers {
                let mut sub = clip.start(now, 0.)?;
                sub.clock.setSpeedRate(self.animation.speed_percent, now)?;
                sub.clock.detach_on_finish = false;
                self.attached.push((sub, [0; 2]));
            }
            self.attached.sort_by_key(|(a,_)|a.layer);
        }
        Ok(())
    }

    /// 85BDE0、853AC0、85F400、85D300 的飞扑与 82FAA0、7F18A0、7F07B0、81C980 的滚动共用物理轴。
    fn leap(&self, index: usize, target: [i32; 3]) -> Result<Option<Leap>> {
        let id = self.info.monster_index;
        let [x, y, _] = self.position();
        let delta = [(target[0] - x) as f32, (target[1] - y) as f32];
        let sign = if self.right { 1. } else { -1. };
        let mut height = 0;
        let mut jump = Leap {
            start: 1,
            horizontal: [0.; 2],
            vertical: 0.,
            gravity: BASE_GRAVITY + self.reaction.map_adjustment,
            landing: Landing::Frame(0),
        };
        match (id, index) {
            // 7D7AA0 的距离倍率和横轴上限来自 +1D8，7D8C55 传入 1000 毫秒。
            (_, 2) if self.data.attack_motion.skeleton.is_some() => {
                let [limit, rate] = self
                    .data
                    .attack_motion
                    .skeleton
                    .context("missing skeleton int data")?;
                // 7D7AA9 无目标时跳过平面速度，7D8C77 仍提交垂直起跳。
                let scaled = if self.control.target.is_some() {
                    delta.map(|v| (f64::from(v) * f64::from(rate) * f64::from(0.001_f32)) as f32)
                } else { [0.; 2] };
                let limit = limit as f32;
                jump.start = 2;
                jump.horizontal = [
                    scaled[0].clamp(-limit, limit).trunc(),
                    scaled[1].clamp(-100., 100.).trunc(),
                ];
                height = 150;
                jump.landing = Landing::Frame(8);
            }
            (5001..=5005 | 5007 | 50000 | 50072, 1..=3) | (5004 | 5005 | 5007 | 50072, 4) => {
                // 855745、857BD5、8597C9 在第 1 帧起跳，8558AB、857D30、85992E 按原槽落地。
                let short = matches!(id, 5005 | 5007 | 50072);
                let (start, land, bite_land) = if short { (1, 6, 2) } else { (4, 9, 5) };
                jump.start = start;
                jump.landing = Landing::Frame(if index <= 2 { land } else { bite_land });
                // 8557AD → 854FF0 的第三槽使用 1.6，8551A0 的定速扑击仍按 1.2 计算。
                let rate = if short && index == 3 { 1.6 } else { 1.2 };
                let [dx, dy] = [
                    (delta[0] * rate).clamp(-200., 200.),
                    (delta[1] * rate).clamp(-100., 100.),
                ];
                if matches!(index, 2 | 4) {
                    // 85B960 按向量长度求时长，85BF31 取至少 300 毫秒的一半交给 522BB0。
                    let time = dx.hypot(dy) * 1000. / 400.;
                    if time > 0. {
                        jump.horizontal = [dx, dy].map(|n| (n * 1000. / time).trunc());
                    }
                    jump.vertical = crate::physics::control::vertical_time_velocity(
                        jump.gravity, (time.trunc().max(300.) * 0.5) as i32,
                    ).unwrap_or_default();
                } else {
                    jump.horizontal = [dx.trunc(), dy.trunc()];
                    height = if index == 1 { 120 } else { 90 };
                }
            }
            (id, slot) if matches!((id, slot), (250 | 251, 0 | 6)) || (native_rtti::devourer(id) && slot == 2) => {
                height = 120;
                jump.horizontal[0] = sign * 200.;
                jump.landing = Landing::Frame(15);
            }
            (250..=252, 1) => {
                height = 150;
                jump.horizontal[0] = sign * 80.;
                jump.landing = Landing::Roll {
                    slot: 2,
                    up: 130,
                    down: 15,
                };
            }
            (_, 0..=2) if native_rtti::rolling_spider(id) => {
                if index == 2 {
                    height = 200;
                    jump.horizontal[0] = sign * 30.;
                } else {
                    height = if index == 1 { 160 } else { 320 };
                    jump.horizontal = delta;
                }
                jump.landing = Landing::Roll {
                    slot: 1,
                    up: [170, 60, 20][index],
                    down: 20,
                };
            }
            (_, 2 | 5) if native_rtti::araclotho(id) || (id == 50095 && index == 5) => {
                height = 320;
                jump.horizontal = delta;
                jump.landing = Landing::Roll {
                    slot: usize::from(native_rtti::araclotho(id)),
                    up: if id == 50095 {
                        100
                    } else if index == 2 {
                        20
                    } else {
                        -32
                    },
                    down: 100,
                };
            }
            _ => {
                // 507712 → 500310，先按距离倍率限幅，再归一化。Y 轴的速度减半。
                let Some(p) = self.data.attack_motion.jumps.get(&index) else {
                    return Ok(None);
                };
                jump.start = p.start;
                jump.landing = Landing::Frame(p.end);
                let [dx, dy] =
                    std::array::from_fn(|i| (delta[i] * p.rate).clamp(-p.limits[i], p.limits[i]));
                let ms = dx.hypot(dy) * 1000. / p.speed;
                if ms > 0. {
                    jump.horizontal = [(dx * 1000. / ms).trunc(), (dy * 500. / ms).trunc()];
                }
                // 5004D4 先截断，507733 再取下限。类型零不读取声明高度。
                height = (ms as i32).max(100) / 2;
            }
        }
        if height > 0 {
            let mut physics = self.attack_physics();
            physics.set_acceleration(2, jump.gravity)?;
            SetZVelocityByHeight(&mut physics, height)?;
            jump.vertical = GetVelocity(&physics, 2);
        }
        Ok(Some(jump))
    }

    /// 522130、522B60 与受击使用同一份物理控制记录。
    pub(super) fn attack_physics(&self) -> PhysicsControlState {
        PhysicsControlState {
            axes: self.position.map(|position| MotionAxis {
                position,
                velocity: 0.,
                acceleration: 0,
                acceleration_remaining_ms: 0,
            }),
            owner_attached: true,
            locally_controlled: true,
            synchronization_needed: 0,
        }
    }

    /// 4C9040 → 4C8C80 按朝向写入平面运动，521A60 让相反的加速度在速度归零时结束。
    pub(super) fn start_horizontal_slide(
        &mut self,
        right: bool,
        speed: i32,
        deceleration: i32,
    ) -> Result<()> {
        self.start_horizontal_slide_at_rate(right, speed, deceleration, 1000)
    }

    /// 4C8C80 使用同一倍率处理初速和反向加速度，再由 521A60 按实际写入值求截止时间。
    pub(super) fn start_horizontal_slide_at_rate(
        &mut self,
        right: bool,
        speed: i32,
        deceleration: i32,
        rate: i32,
    ) -> Result<()> {
        let motion = crate::character::movement::MovementAxisParameters {
            straight_speed: speed,
            diagonal_speed: speed,
            acceleration: -deceleration,
        }
        .resolve(facing(right), false, rate);
        let mut physics = self.attack_physics();
        SetVelocity(&mut physics, 0, motion.velocity)?;
        physics.set_acceleration(0, motion.acceleration)?;
        physics.stop_acceleration_at_zero_velocity(0)?;
        self.attack_motion.axes = Some(physics.axes);
        Ok(())
    }

    /// 50FA84 和 7AF490 在安装状态八时直接用附加动作替换冲刺的占位主体。
    pub(super) fn initial_attack_body(&mut self, state: State) -> &Motion {
        if state == State::Held && self.white.as_ref().is_some_and(|w|w.resting()) {
            self.attack_motion.extra = Some(2);
            return &self.data.attack_motion.extra[&2];
        }
        if self.thief_chasing() && matches!(state,State::Waiting|State::Moving) {
            self.attack_motion.extra=Some(1);
            return &self.data.attack_motion.extra[&1];
        }
        if let Some(slot)=self.tree_body(state) {
            self.attack_motion.extra=Some(slot);
            return &self.data.attack_motion.extra[&slot];
        }
        if let Some(changed) = &self.changed_motion {
            return changed;
        }
        if let State::Attack(i) = state
            && let Some(p) = self
                .data
                .attack_motion
                .dashes
                .get(&self.data.skills[i].index)
        {
            self.attack_motion.extra = Some(p.first);
            return &self.data.attack_motion.extra[&p.first];
        }
        self.data.motion(state)
    }

    /// 7AF740、7AF8C0 的定时器 10、11、12。碰壁只登记一次，原有结束定时器继续运行。
    fn advance_dash(
        &mut self,
        p: Dash,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &mut Vec<usize>,
        controller: bool,
        random: &mut crate::random::SeededRandom,
    ) -> Result<bool> {
        let sign = if self.right { 1 } else { -1 };
        let elapsed = now.wrapping_sub(self.attack_motion.started);
        if controller
            && self
                .attack_motion
                .dash_end
                .is_some_and(|end| elapsed >= end)
        {
            self.switch(State::Waiting, now)?;
            return Ok(true);
        }
        // 接管已经进入冲刺段的副本时，按收到的速度继续，不能无限循环等待原控制端的 05。
        if controller
            && self.attack_motion.extra == Some(p.first + 1)
            && self.attack_motion.dash_end.is_none()
        {
            self.attack_motion.dash_end =
                Some(p.ready + p.duration + (random.next_value() % 300) as i32);
        }
        if self.attack_motion.extra == Some(p.first + 2) {
            return Ok(false);
        }
        if self.attack_motion.extra == Some(p.first) && elapsed >= p.ready {
            self.set_extra(p.first + 1, now, entered)?;
            if controller {
                let mut physics = self.attack_physics();
                SetVelocity(&mut physics, 0, (sign * p.speed) as f32)?;
                if p.diagonal {
                    let dy = if random.next_value() % 2 == 0 { -1 } else { 1 };
                    SetVelocity(&mut physics, 1, (dy * (p.speed / 10)) as f32)?;
                }
                self.attack_motion.axes = Some(physics.axes);
                self.attack_motion.dash_end =
                    Some(elapsed + p.duration + (random.next_value() % 300) as i32);
            }
        } else if controller && self.attack_motion.axes.is_some() {
            self.fly(map, dt)?;
        }
        let mut foot = self.footprint();
        foot.position[0] += sign;
        if !map.can_place_instance(&foot, self.data.floating_height, &[], &self.passage) {
            self.set_extra(p.first + 2, now, entered)?;
            // 7AF894 → 7AF700 → 548E20。控制席和副本都在首次切入碰壁动画时震屏。
            if let Some(shake) = p.shake {
                self.objects.outputs.push((0, self.position(), self.right, crate::action::Command::Shake(shake)));
            }
            self.attack_motion.axes = None;
            let end = elapsed + 4000;
            self.attack_motion.dash_end = Some(self.attack_motion.dash_end.unwrap_or(end).min(end));
        }
        Ok(false)
    }

    /// 主体、附层和实际攻击框必须同时切到当前阶段的 ANI。
    pub(super) fn attack_body(&self) -> &Motion {
        if let Some(frame) = self.grab_frame() {
            if frame.down() {
                return self.data.motion(State::Damage);
            }
            if frame == crate::character::grab::GrabFrame::Damage2
                && let Some(motion) = &self.data.damage[1]
            {
                return motion;
            }
            return self.data.motion(State::Held);
        }
        if self.grab_pose().is_some_and(|pose| pose.down) {
            return self.data.motion(State::Damage);
        }
        self.changed_motion
            .as_deref()
            .unwrap_or_else(|| self.attack_motion.body(&self.data, self.spirit_body_state(self.state)))
    }

    /// 7CF8BA、7CF972 换同一动作的主体并保留已经过的动画时间。7D185D 的移动主体从头开始。
    /// 仅更新 +D8，+104 的独立附层、移动控制及命中历史仍属原动作。
    pub(super) fn replace_motion_body(&mut self, extra: Option<usize>, restart: Option<i32>) -> Result<()> {
        if self.attack_motion.extra == extra {
            return Ok(());
        }
        let motion = match extra {
            Some(i) => self.data.extra_motion(i).context("missing motion body")?,
            None => self.data.motion(self.state),
        };
        let animation = if let Some(now) = restart {
            let mut animation = CreateAnimation(motion.clip.clone(), now)?;
            animation.set_speed(self.animation.speed_percent)?;
            AnimationProc(&mut animation, now)?;
            animation
        } else {
            self.animation.sample_equipment_layer(motion.clip.clone())?
        };
        self.attack_motion.extra = extra;
        self.animation = animation;
        self.refresh_instance_clip();
        Ok(())
    }

    /// +3B0 取得附加动作，+FC 换主体。原招的命中记录、冷却和原序号保持不变。
    pub(super) fn set_extra(
        &mut self,
        slot: usize,
        now: i32,
        entered: &mut Vec<usize>,
    ) -> Result<()> {
        let clip = self.data.extra_motion(slot)
            .context("missing monster attack motion")?
            .clip
            .clone();
        self.attack_motion.extra = Some(slot);
        self.pending_body_frames.clear();
        self.animation = CreateAnimation(clip, now)?;
        if slot == 0 && native_rtti::zombie(self.info.monster_index) {
            // 838532 的 +4BC 以攻击速度播放啃咬，松口仍用原速。
            self.animation.set_speed(crate::character::movement_control::animation_speed_percent(self.attack_rate()))?;
        }
        self.refresh_instance_clip();
        // 81E6E0 只换主体，巢穴的 +104 结点保留原时钟。
        if self.lotus.is_some() { self.retain_action_layers(); } else { self.attached.clear(); }
        self.next_attachment = 0;
        *entered = ProcAnimation(&mut self.animation, now)?;
        self.enter_triggers(entered, now, true)
    }

    /// 4A5CC0 → 522090 直接改写物理记录的坐标。瞬移后沿用剩余速度，不能从旧落点继续积分。
    pub(super) fn set_attack_position(&mut self, position: [i32; 3]) {
        self.position = position.map(|v| v as f32);
        if let Some(axes) = &mut self.attack_motion.axes {
            for (axis, value) in axes.iter_mut().zip(self.position) {
                axis.position = value;
            }
        }
    }

    /// 地面冲刺和跳跃攻击逐轴检查通行。撞墙只限制受阻的平面轴，不提前结束浮空。
    pub(super) fn fly(&mut self, map: &CNRDMap, dt: i32) -> Result<()> {
        let mut foot = self.footprint();
        // 836F18 横冲沿用 +214 读取的当前 +1F0，下压期间该字段临时切至低空高度。
        let floating_height = if self.zepplin_pressing() { self.zepplin_press_height() } else { self.data.floating_height };
        let Some(axes) = &mut self.attack_motion.axes else {
            return Ok(());
        };
        axes[2].advance(dt, None)?;
        axes[2].position = axes[2].position.max(0.);
        foot.position[2] = axes[2].position as i32;
        for (i, a) in axes[..2].iter_mut().enumerate() {
            if a.advance(
                dt,
                Some(&mut |v| {
                    foot.position[i] = v;
                    map.can_place_instance(&foot, floating_height, &[], &self.passage)
                }),
            )? == AxisMotionState::Blocked && a.acceleration == 0
            {
                // 520EC4 只回写最后可通行的坐标。限时减速沿用积分后的速度和剩余时间，
                // 不能将速度单独归零，否则下一帧会从零反向加速。匀速轴仍按原处理停止。
                a.velocity = 0.;
            }
            foot.position[i] = crate::physics::round_coordinate(a.position);
        }
        self.position = axes.map(|a| a.position);
        Ok(())
    }

    /// 普通地面攻击不能借由运动校正改变高度。
    pub(super) fn attack_can_fly(&self) -> Result<bool> {
        if self.lord.is_some() && matches!(self.state,State::Custom(0)|State::Waiting|State::Moving) {return Ok(true)}
        if matches!(self.state, State::Jump(_)) {return Ok(true)}
        if matches!(self.state, State::Custom(_)) {
            return Ok(self.act_movement.as_ref().is_some_and(|act| act.can_change_height));
        }
        let State::Attack(i) = self.state else {
            return Ok(false);
        };
        Ok(self.thief.is_some() && self.data.skills[i].index == 4 || self.rx78.is_some() || self.lantern_runner.is_some() || self.land_rolling() || self.data.darksteel.is_some() && self.data.skills[i].index==2 || self.act_movement.as_ref().is_some_and(|act| act.can_change_height)
            || self.bite_packet().is_some()
            || self
                .leap(self.data.skills[i].index, self.position())?
                .is_some())
    }

    /// 远端以 04 的速度与高度恢复同一跳跃，不重复选择目标或重置攻击时钟。
    pub(super) fn receive_flight(&mut self, p: &dnf_protocol::peer::MotionPacket) -> Result<()> {
        if self.air_drop_falling() || self.moving_doll() && self.state==State::Waiting
            || self.zepplin_charging() && p.velocity[0] != 0.
            || sky_dragon::lakius(self.info.monster_index) && self.state==State::Custom(0)
            || self.golem_sliding() || self.legion_sliding() || self.knight_defending() || matches!(self.state,State::Jump(crate::character::state::JumpPhase::Airborne)) {
            self.attack_motion.axes=Some(std::array::from_fn(|i|MotionAxis{position:p.position[i],velocity:p.velocity[i],acceleration:p.acceleration[i],acceleration_remaining_ms:p.remaining[i]}));
            return Ok(());
        }
        let State::Attack(i) = self.state else {
            return Ok(());
        };
        if self.attack_motion.bite.is_some() {
            return Ok(());
        }
        if (self.avalanche.is_some() || self.elite_counter().is_some()) && self.data.skills[i].index==3 && p.velocity[0]!=0.
            || self.zepplin_firing() && (p.velocity[..2] != [0.; 2] || self.attack_motion.axes.is_some())
            || self.rx78.is_some() || self.lantern_runner.is_some() || self.land_rolling() || self.cannon_shot() && (p.velocity[0] != 0. || self.attack_motion.axes.is_some())
            || get_up::hunter_master(self.info.monster_index) && self.data.skills[i].index == 0
            || self.info.monster_index==50 && self.data.skills[i].index==1 && p.velocity[0]!=0.
            || self.knight.is_some() && self.data.skills[i].index <= 1
            && (p.velocity[0] != 0. || self.attack_motion.axes.is_some())
            || self.data.darksteel.is_some() && self.data.skills[i].index==2
            || self.thief.is_some() && self.data.skills[i].index == 4
            || self.info.monster_index==50071 && self.data.skills[i].index==1 && p.velocity[0]!=0. {
            self.attack_motion.axes=Some(std::array::from_fn(|i|MotionAxis{position:p.position[i],velocity:p.velocity[i],acceleration:p.acceleration[i],acceleration_remaining_ms:p.remaining[i]}));
            return Ok(());
        }
        if self
            .data
            .attack_motion
            .dashes
            .contains_key(&self.data.skills[i].index)
            && p.velocity[0] != 0.
        {
            self.attack_motion.axes = Some(self.attack_physics().axes);
        }
        if self.attack_motion.axes.is_none()
            && (p.position[2] > 0. || p.velocity[2] > 0.)
            && self
                .leap(self.data.skills[i].index, self.position())?
                .is_some()
        {
            self.attack_motion.axes = Some(self.attack_physics().axes);
        }
        if let Some(axes) = &mut self.attack_motion.axes {
            for (i, a) in axes.iter_mut().enumerate() {
                a.position = p.position[i];
                a.velocity = p.velocity[i];
                a.acceleration = p.acceleration[i];
                a.acceleration_remaining_ms = p.remaining[i];
            }
        }
        Ok(())
    }

    /// 每次切入攻击独立计数。05 负责退出，04 负责飞行中接管。
    pub(super) fn start_attack_motion(&mut self, now: i32) {
        if self.info.monster_index==1039 && self.attack_motion.bite.is_some() {
            self.rebirth.as_mut().unwrap().released=now;
        }
        if self.attack_motion.bite.is_some() && self.jungle_lugaru() {self.native.sound_groups.push((0x21,None));}
        if self.attack_motion.bite.is_some() && (self.attaches_on_contact() || self.direct_bite_actor())
            && let Some(states) = &mut self.statuses { states.reject_install=false; }
        self.enchantments.retain(|e| !e.expired(now));
        self.attack_motion = AttackMotion {
            enchantments: self.enchantments.iter().copied().filter(|e| e.active(now)).collect(),
            started: now,
            ..Default::default()
        };
    }

    /// 仅由当前攻击的物理事件或原派生类的计数条件推进主体，不修改 ANI 中的声明延迟。
    pub(super) fn advance_attack_motion(
        &mut self,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &mut Vec<usize>,
        controller: bool,
        target: [i32; 3],
        target_size: [i32; 2],
        random: &mut crate::random::SeededRandom,
    ) -> Result<bool> {
        let State::Attack(i) = self.state else {
            return Ok(false);
        };
        let index = self.data.skills[i].index;
        let id = self.info.monster_index;
        let elapsed = now.wrapping_sub(self.attack_motion.started);
        if self.thief.is_some() && index == 4 {
            if self.attack_motion.axes.is_some() {
                self.fly(map, dt.min(elapsed))?;
            }
            return Ok(false);
        }
        // 867920、86798A 两种抓取各有挥空截止帧；先前已经逐帧结算过接触。
        if controller
            && self.bantu_grab_slot().is_some()
            && GetAnimationFrameIndex(&self.animation).is_some_and(|f| f > usize::from(index == 1))
        {
            self.switch(State::Waiting, now)?;
            return Ok(true);
        }
        if index == 3 && self.elite_counter().is_some() {
            return self.advance_elite(map,now,dt.min(elapsed),entered,controller,target);
        }
        if index==3 && let Some(a)=&self.data.avalanche {
            // 8627D0…8628BB 每次主体结束后才清命中、重设向前初速，按奇偶换原拳或附加上勾拳。
            let punches = a.punches;
            if self.attack_motion.axes.is_some() {
                self.fly(map, dt.min(elapsed))?;
            }
            if IsEnd(&self.animation) && self.attack_motion.emitted < punches {
                self.consumed = false;
                self.champion_contacts.clear();
                self.grass_history.reset_for_attack();
                self.start_horizontal_slide(self.right,150,300)?;
                if random.next_value()%2==0 {
                    self.set_extra(1,now,entered)?;
                }else{
                    self.attack_motion.extra=None;
                    self.pending_body_frames.clear();
                    self.animation = CreateAnimation(self.data.skills[i].motion.clip.clone(), now)?;
                    self.refresh_instance_clip();
                    self.attached.clear();
                    self.next_attachment = 0;
                    *entered = ProcAnimation(&mut self.animation, now)?;
                    self.enter_triggers(entered, now, true)?;
                }
                self.attack_motion.emitted+=1;
            }
            return Ok(false);
        }
        // 86DA00 帧号大于一时仅发起一次冲撞。两个速度读取同一项，反向加速度按 521A60 截止。
        if (id, index) == (1031, 0) {
            if self.attack_motion.axes.is_some() {
                self.fly(map, dt.min(elapsed))?;
            } else if GetAnimationFrameIndex(&self.animation).is_some_and(|frame| frame > 1) {
                self.start_toy_slide()?;
            }
            return Ok(false);
        }
        // 81D990 在换态时安装两轴，当帧只推进换态后的时段。
        if index == 0 && get_up::hunter_master(id) {
            self.fly(map, dt.min(elapsed))?;
            return Ok(false);
        }
        if (id,index)==(50,1) {
            self.serimalion_dash(map,elapsed,dt)?;
            return Ok(false)
        }
        if (id,index)==(50071,1) {
            return self.advance_tackle(map,now,dt,entered,controller,elapsed);
        }
        // 6CCB10 的最后一条触手移除回调和 820CB3 的空目标路径都走 81E6E0。
        if id == 3002
            && matches!(index, 12 | 13 | 15)
            && self.attack_motion.emitted > 0
            && self.attack_motion.extra.is_none()
            && self.native.lotus.is_empty()
            && !self
                .objects
                .instances
                .iter()
                .any(|o| !o.dead && matches!(o.definition.index, 48012 | 30028 | 30029 | 1025))
        {
            self.set_extra(14, now, entered)?;
        }
        if controller && let Some([speed, dash, wave, repeat]) = self.data.attack_motion.glaia {
            // 82C072、82A570 从准备动作切入持续动作，828556、8285BF 严格超过期限才退出。
            let next = match index {
                2 | 4 if IsEnd(&self.animation) => Some(index + 1),
                5 if elapsed > wave => Some(6),
                5 => {
                    if elapsed > self.attack_motion.dash_end.unwrap_or_default() {
                        self.grass_history.reset_for_attack();
                        self.consumed = false;
                        self.attack_motion.dash_end = Some(elapsed + repeat);
                    }
                    None
                }
                3 if elapsed > dash => {
                    self.switch(State::Waiting, now)?;
                    return Ok(true);
                }
                3 => {
                    if self.attack_motion.axes.is_some() {
                        self.fly(map, dt)?;
                    }
                    if elapsed > self.attack_motion.dash_end.unwrap_or_default() {
                        let mut other = self.footprint();
                        other.position = target;
                        [other.width, other.depth] = target_size;
                        // 828760、4F8700 比较地面矩形，未接触时每 200ms 重算追击速度。
                        if self.footprint().overlaps(&other) {
                            Some(4)
                        } else {
                            let mut physics = self.attack_physics();
                            let angle = crate::passive_object::projectile_direction(
                                self.position(),
                                target,
                            );
                            let (sin, cos) = crate::global::math::ToRadian(angle as f32).sin_cos();
                            self.right = cos > 0.;
                            SetVelocity(&mut physics, 0, (speed as f32 * cos).trunc())?;
                            SetVelocity(&mut physics, 1, (speed as f32 * sin).trunc())?;
                            self.attack_motion.axes = Some(physics.axes);
                            self.attack_motion.dash_end = Some(elapsed + 200);
                            None
                        }
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(next) = next.and_then(|slot| self.data.attack_slot(slot)) {
                self.switch(State::Attack(next), now)?;
                return Ok(true);
            }
        }
        // 806C12 在蓄力末帧显式请求原槽四，后续状态仍走 05。
        if controller
            && (id, index) == (3001, 1)
            && GetAnimationFrameIndex(&self.animation)
                .is_some_and(|f| f + 1 == GetAniFrameNumber(&self.animation))
            && let Some(i) = self.data.attack_slot(4)
        {
            self.switch(State::Attack(i), now)?;
            return Ok(true);
        }
        // 8442E8 的抛出动作在第 5 帧回到待机，不走其他抓咬怪物的状态 18。
        if self.attaches_on_contact() && (self.attack_motion.releasing || self.attack_motion.bite.is_some()) {
            return Ok(true);
        }
        if id == 17 && self.attack_motion.bite.is_some() {
            if controller
                && (IsEnd(&self.animation)
                    || GetAnimationFrameIndex(&self.animation).is_some_and(|f| f >= 5))
            {
                self.switch(State::Waiting, now)?;
            }
            return Ok(true);
        }
        if self.attack_motion.bite.is_some() || self.attack_motion.releasing {
            return self.advance_bite(map, now, dt, entered, controller);
        }
        if let Some(&dash) = self.data.attack_motion.dashes.get(&index) {
            return self.advance_dash(dash, map, now, dt, entered, controller, random);
        }
        // 856923、8584AA、85ADF2 的零号槽在进入攻击时沿朝向冲出，减速至停，Y 轴清零。
        if controller && matches!(id, 5005 | 5007 | 50072) && index == 0 {
            if self.attack_motion.axes.is_none() {
                self.start_horizontal_slide(self.right, 700, 2000)?;
            }
            self.fly(map, dt.min(elapsed))?;
            return Ok(false);
        }
        if self.land_rolling() {
            return self.advance_land_roll(map, now, dt, entered, controller, random);
        }
        if self.attack_motion.landed {
            return Ok(false);
        }
        let Some(jump) = self.leap(index, target)? else {
            return Ok(false);
        };
        if self.attack_motion.axes.is_none() {
            if !controller
                || !GetAnimationFrameIndex(&self.animation).is_some_and(|f| f >= jump.start)
            {
                return Ok(false);
            }
            let mut physics = self.attack_physics();
            physics.set_acceleration(2, jump.gravity)?;
            for (i, v) in jump
                .horizontal
                .into_iter()
                .chain([jump.vertical])
                .enumerate()
            {
                SetVelocity(&mut physics, i, v)?;
            }
            self.attack_motion.axes = Some(physics.axes);
            return Ok(false);
        }
        // 7D8D83 两端都检查上升速度。04 比本地动画先到时，接收端直接跟到第 2 帧。
        if !controller && ((index == 2 && self.data.attack_motion.skeleton.is_some())
            || (matches!(index,0|2|6) && self.starfish_actor()))
            && self.attack_motion.axes.is_some_and(|a| a[2].velocity > 0.)
            && GetAnimationFrameIndex(&self.animation).is_some_and(|f| f < jump.start)
        {
            self.seek_attack_frame(jump.start as i32, now, entered)?;
        }
        let previous_height = self.position()[2];
        if controller {
            self.fly(map, dt)?;
        }
        let z = self.position[2];
        let vz = self.attack_motion.axes.unwrap()[2].velocity;
        let ground = z <= 0. && vz <= 0.;
        // 522E09 把 Z 轴阻挡结果 4 写入 +E4。7D8CAF 另要求高度下降且尚未到第 4 帧。
        // 7D8D37 的两端着地处理独立检查同一阻挡结果，不能仅因速度转负就提前定位。
        if controller
            && ground
            && previous_height > self.position()[2]
            && self.data.attack_motion.skeleton.is_some()
            && index == 2
            && GetAnimationFrameIndex(&self.animation).is_some_and(|f| f < 4)
        {
            self.seek_attack_frame(4, now, entered)?;
        }
        match jump.landing {
            Landing::Frame(frame) if ground => self.seek_attack_frame(frame, now, entered)?,
            Landing::Roll { slot, up, down } => {
                // 82DE6D 与 82DF1A 取 +A0 的整数高度，沿用物理轴的取整规则。
                let z = if self.starfish_actor() || id==50095 {self.position()[2] as f32} else {z};
                if vz > 0. && z > up as f32 && self.attack_motion.extra.is_none() {
                    if self.starfish_actor() { self.native.sounds.push("ZGM_ATK"); }
                    self.set_extra(slot, now, entered)?;
                } else if (vz < 0. || id!=50095 && vz==0.) && z < down as f32 && self.attack_motion.extra != Some(slot + 1)
                {
                    self.set_extra(slot + 1, now, entered)?;
                }
            }
            _ => {}
        }
        if ground {
            self.attack_motion.axes = None;
            self.attack_motion.landed = true;
        }
        Ok(false)
    }
}

impl Monster {
    /// 839040、85C600、82FF50 只在控制端有效命中且目标可抓时请求 17，参数为目标网络号和对象号。
    pub(super) fn try_bite(
        &mut self,
        map: &CNRDMap,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<bool> {
        let State::Attack(i) = self.state else {
            return Ok(false);
        };
        let id = self.info.monster_index;
        if native_rtti::devourer(id) || !bite_slot(id, self.data.skills[i].index)
            || self.attack_motion.bite.is_some()
            || self.attack_motion.releasing
        {
            return Ok(false);
        }
        let Some(target) = player.runtime.network_identity else {
            return Ok(false);
        };
        if self.direct_bite_actor() && GetZPos(&player.runtime) > 0 {
            return Ok(false);
        }
        if (id != 17
            && GetState(&player.runtime.action) == crate::character::state::CharacterState::Down)
            || !IsGrabable(player, self.identity()[1].into())?
        {
            return Ok(false);
        }
        // 843324…8433EF 命中后提交 17 和目标双标识，不将怪物移到目标所在格。
        if id==1039 {return self.sister_contact(player,true,now);}
        if self.tree.is_some() {
            if GetZPos(&player.runtime)>50 {return Ok(false)}
            self.start_tree_grab(target,now)?;
            self.bind_tree(player,map);
            return Ok(true);
        }
        if id == 17 {
            player.runtime.resources.facing = facing(!self.right);
            self.start_bite(target, now)?;
            return Ok(true);
        }
        if self.direct_bite_actor() {
            self.start_bite(target,now)?;
            self.bind_pounce(player,map);
            return Ok(true);
        }
        let position =
            self.bite_position(player.runtime.position(), getJob(&player.skill_environment));
        let mut foot = self.footprint();
        foot.position = position.map(crate::physics::round_coordinate);
        if map.can_place_instance(&foot, self.data.floating_height, &[], &self.passage) {
            self.position = position;
        }
        self.start_bite(target, now)?;
        Ok(true)
    }

    /// 838480、85C132 以受击者为锚点。位置由控制端写回运动包。
    fn bite_position(&self, target: [i32; 3], job: i32) -> [f32; 3] {
        let [x, y, z] = target;
        let (dx, dz) = match self.info.monster_index {
            id if native_rtti::zombie(id) => (40, 0),
            5001..=5005 | 5007 | 50000 | 50072 => (30, 40),
            // 82D440 按角色职业取头部位置。
            250 | 251 => match job {
                job::SWORDMAN => (5, 75),
                job::FIGHTER => (20, 70),
                job::GUNNER => (7, 100),
                job::MAGE | job::PRIEST => (10, 70),
                job::AT_GUNNER => (7, 75),
                _ => return self.position,
            },
            _ => return self.position,
        };
        // 82DA15 仅在第六槽将头部总高度再加一半。
        let mut height = (z + dz) as f32;
        if self.starfish_slot(6) {height += height * 0.5;}
        [
            (x + if self.right { -dx } else { dx }) as f32,
            (y + 1) as f32,
            height,
        ]
    }

    /// 843B04…843B60 仅修改受体横坐标和高度。8441B4…844260 在第 1 帧起
    /// 只提交一次状态四，保留 +30EC/+30F0 到施术者退出动作，以免重复包重置投掷。
    pub(super) fn take_throw_control(&mut self, id: [u16;2]) -> Option<act_target::ActControl> {
        if self.info.monster_index != 17 || self.hp <= 0 || self.acknowledged { return None; }
        let x = self.position()[0] + if self.right {75} else {-75};
        let (target, sent) = self.attack_motion.bite.as_mut()?;
        if *target != id || *sent != 0 { return None; }
        let mut result = act_target::ActControl::default();
        if GetAnimationFrameIndex(&self.animation) == Some(0) {
            result.held = true;
            result.ground_x = Some((x, !self.right));
        } else {
            *sent = 1;
            self.native.sounds.push("RISE_UP");
            result.down = Some([4,0,1,100,1000]);
            if let Some(flight) = &mut self.native.thrown {
                flight.launch(self.last.unwrap_or(self.created));
            }
        }
        Some(result)
    }

    /// 角色的物件约束汇总时一并检查存活的抓咬来源，打断、死亡和卸房都能解除状态九。
    pub fn biting(&self, id: [u16; 2]) -> bool {
        self.hp > 0
            && !self.acknowledged
            && (self.info.monster_index != 17 || GetAnimationFrameIndex(&self.animation) == Some(0))
            && self.attack_motion.bite.is_some_and(|(key, _)| key == id)
    }

    /// 读取当前被咬对象，不创建网络参数。
    pub(super) fn bite_target(&self)->Option<[u16;2]>{
        self.attack_motion.bite.map(|(id,_)|id)
    }

    /// 17 保存受害者身份，18 只使用已登记的本次抓咬。
    pub(super) fn bite_packet(&self) -> Option<(u8, Vec<i32>)> {
        if let Some(([a, b], _)) = self.attack_motion.bite {
            let mut args=vec![a.into(), b.into()];
            if self.tree.is_some() && let State::Attack(i)=self.state {
                args.push(self.data.skills[i].index as i32);
            }
            Some((if self.bantu_throw() { BANTU_THROW } else { BITE_START }, args))
        } else if self.attack_motion.releasing {
            Some((if self.bantu_throw() { BANTU_RELEASE } else { BITE_RELEASE }, vec![]))
        } else {
            None
        }
    }

    /// 接管同一次动作时不重置已走完的撕咬次数；其他派生类不能借用此状态。
    pub(super) fn receive_bite(&mut self, state: u8, args: &[i32], now: i32) -> Result<bool> {
        let id = self.info.monster_index;
        if native_rtti::devourer(id) && state == BITE_START {return Ok(false);}
        if self.data.attack_motion.bantu.is_some() {return self.receive_bantu(state,args)}
        if self.tree.is_some() {return self.receive_tree_grab(state,args,now)}
        let Some(slot) = self.data.skills.iter().position(|s| bite_slot(id, s.index)) else {
            return Ok(false);
        };
        match (state, args) {
            (BITE_START, &[a, b]) => {
                let (Ok(a), Ok(b)) = (u16::try_from(a), u16::try_from(b)) else {
                    return Ok(false);
                };
                if a != 0x111 || ice_tiger::family(id) && (b == u16::MAX || self.ice_tiger_slot().is_none()) {
                    return Ok(false);
                }
                if (matches!(id,17|1039) || self.attaches_on_contact() || self.direct_bite_actor()) && self.attack_motion.bite.is_some() {
                    return Ok(false);
                }
                if !self.biting([a, b]) {
                    if !matches!(self.state,State::Attack(i) if bite_slot(id,self.data.skills[i].index))
                    {
                        self.switch(State::Attack(slot), now)?;
                    }
                    self.start_bite([a, b], now)?;
                }
            }
            (BITE_RELEASE, []) if id != 17 && self.attack_motion.bite.is_some() => self.release_bite(now)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// 8383E0、85C090 安装附加动作零，停止扑击，不沿用旧受击框和速度。
    pub(super) fn start_bite(&mut self, target: [u16; 2], now: i32) -> Result<()> {
        self.act_vertical = None;
        self.start_attack_motion(now);
        self.attack_motion.bite = Some((target, 0));
        self.wear_blood_teeth()?;
        if self.direct_bite_actor() {
            if let Some(states)=&mut self.statuses {states.reject_install=true;}
            if self.starfish_actor(){self.native.sounds.push("ZGM_ATTACK");}
            self.native.sounds.push("HOLD");
        }
        if self.attaches_on_contact() {
            if let Some(states) = &mut self.statuses {states.reject_install=true;}
            self.native.sounds.push("HOLD");
            self.state_changed = true;
            self.consumed = true;
            return self.set_extra(1, now, &mut vec![]);
        }
        if self.info.monster_index == 17 {
            self.native.thrown = Some(thrown::Throw::new(target));
        }
        self.state_changed = true;
        self.consumed = true;
        let rolling = matches!(self.state,State::Attack(i) if self.data.skills[i].index==6);
        self.set_extra(if rolling { 6 } else { 0 }, now, &mut vec![])
    }

    /// 8395DD 直接播放松口。85B722 和 82D19A 的后退跳落地才定位到第 1 帧。
    pub(super) fn release_bite(&mut self, now: i32) -> Result<()> {
        if self.tree.is_some() {return self.release_tree(now)}
        if self.info.monster_index == 5005 && self.bite_target_bleeding() {
            self.request_speech(24, Some(1), false);
        }
        self.attack_motion.bite = None;
        self.attack_motion.releasing = true;
        if self.jungle_lugaru() {self.native.sound_groups.push((0x21,None));}
        if self.direct_bite_actor() && let Some(states)=&mut self.statuses {states.reject_install=false;}
        self.attack_motion.attachment = None;
        if self.info.monster_index==1039 {
            self.rebirth.as_mut().unwrap().released=now;
            self.state_changed=true;
            return Ok(());
        }
        if self.attaches_on_contact() {
            if let Some(states) = &mut self.statuses {states.reject_install=false;}
            // 7EED00 在进入 18 时改水平速度，7F03E0 的下次更新走 +67C。
            self.state_changed = true;
            let mut physics = self.attack_physics();
            SetVelocity(&mut physics, 0, if self.right { -200. } else { 200. })?;
            self.attack_motion.axes = Some(physics.axes);
            return Ok(());
        }
        self.state_changed = true;
        // 86B6DA、86B759 与 85C090 共用后退和起跳距离，冰虎的 ETC 1 属于附层。
        if !ice_tiger::family(self.info.monster_index) {
            self.set_extra(1, now, &mut vec![])?;
        }
        if native_rtti::zombie(self.info.monster_index) && self.position[2] > 0. {
            self.act_vertical = Some(0.);
        } else if !native_rtti::zombie(self.info.monster_index) {
            let mut physics = self.attack_physics();
            physics.set_acceleration(2, BASE_GRAVITY + self.reaction.map_adjustment)?;
            SetZVelocityByHeight(&mut physics, 10)?;
            SetVelocity(&mut physics, 0, if self.right { -200. } else { 200. })?;
            self.attack_motion.axes = Some(physics.axes);
        }
        Ok(())
    }

    /// 8381BE、85BCA5、82F206 在每轮动画末尾按目标身份直接提交一次命中，不重扫周围角色。
    pub(super) fn bite_hit(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map:&CNRDMap,
        rules: &DamageRules,
        effects: &mut Vec<HitEffect>,
        now: i32,
    ) -> Result<bool> {
        let Some((target, count)) = self.attack_motion.bite else {
            return Ok(false);
        };
        if self.info.monster_index == 17 {
            return Ok(false);
        }
        if native_rtti::devourer(self.info.monster_index) {
            return self.devourer_bite(party,now,target);
        }
        let local = Some(target) == player.runtime.network_identity;
        if party.controller
            && (if local {
                player.runtime.hp.dead
            } else {
                !party
                    .others
                    .iter()
                    .any(|p| p.runtime.network_identity == Some(target) && !p.runtime.hp.dead)
            })
        {
            self.release_bite(now)?;
            return Ok(true);
        }
        if self.direct_bite_actor() {
            return self.direct_bite(player,party,map,rules,effects,now,target,count);
        }
        if self.tiger_bound() {
            return self.tiger_hit(player, party, rules, effects, now, target, count);
        }
        if !IsEnd(&self.animation) {
            return Ok(false);
        }
        if count >= self.bite_count() {
            return Ok(false);
        }
        let slot = self.attack_motion.extra.context("missing bite body")?;
        let Some(attack) = self.data.attack_motion.bite_attacks.get(&slot) else {
            return Ok(false);
        };
        if party.controller {
            self.champion_actor_hit(player, &mut [], party.others, party.summons, target)?;
        }
        if !local { return Ok(false); }
        let [x, y, z] = self.position();
        let enchant = self.enchanted_attack(attack);
        let attack = enchant.as_ref().unwrap_or(attack);
        let sign = if self.right { 1 } else { -1 };
        let center = match self.info.monster_index {
            5001..=5005 | 5007 | 50000 | 50072 => [x + sign * 15, y, z + 45],
            _ => self
                .bite_position(player.runtime.position(), getJob(&player.skill_environment))
                .map(|x| x as i32),
        };
        let hit = Contact {
            bounds: CollisionBox {
                origin: center.map(|v| v as f32),
                size: [0.; 3],
            },
            direction: HitDirectionContext {
                hit_direction: attack.hit_direction,
                attacker_flags: MONSTER,
                attacker_x: x,
                target_x: GetXPos(&player.runtime),
                attacker_facing: facing(self.right),
                attacker_horizontal_motion: 0,
            }
            .direction(),
            facing: facing(self.right),
            custom: None,
        };
        Self::strike(
            (&self.data, MONSTER, self.attack_stuck_penalty()),
            &self.attack_values(),
            self.identity(),
            self.position(),
            party.equipment_hits,
            player,
            rules,
            attack,
            (count + 1) as usize,
            hit,
            effects,
        )?;
        Ok(false)
    }

    /// 82F0CB 的滚动抓咬为普通次数的三倍。
    fn bite_count(&self) -> i32 {
        if self.direct_bite_actor() && let Some(binding)=&self.attack_motion.attachment {
            return binding.limit;
        }
        self.initial_bite_count()
    }

    /// 82F0CB 的初始上限独立于被抓方随后送来的挣脱次数。
    fn initial_bite_count(&self) -> i32 {
        self.data.attack_motion.bites
            * if self.attack_motion.extra == Some(6) {
                3
            } else {
                1
            }
    }

    /// 8381D7、85BCBD 在主体结束才计次，切到松口后不再把撕咬帧交给普通攻击框消费者。
    fn advance_bite(
        &mut self,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &mut Vec<usize>,
        controller: bool,
    ) -> Result<bool> {
        if let Some((target, count)) = self.attack_motion.bite {
            if IsEnd(&self.animation) {
                let slot = self.attack_motion.extra.context("missing bite body")?;
                let times = self.bite_count();
                if count + 1 >= times {
                    if controller {
                        self.release_bite(now)?;
                    } else {
                        self.attack_motion.bite = Some((target, times));
                    }
                } else {
                    if native_rtti::zombie(self.info.monster_index) {
                        self.native.sounds.push("ZOMBIE_BITE");
                    }
                    self.replay_tiger_bite(now)?;
                    self.attack_motion.bite = Some((target, count + 1));
                    self.set_extra(slot, now, entered)?;
                }
            }
            return Ok(true);
        }
        if self.attack_motion.axes.is_some() {
            if controller {
                self.fly(map, dt)?;
            }
            if self.position[2] <= 0. && self.attack_motion.axes.unwrap()[2].velocity <= 0. {
                self.attack_motion.axes = None;
                // 86B890 的 18 等当前动画结束，ETC 1 并非松口主体。
                if !ice_tiger::family(self.info.monster_index) {
                    self.seek_attack_frame(1, now, entered)?;
                }
            } else if ice_tiger::family(self.info.monster_index) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
