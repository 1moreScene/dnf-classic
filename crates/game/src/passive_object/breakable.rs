//! 610710 工厂、61C110 草地局部判交和 61EB00 地图物件分段耐久。
use crate::global::animation::IsEnd;
use crate::global::attack::GetAttackType;
use crate::global::motion::GetUniformVelocity;
use super::*;
mod devices;
mod monster_sources;
mod dungeon_devices;
mod spiner;
mod seal;
mod contact_devices;
pub(crate) mod plants;
mod field;
pub(crate) use field::choose_snow_targets;
pub use field::{FieldContact, field_object, movement_field};
pub use devices::gate_keeper;
pub(crate) use contact_devices::ChandelierSwitches;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Breakable {
    SealedGateOfHellDungeon,
    MineTrap,
    MinePressure,
    EntangleVineTrigger,
    Chandelier,
    ChandelierWithSwitch,
    ChandelierWithAction,
    ChandelierSwitch,
    HallucinationFlower,
    VehemosWen,
    SpiderSpawn,
    RollingStone,
    Spiner,
    TreeCross,
    DogPost,
    ActiveObserver,
    Victim,
    EventBarrier,
    MobGenerator,
    GarbageCan,
    LightStick,
    StickAttackObject,
    TwistFootHold,
    TwoStoryBox,
    GrenselosBunker,
    SeaGrass,
    DarkFlower,
    BookcaseTrap,
    FreezingLuna,
    CutableGrass,
    Fairy,
    MapObject,
    TreasureBox,
    BlueBallBox,
    VilMarkBox,
    CrystalPillar,
    Fountain,
    SkeletonPile,
    StarfishEgg,
    StarFishEggRequid,
    Bell,
    Bunker,
    DragonHead,
    WindShaker,
    RuneStick,
    RatTower,
    Rats,
}

/// 仅登记已核对构造器和耐久回调的派生类。ACT 物件继续使用自己的 HP 声明。
pub fn breakable(index: u32) -> Option<Breakable> {
    use Breakable::*;
    Some(match index {
        30507 | 30518 | 30519 | 30528 => SealedGateOfHellDungeon,
        // 610710 的两个入口都经 609DB0 创建 CNMineTrap。
        261 | 48063 => MineTrap,
        340 => MinePressure,
        1023 => EntangleVineTrigger,
        268 => Chandelier,
        890 => ChandelierWithSwitch,
        8566 | 8567 | 8573 => ChandelierWithAction,
        889 => ChandelierSwitch,
        1006 | 1007 => HallucinationFlower,
        1071 => VehemosWen,
        819 => SpiderSpawn,
        262..=264 | 1017 | 1018 => RollingStone,
        270 => Spiner,
        804 | 805 | 840 | 843 => TreeCross,
        858 => DogPost,
        1051 => ActiveObserver,
        1064 | 1065 => Victim,
        832 | 833 => EventBarrier,
        837 | 838 => MobGenerator,
        1061 => GarbageCan,
        879 | 880 => LightStick,
        847 | 30504 => StickAttackObject,
        1016 => TwistFootHold,
        1054 => TwoStoryBox,
        1055 => GrenselosBunker,
        258 => SeaGrass,
        799 => DarkFlower,
        8550 => BookcaseTrap,
        817 => FreezingLuna,
        243..=250 => CutableGrass,
        222 | 815 | 830 | 849 => TreasureBox,
        816 | 831 => BlueBallBox,
        834 => VilMarkBox,
        1035 => CrystalPillar,
        240 => Fountain,
        269 | 1020 => WindShaker,
        51324..=51326 => RuneStick,
        30534 => RatTower,
        30529 | 30533 => Rats,
        818 => SkeletonPile,
        1024 => StarfishEgg,
        1031 => StarFishEggRequid,
        1026 => Bell,
        1015 | 8496 => Bunker,
        1036..=1047 => DragonHead,
        221
        | 223..=231
        | 235..=239
        | 300
        | 640..=654
        | 770..=781
        | 792
        | 800
        | 802
        | 803
        | 806..=809
        | 829
        | 826..=828
        | 835..=836
        | 844..=846
        | 848
        | 850..=856
        | 859..=864
        | 884..=888
        | 1000
        | 1021 => MapObject,
        _ => return None,
    })
}

pub(super) struct Definition {
    kind: Breakable,
    plants: Option<Box<plants::Resources>>,
    motions: Vec<Option<AttachedClip>>,
    pub(super) removal: Vec<AttachedClip>,
    particles: [Option<String>; 3],
    last: Option<AttachedClip>,
    heart: Option<AttachedClip>,
    transition: Option<String>,
    movement: Option<Arc<ParticleDocument>>,
    motion_particle: Option<Arc<crate::particle_scene::GraphicSource>>,
}

impl Definition {
    /// 61C380、61F6A0 按槽读取。空字符串不能挤掉后面的声音或动画。
    pub(super) fn load(
        a: &Archive,
        id: u32,
        path: &str,
        d: &PassiveObjectDocument,
    ) -> Result<Option<Self>> {
        let Some(kind) =
            breakable(id).or_else(|| fairy::Fairy::from_index(id).map(|_| Breakable::Fairy))
        else {
            return Ok(None);
        };
        let clip = |s: &String| -> Result<Option<AttachedClip>> {
            if s.is_empty() || a.find(&relative(path, s)?).is_err() {
                return Ok(None);
            }
            Ok(Some(AttachedClip::load(a, path, s, 0, 0)?))
        };
        let mut motions = d.motions.iter().map(clip).collect::<Result<Vec<_>>>()?;
        if kind == Breakable::ActiveObserver {
            // 628887 和 628CF1 的场景动画不在 OBJ 声明中，按原顺序附在攻击动作之后。
            for name in ["DarkCircleEffect", "EyeShineEffect"] {
                motions.push(Some(AttachedClip::load(
                    a,
                    path,
                    &format!("Animation/UNDERFOOT_{name}.ani"),
                    0,
                    0,
                )?));
            }
        }
        // 634A64、634B30 的两项均从 PVF 根目录读取，51F090 使其独立于原物件继续播放。
        let mut removal = Vec::new();
        if kind == Breakable::Victim {
            for name in d.string_data.iter().take(2).filter(|s| !s.is_empty()) {
                let path = name.replace('\\', "/").to_ascii_lowercase();
                if let Some(clip) = ResourceCheck::default().animation(a, &path)? {
                    removal.push(AttachedClip { path, clip, frame: 0, layer: 0 });
                }
            }
        }
        let mut particles = [None, None, None];
        for (i, name) in d
            .string_data
            .iter()
            .take(if kind == Breakable::CutableGrass {
                1
            } else {
                3
            })
            .enumerate()
        {
            if name.to_ascii_lowercase().ends_with(".ptl") {
                let p = relative(path, name)?;
                if a.find(&p).is_ok() {
                    particles[i] = Some(p)
                }
            }
        }
        let last = if matches!(
            kind,
            Breakable::TreasureBox | Breakable::BlueBallBox | Breakable::Fairy
        ) {
            if fairy::Fairy::from_index(id).is_some_and(|f| f.deathmatch()) {
                Some(AttachedClip::load(a, path, "animation/dm_vanish.ani", 0, 0)?)
            } else {
                d.string_data.get(6).map(clip).transpose()?.flatten()
            }
        } else {
            None
        };
        Ok(Some(Self {
            kind,
            plants: plants::Resources::load(a, path, d, kind)?,
            // 6309DF、62616A 的发射器跟随机关动作。运动轨迹与销毁粒子各自独立。
            motion_particle: match id {
                270 => Some("Particle/SpinerBubble.ptl"),
                1037 | 1041 => Some("Particle/FlameThrower.ptl"),
                1045 => Some("Particle/FlameThrowerVertical.ptl"),
                _ => None,
            }
            .map(|file| crate::global::particle::CreateParticleCreater(a, &relative(path, file)?))
            .transpose()?,
            // 6308F8 直接从 PVF 根目录加载，独立于销毁粒子。
            movement: if kind == Breakable::Spiner {
                Some(load_motion(a, "passiveobject/mapobject/trap/particle/spinermovepath.ptl")?)
            } else {
                None
            },
            transition: if matches!(
                kind,
                Breakable::Bunker | Breakable::Bell | Breakable::GrenselosBunker
            ) {
                d.string_data
                    .get(6)
                    .filter(|s| !s.is_empty())
                    .map(|s| relative(path, s))
                    .transpose()?
            } else {
                None
            },
            motions,
            removal,
            particles,
            last,
            heart: if fairy::Fairy::from_index(id).is_some_and(|f| f.deathmatch()) {
                Some(AttachedClip::load(a, path, "animation/dm_floor_vanish.ani", 0, 0)?)
            } else if kind == Breakable::Fairy {
                d.string_data.get(7).map(clip).transpose()?.flatten()
            } else {
                None
            },
        }))
    }
}

#[derive(Default)]
pub(super) struct Stage {
    pub(super) native: super::map_native::State,
    pub(super) mechanism: dungeon_devices::Mechanism,
    pub(super) hits: i32,
    returning: bool,
    damaged: bool,
    device: devices::Device,
    summons: monster_sources::Source,
    ringing: bool,
    has_box_monsters: bool,
    initial_height: i32,
    pub(super) bell: bool,
    // 624F39 独立于普通附层，随本实例登记和释放。
    pub(super) cover: Option<Box<AttachedAnimation>>,
    bending: Option<(Key, bool)>,
    pub(super) trap: Option<(u32, i32, Option<AttachedClip>)>,
    pub(super) warning_until: Option<i32>,
    pub(super) warning: Option<([i32; 3], AttachedAnimation)>,
    pub(super) expected: Option<crate::action::Create>,
    pub(super) pending: bool,
    pub(super) tower_hits: i32,
    pub(super) rat_reset: i32,
    /// 6207B3 的 +945 必须保留到实例回收，不能随本帧待领事件一起清空。
    pub(super) released: bool,
    pub(super) last: Option<AttachedAnimation>,
    pub(super) heart: Option<AttachedAnimation>,
    pub(super) looping: bool,
    pub(super) plant_attack: bool,
    pub(super) fairy_hint: Option<i32>,
    field: field::FieldState,
}

impl ObjectDefinition {
    /// 493BCE 转换失败时 493BFA 用同一 OBJ 构造 CNMapObject，保留原 ACT、HP 与销毁声明。
    pub fn load_map(archive: &Archive, index: u32, special: bool) -> Result<Self> {
        let mut definition = Self::load(archive, index)?;
        // 特殊行里的 CNSwamp 走 60ABD0，已经派生自 CNMapObject。
        definition.map_fallback =
            special && definition.breakable.is_none() && !field::swamp_object(index);
        Ok(definition)
    }

    /// 43EEC0 读 +7F8。4AC22D 初始化为 2，49C213 → 61F31A 将 CNMapObject 改成 3。
    pub(super) fn first_custom_state(&self) -> u8 {
        if self.map_fallback || self.breakable.as_ref().is_some_and(|d| d.kind == Breakable::MapObject) {
            3
        } else {
            2
        }
    }

    /// 61F816 同时写入当前值和上限，保持脚本原始 [hp max] 独立可查。
    pub fn durability(&self) -> Option<i32> {
        use Breakable::*;
        let Some(def) = &self.breakable else { return self.document.hp_max };
        let slot = match def.kind {
            ChandelierSwitch => return self.document.int_data.get(2)?.checked_mul(2),
            MineTrap | MinePressure | EntangleVineTrigger | Chandelier | ChandelierWithSwitch
            | ChandelierWithAction | HallucinationFlower | VehemosWen => return None,
            StarfishEgg | Spiner | TreeCross | DogPost | ActiveObserver | TwistFootHold => 0,
            Victim => 1,
            RollingStone => 5,
            DragonHead | Bunker | TwoStoryBox | GrenselosBunker => 7,
            WindShaker => return Some(999_999_999),
            CutableGrass | Fairy | SeaGrass | DarkFlower | BookcaseTrap => return self.document.hp_max,
            _ => 6,
        };
        self.document.int_data.get(slot).copied()
    }
}

impl PassiveObject {
    /// 630C9A 只取所属地下城，不能由 MAP 编号、机关种类或主机身份推断。
    pub fn bind_map_dungeon(&mut self, dungeon: Option<u16>) {
        self.stage.mechanism.water_bubbles = crate::dungeon::water_bubbles(dungeon);
    }

    /// +0C 重启本次动作的发射器。换动作时统一停止后续发射，场景内的粒子各自运动至结束。
    fn start_map_emitter(&mut self, point: [i32; 3], now: i32) -> Result<()> {
        let source = self.definition.breakable.as_ref()
            .and_then(|d| d.motion_particle.as_ref()).context("missing MAP emitter")?;
        crate::global::particle::AddParticleObject(crate::particle_scene::MotionEmitter::new(source, point, 1., now), &mut self.motion_emitters);
        Ok(())
    }

    /// 625FE0 取 +F0 的物体高度乘以 D156D4，叠加到物体的当前 Z 后取整。
    pub(super) fn destroy_particle_offset(&self) -> [i32; 3] {
        if self.kind() == Some(Breakable::DragonHead) {
            [0, 0, (self.stage.initial_height as f32 * 0.8) as i32]
        } else {
            [0; 3]
        }
    }

    /// 61BDB0 用主体初始高度判交，62A19C 只在 +91C 有绑定怪物时追加惊叫声。
    pub fn bind_map_geometry(
        &mut self,
        height: i32,
        contents: Option<&crate::dungeon::buildings::Contents>,
    ) {
        self.stage.initial_height = height;
        if self.width.is_some() {
            self.passage.register_instance();
        }
        self.stage.has_box_monsters = contents.is_some_and(|c| !c.monsters.is_empty());
    }

    /// 61E876 直接产生精灵，其余使用 61FC86 取预警动画长度。
    pub fn bind_trap(&mut self, pvf: &Archive, index: u32, level: i32) -> Result<()> {
        let warning = if fairy::Fairy::from_index(index).is_some() {
            None
        } else {
            Some(AttachedClip::load(
                pvf,
                "common/commoneffect/animation/trapexclamation.ani",
                "trapexclamation.ani",
                0,
                0,
            )?)
        };
        self.stage.trap = Some((index, level, warning));
        Ok(())
    }

    /// 620520 的状态二只负责显示警告，已显示的警告不再重新计时。
    pub(super) fn trap_warning(&mut self, now: i32) -> Result<()> {
        if self.stage.warning_until.is_some() {
            return Ok(());
        }
        let Some((_, _, Some(warning))) = &self.stage.trap else {
            anyhow::bail!("unbound map warning")
        };
        let mut pos = self.position();
        pos[2] += self
            .damage_boxes()
            .iter()
            .map(|b| b[2] + b[5])
            .max()
            .unwrap_or_default();
        self.stage.warning_until = Some(now.wrapping_add(warning.clip.duration_ms()));
        self.stage.warning = Some((pos, warning.start(now, 0.)?));
        self.damage_box_enabled = false;
        Ok(())
    }

    /// 61E8AA 与 61FD66 的无 PTL 创建，副本只登记等待项，交给原席位的 15 收包表。
    fn spawn_trap(&mut self) {
        let Some((index, level, _)) = self.stage.trap.take() else {
            return;
        };
        self.map_child(
            index,
            level,
            self.position(),
            String::new(),
            dnf_protocol::peer::ObjectDirection::Neutral,
        );
    }

    /// 4FA3A0 与移动创建共用父对象身份。副本只登记期待项，实际运动参数取自创建包。
    pub(in crate::passive_object) fn map_child(
        &mut self,
        index: u32,
        level: i32,
        position: [i32; 3],
        particle: String,
        direction: dnf_protocol::peer::ObjectDirection,
    ) {
        let request = self.map_request(index, level, position, particle, direction);
        if self.remote {
            self.stage.expected = Some(request);
        } else {
            self.outputs.push((self.id, self.position(), self.motion.right, Command::Create(request)));
        }
    }

    /// 普通创建和预警创建共享 MAP 来源、位置和控制席位的登记。
    fn map_request(&self, index:u32, level:i32, position:[i32;3], particle:String, direction:dnf_protocol::peer::ObjectDirection) -> crate::action::Create {
        crate::action::Create {
            parent: self.peer_id,
            controller: self.peer_id,
            master: Some(self.candidate().key),
            target_team: false,
            index,
            level,
            position,
            coordinates: None,
            particle,
            base_position: false,
            warning: None,
            warning_parameters: None,
            creator_right: self.motion.right,
            no_effect: false,
            choices: vec![],
            object_z: false,
            map_position: true,
            my_direction: false,
            direction: Some(direction),
        }
    }

    /// 61FD21 到达预警长度后释放陷阱、播放破坏反馈、移除宿主。
    pub(super) fn advance_trap(&mut self, now: i32) -> Result<()> {
        if !self.dead && self.fairy().is_some_and(|f| f.deathmatch()) {
            let data = &self.definition.document.int_data;
            let phase = now.wrapping_sub(self.motion.spawn.at) as f32 * std::f32::consts::TAU / data[7] as f32;
            self.motion.position[2] = self.motion.spawn.position[2] + (crate::global::math::Sin(phase) * data[8] as f32).trunc();
        }
        if let Some(at) = self.stage.fairy_hint
            && now.wrapping_sub(at) >= 0
        {
            self.stage.fairy_hint = Some(now.wrapping_add(10000));
        }
        if self.stage.ringing && !self.dead && self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
            self.stage.ringing = false;
            if self.stage.hits >= self.definition.document.int_data[7] {
                self.transition_particle();
                self.class_sound("BREAK_BELL");
                self.switch_map_motion(Some(5), now)?;
                self.damage_box_enabled = false;
                self.stage.pending = true;
            } else {
                self.switch_map_motion(None, now)?;
            }
            self.attach_slots(now, &[(2, 0)])?;
        }
        if self.stage.returning && !self.dead && self.animation.as_ref().is_some_and(|a| IsEnd(a)) {
            if self.kind() == Some(Breakable::Bunker) {
                self.bunker_motion(now, false)?;
            } else {
                self.switch_map_motion(None, now)?;
            }
        }
        if !self.dead {
            self.advance_contact_device(now)?;
        }
        if !self.dead
            && !self.remote
            && self
                .stage
                .warning_until
                .is_some_and(|t| now.wrapping_sub(t) >= 0)
        {
            self.spawn_trap();
            self.destroy()?;
        }
        Ok(())
    }
    /// 61C498 对 PASS ALL 在更新期间临时打开受击框，使用来源自己的历史。
    pub fn local_grass(&self) -> bool {
        self.definition
            .breakable
            .as_ref()
            .is_some_and(|d| d.kind == Breakable::CutableGrass)
            && crate::world::PassType::from_script(self.pass_type.as_deref())
                == crate::world::PassType::PassAll
    }

    /// 61BF10 与 61EAA0 使用同一预读动画，切换时只重置本实例时钟。
    pub(super) fn switch_map_motion(&mut self, slot: Option<usize>, now: i32) -> Result<()> {
        let d = &self.definition;
        let (path, clip) = if let Some(i) = slot {
            let Some(Some(m)) = d.breakable.as_ref().and_then(|b| b.motions.get(i)) else {
                return Ok(());
            };
            (m.path.clone(), Some(m.clip.clone()))
        } else {
            (d.basic.path.clone(), d.basic.clip.clone())
        };
        // 61FCB6 在临时受击动作结束后恢复基本动作，草的左右倾倒由接触者控制。
        self.stage.returning = slot == Some(1) && !self.local_grass();
        self.install_motion(path, clip, now)
    }

    /// 61BDB0 先保留相交中的原对象，再依房间次序取活动对象；横向速度为零时检查纵向。
    pub(super) fn bend_grass(&mut self, now: i32, bodies: &[MovementBody]) -> Result<()> {
        if !self.local_grass() || self.stage.hits != 0 || self.dead {
            return Ok(());
        }
        let foot = self.footprint();
        let height = self.stage.initial_height;
        let direction = |body: &MovementBody| {
            if body.pass.is_some() || body.foot.position[2] > height || !foot.overlaps(&body.foot) {
                return None;
            }
            let actor = self.scene.iter().find(|c| c.key == body.key && c.alive)?;
            let [x, y, _] = actor.velocity?;
            (x != 0. || y != 0.).then_some((body.key, if x == 0. { actor.right } else { x > 0. }))
        };
        let next = self
            .stage
            .bending
            .and_then(|(key, _)| bodies.iter().find(|b| b.key == key).and_then(direction))
            .or_else(|| bodies.iter().find_map(direction));
        if next.map(|v| v.1) != self.stage.bending.map(|v| v.1) {
            self.switch_map_motion(next.map(|(_, right)| 1 + usize::from(right)), now)?;
        }
        self.stage.bending = next;
        Ok(())
    }

    /// 5F1A20 在普通受击前追加物件声音，6257E0 移去水晶柱的发光附件。
    pub(crate) fn map_contact(
        &mut self,
        stuck: bool,
        positive: bool,
        source_x: i32,
        now: i32,
    ) -> Result<bool> {
        let Some(d) = self.definition.breakable.as_ref() else {
            return Ok(false);
        };
        let kind = d.kind;
        if self.mechanism_contact(kind, stuck, positive, source_x, now)? {
            return Ok(true);
        }
        match kind {
            Breakable::Fountain => {
                self.stage.hits += 1;
                let data = &self.definition.document.int_data;
                if self.stage.hits >= data[8] {
                    self.switch_map_motion(Some(1), now)?;
                    self.stage.returning = false;
                    self.damage_box_enabled = false;
                } else if self.stage.hits == data[7] {
                    self.release_map(now)?;
                    self.stop_object_loop();
                    self.map_feedback(2);
                    self.switch_map_motion(Some(0), now)?;
                    self.attach_slots(now, &[(4, 300)])?;
                }
                if positive {
                    self.map_feedback(1);
                }
                return Ok(true);
            }
            Breakable::SkeletonPile => {
                if self.stage.hits < 5 {
                    let [x, y, z] = self.position();
                    self.map_child(
                        30095,
                        0,
                        [x, y + 4, z + 40],
                        "monster/ghoul/particle/ghoulthrowerskull.ptl".into(),
                        // 62F41B、62F44C 同横坐标时明确发送 4，不能省成布尔朝向。
                        match source_x.cmp(&x) {
                            std::cmp::Ordering::Less => dnf_protocol::peer::ObjectDirection::Right,
                            std::cmp::Ordering::Equal => dnf_protocol::peer::ObjectDirection::Neutral,
                            std::cmp::Ordering::Greater => dnf_protocol::peer::ObjectDirection::Left,
                        },
                    );
                    self.stage.hits += 1;
                    if self.stage.hits == 5 {
                        self.attached.clear();
                    }
                } else if !self.remote {
                    self.destroy()?;
                }
                return Ok(true);
            }
            Breakable::Bell => {
                if positive
                    && !self.stage.ringing
                    && self.stage.hits < self.definition.document.int_data[7]
                {
                    self.stage.hits += 1;
                    self.stage.ringing = true;
                    self.stage.bell = true;
                    self.switch_map_motion(Some(3), now)?;
                    self.attach_slots(now, &[(2, 0), (4, 100)])?;
                    self.class_sound("HIT_BELL");
                }
                return Ok(true);
            }
            Breakable::VilMarkBox if !stuck => self.class_sound("WASTE_BOX_HIT"),
            Breakable::CrystalPillar => self.attached.clear(),
            _ => {}
        }
        if positive {
            self.map_feedback(1);
        }
        Ok(false)
    }

    /// 61CDC5、623E00、62EF30 初始化 +B4 为 221h。暗花和海草在最后一次切断后退回 21h。
    pub(crate) fn active_trap(&self) -> bool {
        self.is_chandelier_switch()
            || self.kind() == Some(Breakable::DarkFlower) && self.stage.hits == 0
            || self.kind() == Some(Breakable::SeaGrass) && self.stage.hits < 3
    }

    /// 849970 和 6244E0 都按原类匹配开关，不以 [trap] 或动作名推断。
    pub(crate) fn is_chandelier_switch(&self) -> bool {
        self.kind() == Some(Breakable::ChandelierSwitch)
    }

    /// 61CC3F 恢复分支跳过 61CC44 的破碎粒子，仍执行移除附层和声音。
    pub(crate) fn consume_flower(&mut self) {
        self.stage.hits += 1;
        self.damage_box_enabled=false;
        self.attached.clear();
        let sound=self.definition.document.string_data[1].clone();
        self.class_sound(&sound);
    }

    /// 独立计次机关没有常规 HP 的下限门。
    pub(crate) fn map_target(&self) -> bool {
        self.damage_box_enabled
            && (self.is_explosive_oil() || self.hp.is_some_and(|v| v > 0)
                || self.kind() == Some(Breakable::SealedGateOfHellDungeon)
                    && self.stage.mechanism.cycle == 1
                || self.contact_only())
    }

    /// 派生回调只使用同一工厂安装的类型。
    fn kind(&self) -> Option<Breakable> {
        self.definition.breakable.as_ref().map(|d| d.kind)
    }
    /// 5EE230登记CNStickAttackObject，耐久、61EB00分段及释放仍复用已有基类消费者。
    pub(crate) fn stick_attack_object(&self)->bool {self.kind()==Some(Breakable::StickAttackObject)}
    /// 61F0E0在目标+274直接跳过攻击类型一的基类回调；13仍完成其余五回调。
    pub(crate) fn accepts_object_damage_callback(&self, attack: &AttackInfo) -> bool {
        !self.stick_attack_object() || GetAttackType(attack) != 1
    }

    /// 629930 以副本等级在两个端点之间插值，耐久写回和收包校验共用上限。
    pub(super) fn max_durability(&self) -> Option<i32> {
        if let Some(hp)=self.priest_hp() {return Some(hp);}
        if self.definition.index==22252{return self.g_max_hp();}
        if let Some(max) = self.factory_hp() { return Some(max); }
        if let Some(max) = self.device_hp() {return Some(max);}
        if let Some(max) = self.deflect_hp() { return Some(max); }
        if let Some(max) = self.wall_hp() { return Some(max); }
        if let Some(max) = self.nen_guard_durability() { return Some(max); }
        if self.definition.index==267 {return self.cage_max();}
        if let Some(max)=self.generator_durability().or_else(||self.vapor_max_durability()).or_else(||self.overgrowth_max_durability()).or_else(||self.darksteel_max_durability()) {return Some(max);}
        if self.kind() == Some(Breakable::SealedGateOfHellDungeon) {
            return self
                .stage
                .mechanism
                .seal_hp
                .or_else(|| self.definition.durability());
        }
        if self.kind() == Some(Breakable::RollingStone) {
            return Some(crate::numeric::truncate_i32(self.stone_parameter(5)));
        }
        if matches!(
            self.kind(),
            Some(Breakable::Bunker | Breakable::GrenselosBunker)
        ) {
            let data = &self.definition.document.int_data;
            return Some(GetUniformVelocity(
                data[7] as f32,
                data[8] as f32,
                self.level,
                99,
            ));
        }
        self.definition.durability()
    }

    /// 62A010、623380 的独立切换粒子不占用基础破坏槽。
    fn transition_particle(&mut self) {
        if let Some(path) = self
            .definition
            .breakable
            .as_ref()
            .and_then(|d| d.transition.as_ref())
        {
            self.outputs.push((
                self.id,
                self.position(),
                true,
                Command::Particle(path.clone(), [0; 3]),
            ));
        }
    }

    /// 629E30 与 629D40 分别装配待机和受击动作。底层草地在两种状态下都保留。
    fn bunker_motion(&mut self, now: i32, hit: bool) -> Result<()> {
        let (body, door, flag) = match (self.stage.damaged, hit) {
            (false, false) => (2, 7, 12),
            (false, true) => (3, 8, 13),
            (true, false) => (4, 10, 14),
            (true, true) => (5, 11, 15),
        };
        self.switch_map_motion(Some(body), now)?;
        self.stage.returning = hit;
        self.attach_slots(
            now,
            &[
                (door, 100),
                (flag, 100),
                (16 + usize::from(hit), 100),
                (18, 200),
            ],
        )
    }

    /// 62F530 的偏移只作用于骨堆上的头骨层。
    pub fn map_layer_position(&self, layer: i32) -> [i32; 3] {
        let mut pos = self.position();
        if self.kind() == Some(Breakable::SkeletonPile) && layer == 100 {
            pos[0] -= 4;
            pos[2] += 40;
        }
        pos
    }

    /// 6257B0 与 61E920 在创建时安装附加动画，主体和附件分别计时。
    pub(super) fn start_map_attachments(&mut self, now: i32) -> Result<()> {
        self.start_rune(now)?;
        self.start_native_map(now)?;
        self.start_field(now)?;
        let Some(_) = &self.definition.breakable else {
            return Ok(());
        };
        // 61F230将原基础状态置三，30504没有特殊初始警告或主体重写。
        if self.stick_attack_object() {self.received_state=Some(3);}
        if let Some(fairy) = self.fairy() {
            if fairy.deathmatch() {
                self.damage_box_enabled = false;
                self.attach_slots(now, &[(0, 1)])?;
                self.stage.fairy_hint = Some(now);
                return Ok(());
            }
            self.motion.position[2] =
                self.definition.document.floating_height.unwrap_or_default() as f32;
            self.damage_box_enabled = false;
            self.attach_slots(
                now,
                if fairy.group {
                    &[(0, 100), (1, 200)]
                } else {
                    &[(0, 100)]
                },
            )?;
            self.stage.fairy_hint = Some(now.wrapping_add(1000));
            self.start_object_loop("TINGKERBELL_FLOAT_LOOP");
            return Ok(());
        }
        if matches!(
            self.kind(),
            Some(
                Breakable::Bunker
                    | Breakable::Bell
                    | Breakable::SkeletonPile
                    | Breakable::StarfishEgg
                    | Breakable::DragonHead
                    | Breakable::Fairy
            )
        ) {
            self.team = Some(100);
        }
        self.stage.device.last = now;
        self.init_monster_source(now);
        self.start_mechanism(now)?;
        self.start_contact_device(now)?;
        match self.kind() {
            Some(Breakable::StarfishEgg) => self.start_object_loop("WRIGGLE_SLOW_LOOP"),
            Some(Breakable::Bunker) => {
                ensure!(
                    self.definition.document.int_data.len() >= 11,
                    "incomplete bunker data"
                );
                self.hp = self.max_durability();
                return self.bunker_motion(now, false);
            }
            Some(Breakable::Fountain) => {
                ensure!(
                    self.definition.document.int_data.len() >= 9,
                    "incomplete fountain data"
                );
                self.start_object_loop("FOUNTAIN_FLOW_LOOP");
            }
            Some(Breakable::Bell) => ensure!(
                self.definition.document.int_data.len() >= 8,
                "incomplete bell data"
            ),
            Some(Breakable::DragonHead) => {
                let required = match self.definition.index {
                    1039 | 1043 | 1047 => 14,
                    1038 | 1042 | 1046 => 11,
                    _ => 9,
                };
                ensure!(
                    self.definition.document.int_data.len() >= required,
                    "incomplete dragon data"
                );
                self.attack_enabled = false;
                self.motion.right = !self
                    .definition
                    .document
                    .string_data
                    .get(6)
                    .is_some_and(|s| s == "Left");
            }
            _ => {}
        }
        let slots: &[(usize, i32)] = match self.definition.index {
            51324..=51326 => &[(0,-10),(1,-20)],
            30534 => &[(0,-100),(1,-200)],
            240 => &[(2, 100), (3, 200)],
            258 => &[(3, 100)],
            // 629750 经 +108 移除旧的第零槽，再经 +104 挂到第 100 层。
            817 => &[(0, 100)],
            818 => &[(0, 100)],
            1026 => &[(2, 0)],
            1035 => &[(1, 100)],
            851 => &[(2, -1), (3, 1)],
            _ => &[],
        };
        self.attach_slots(now, slots)?;
        self.tint_rune();
        Ok(())
    }

    /// 636210、6392B0 的独立附件共用装载表，层次与槽号分别指定。
    fn attach_slots(&mut self, now: i32, slots: &[(usize, i32)]) -> Result<()> {
        let Some(d) = &self.definition.breakable else {
            return Ok(());
        };
        for &(slot, layer) in slots {
            if let Some(Some(clip)) = d.motions.get(slot) {
                let mut animation = clip.start(now, 0.)?;
                animation.layer = layer;
                self.attached.push(animation);
            }
        }
        Ok(())
    }

    /// 638590 在原对象销毁前把两层动画交给场景持有，重复收包不会再次消费。
    pub(super) fn absorb_fairy(&mut self, now: i32) -> Result<Option<fairy::Fairy>> {
        let Some(fairy) = self.fairy().filter(|_| !self.dead && self.stage.hits == 0) else {
            return Ok(None);
        };
        let d = self.definition.breakable.as_ref().unwrap();
        self.stage.last = d.last.as_ref().map(|c| c.start(now, 0.)).transpose()?;
        if fairy.group || fairy.deathmatch() {
            self.stage.heart = d.heart.as_ref().map(|c| c.start(now, 0.)).transpose()?;
        }
        self.stage.hits = 1;
        self.attack_enabled = false;
        self.stop_object_loop();
        self.class_sound(fairy.sound());
        self.destroy()?;
        Ok(Some(fairy))
    }

    /// 6360E0 和 639220 的循环音绑定当前实例，切换动作不重新开始。
    pub(super) fn start_object_loop(&mut self, name: &str) {
        self.stage.looping = true;
        self.class_sound(name);
    }

    /// 吸收、耗尽与直接销毁共用同一个停止标记。
    pub(super) fn stop_object_loop(&mut self) {
        if std::mem::take(&mut self.stage.looping) {
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::StopSound,
            ));
        }
    }

    /// 61BF80、61EF80、61EE50 仅从当前 OBJ 的声明位置提交非空资源。
    pub(crate) fn map_feedback(&mut self, slot: usize) {
        let Some(d) = &self.definition.breakable else {
            return;
        };
        let grass = d.kind == Breakable::CutableGrass;
        if let Some(path) = &d.particles[slot] {
            let data = &self.definition.document.int_data;
            let offset = if grass {
                [0, 0, data.first().copied().unwrap_or_default()]
            } else if let Some(&[x, y, z]) = data.get(3..6) {
                [x, y, z]
            } else {
                [0; 3]
            };
            self.outputs.push((
                self.id,
                self.position(),
                true,
                Command::Particle(path.clone(), offset),
            ));
        }
        let sounds = if grass { 1..3 } else { 3 + slot..4 + slot };
        for i in sounds {
            if let Some(name) = self
                .definition
                .document
                .string_data
                .get(i)
                .filter(|s| !s.is_empty())
            {
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::Sound(name.clone()),
                ));
            }
        }
    }

    /// 61C28C 在查历史前读 ATK +17C。这里不产生普通受击包、停顿、贯穿或耐久数字。
    pub(crate) fn can_cut(&self, blood: bool) -> bool {
        !self.dead
            && self.local_grass()
            && (blood || self.definition.document.int_data.get(1) != Some(&1))
    }

    /// 5EE150 与 61BEF0 共享次数，首段只有存在残留动画时才会保留。
    pub(crate) fn cut_grass(&mut self, now: i32) -> Result<()> {
        self.stage.hits += 1;
        self.stage.bending = None;
        self.map_feedback(0);
        if self.stage.hits == 1
            && self
                .definition
                .breakable
                .as_ref()
                .is_some_and(|b| b.motions.first().is_some_and(Option::is_some))
        {
            self.switch_map_motion(Some(0), now)?;
        } else {
            self.stage.hits = 2;
            self.destroy()?;
        }
        Ok(())
    }

    /// 61C710 在其他席位先移除时仅补一次碎片和声音。
    pub(super) fn remove_grass(&mut self) {
        // 61C80E 在实际移除时才消耗绑定，第一次割倒仍可保留残留动作。
        if self.local_grass() {
            self.stage.pending = true;
        }
        if self.local_grass() && self.stage.hits < 2 {
            self.map_feedback(0);
            self.stage.hits = 2;
        }
    }

    /// 625750 水晶柱只在伤害参数为正时调用基类，额外声音来自第 5 槽。
    pub(super) fn crystal_state(&mut self, value: i32) -> bool {
        if !self
            .definition
            .breakable
            .as_ref()
            .is_some_and(|d| d.kind == Breakable::CrystalPillar)
        {
            return false;
        }
        if let Some(tag) = self
            .definition
            .document
            .string_data
            .get(5)
            .filter(|s| !s.is_empty())
        {
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::Sound(tag.clone()),
            ));
        }
        value <= 0
    }

    /// 6207B0 在同一段只提交一次绑定。返回真时宿主需等预警完毕再移除。
    pub(super) fn release_map(&mut self, now: i32) -> Result<bool> {
        self.stage.released = true;
        self.stage.pending = true;
        if !self.stage.trap.as_ref().is_some_and(|t| t.2.is_some()) {
            self.spawn_trap();
            return Ok(false);
        }
        if !self.remote
            && let Some([network_id, object_id]) = self.peer_id
        {
            self.messages.push(
                dnf_protocol::peer::ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state: 2,
                    arguments: vec![],
                })
                .message()?,
            );
        }
        self.trap_warning(now)?;
        if self.remote {
            self.spawn_trap();
        }
        Ok(true)
    }

    /// 61EB00 每耗尽一段恢复 HP。掉落、动作切换和最终移除使用三个独立参数。
    pub(super) fn map_damage_state(&mut self, hp: i32, max: i32, now: i32) -> Result<()> {
        if self.mechanism_damage(hp, max, now)? {
            return Ok(());
        }
        match self.kind() {
            Some(Breakable::StarfishEgg) => {
                if hp <= 0 {
                    self.burst_egg(now)?;
                }
                return Ok(());
            }
            Some(Breakable::DragonHead) => {
                // 626398 即使尚未达到破损阈值，受击也会让控制端结束正在喷火的状态 3。
                if self.stage.device.active && !self.remote {
                    self.device_state(0, vec![], now)?;
                }
                if !self.stage.damaged && hp <= self.definition.document.int_data[8] {
                    self.stage.damaged = true;
                    self.attack_enabled = false;
                    self.stage.device.active = false;
                    self.switch_map_motion(Some(0), now)?;
                    self.emit_destroy_particle()?;
                    self.map_feedback(2);
                }
                if hp <= 0 {
                    if !self.remote {
                        self.map_feedback(2);
                    }
                    self.release_map(now)?;
                    self.destroy()?;
                }
                return Ok(());
            }
            Some(Breakable::Bunker) => {
                self.class_sound("BUNKER_HIT");
                self.stage.device.active = false;
                if hp <= 0 {
                    self.class_sound("BUNKER_BREAK");
                    if self.stage.has_box_monsters {
                        self.class_sound("GBN_FRIGHT");
                    }
                    self.release_map(now)?;
                    self.destroy()?;
                } else {
                    if !self.stage.damaged && hp < max / 2 {
                        self.stage.damaged = true;
                        self.transition_particle();
                    }
                    self.bunker_motion(now, true)?;
                }
                return Ok(());
            }
            Some(Breakable::Fountain | Breakable::SkeletonPile | Breakable::Bell) => return Ok(()),
            _ => {}
        }
        let [release, limit, remove, ..] = self.definition.document.int_data[..] else {
            return Ok(());
        };
        if hp <= 0 && self.stage.hits < limit {
            self.stage.hits += 1;
            self.hp = Some(max);
            if self.stage.hits == release {
                if self.release_map(now)? {
                    return Ok(());
                }
                self.switch_map_motion(Some(0), now)?;
            }
        } else {
            self.switch_map_motion(Some(1), now)?;
        }
        if self.stage.hits >= limit && remove != 0 {
            if let Some(last) = &self.definition.breakable.as_ref().unwrap().last {
                self.stage.last = Some(last.start(now, 0.)?);
            }
            self.map_feedback(2);
            self.destroy()?;
        }
        Ok(())
    }
}

impl ObjectWorld {
    /// 623150 的广播与动画结束后的物品释放是两个不同时间点。
    pub fn take_bells(&mut self) -> Vec<(i32, [i32; 3])> {
        // take_map_releases 已收集同一批受击输出，不再逐物件扫描。
        std::mem::take(&mut self.bells)
    }

    /// 收取达到释放阶段的 MAP 身份；宿主即使在当前帧移除也不能丢失绑定。
    pub fn take_map_releases(&mut self) -> Vec<Identity> {
        self.collect_outputs();
        std::mem::take(&mut self.map_releases)
    }
}

/// 使用原始建筑目标逐一验证控制端销毁和队员收到重复销毁包都只产生一次任务事件。
#[test]
fn quest_building_destroy() -> Result<()> {
    use dnf_protocol::peer::MAP_OBJECT_NETWORK;
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for index in [815,818,819,8333,8500,8824] {
        let template=std::sync::Arc::new(ObjectDefinition::load(&pvf,index)
            .with_context(||format!("quest object {index}"))?);
        for remote in [false,true] {
            let mut world=ObjectWorld::default();
            world.create_stationary(template.clone(),[300,200,0],true,6,0,(MAP_OBJECT_NETWORK,Some(9)))?;
            world.install_map_control(Vec::new().into(),remote);
            let id=world.instances[0].peer_id.context("missing map instance")?;
            for _ in 0..2 {
                if remote {world.receive_destroy(id)?;} else {world.instances[0].destroy()?;}
            }
            world.advance_on_map(1,[0;3],true,None)?;
            world.advance_on_map(2,[0;3],true,None)?;
            assert_eq!(world.destroyed_map_objects,[index]);
        }
    }
    Ok(())
}

/// 校验原始模板表与延迟分支。在警告结束前不可二次消耗耐久或提前创建。
#[test]
fn breakable_warning() -> Result<()> {
    use dnf_protocol::peer::{MAP_OBJECT_NETWORK, SET_STATE};
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut world = ObjectWorld::default();
    let identity = (MAP_OBJECT_NETWORK, Some(9));
    world.create_stationary(
        ObjectDefinition::load(&pvf, 221)?.into(),
        [180, 60, 0],
        true,
        0,
        0,
        identity,
    )?;
    let o = &mut world.instances[0];
    o.bind_trap(&pvf, 40002, 1)?;
    o.damage(1, true, 1)?;
    let until = o.stage.warning_until.context("missing warning")?;
    assert!(until > 1 && !o.dead && o.damage_boxes().is_empty());
    o.damage(1, true, 1)?;
    let states = world
        .take_messages()
        .into_iter()
        .filter(|p| p.opcode == SET_STATE)
        .map(|p| Ok(SetStatePacket::decode_body(&p.body)?.state))
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(states, [1, 2]);
    assert_eq!(world.take_map_releases().len(), 1);
    world.advance_on_map(until - 1, [0; 3], true, None)?;
    assert_eq!(world.instances.len(), 1);
    assert!(
        !world
            .outputs
            .iter()
            .any(|o| matches!(o.3, Command::Create(_)))
    );
    world.advance_on_map(until, [0; 3], true, None)?;
    assert!(world.instances.is_empty());
    assert!(world.take_map_releases().is_empty());
    let mut actor = ObjectWorld::default();
    actor.install_scene([0x111, 11], false, Arc::from([]));
    world.route_map_children(0, &mut actor);
    crate::particle_scene::ParticleScene::default().advance(&pvf, &mut actor, until)?;
    assert_eq!(actor.instances.len(), 1);
    assert_eq!(actor.instances[0].definition.index, 40002);
    Ok(())
}

/// 固定同一时钟走计次、动作结束、破损、移除和投射物创建，使用原始 OBJ 和 PTL。
#[test]
fn breakable_mechanisms() -> Result<()> {
    use dnf_protocol::peer::MAP_OBJECT_NETWORK;
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for index in [
        240, 818, 1026, 1015, 8496, 1036, 1037, 1038, 1039, 1040, 1041, 1042, 1043, 1044, 1045,
        1046, 1047,
    ] {
        let mut world = ObjectWorld::default();
        let definition =
            ObjectDefinition::load(&pvf, index).with_context(|| format!("object {index}"))?;
        world.create_stationary(
            definition.into(),
            [300, 200, 0],
            true,
            6,
            0,
            (MAP_OBJECT_NETWORK, Some(9)),
        )?;
        let o = &mut world.instances[0];
        assert!(!o.damage_boxes().is_empty(), "missing damage boxes {index}");
        match index {
            240 => {
                for n in 1..=6 {
                    assert!(o.map_contact(false, true, 200, n)?);
                    assert_eq!(std::mem::take(&mut o.stage.pending), n == 3);
                    assert_eq!(
                        o.attached.len(),
                        if n < 3 {
                            2
                        } else if n < 6 {
                            1
                        } else {
                            0
                        }
                    );
                }
                assert!(!o.map_target() && !o.dead);
            }
            818 => {
                for n in 1..=6 {
                    o.map_contact(false, true, 200, n)?;
                    assert_eq!(o.dead, n == 6);
                }
                let mut actor = ObjectWorld::default();
                actor.install_scene([0x111, 11], false, Arc::from([]));
                world.route_map_children(0, &mut actor);
                crate::particle_scene::ParticleScene::default().advance(&pvf, &mut actor, 6)?;
                assert_eq!(actor.instances.len(), 5);
                assert!(
                    actor
                        .instances
                        .iter()
                        .all(|o| o.definition.index == 30095 && o.particle.is_some())
                );
            }
            1026 => {
                o.map_contact(false, false, 200, 0)?;
                assert_eq!(o.stage.hits, 0);
                for i in 1..=3 {
                    let now = i * 10000;
                    o.map_contact(false, true, 200, now)?;
                    o.map_contact(false, true, 200, now)?;
                    assert_eq!(o.stage.hits, i);
                    o.animation.as_mut().unwrap().advance(now + 9999)?;
                    o.advance_trap(now + 9999)?;
                    assert_eq!(o.stage.pending, i == 3);
                }
                assert!(!o.map_target());
            }
            _ => {
                let max = o.hp.unwrap();
                assert!(max > 0);
                o.damage(max * 3 / 4, true, 1)?;
                assert!(!o.dead && o.stage.damaged, "{index}");
                o.damage(max, true, 2)?;
                assert!(o.dead && o.stage.pending, "{index}");
            }
        }
    }
    Ok(())
}

/// 图腾的单空格 PTL 在原档未命中，保留创建和审计记录。下一层真实运动文件仍应生效。
#[test]
fn breakable_totem_particle_lookup() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for (id, child) in [(8440, 8441), (8442, 8443)] {
        let parent = ObjectDefinition::load(&pvf, id)?;
        assert!(parent.resource_issues.iter().any(|s| s.ends_with("/action/ ")));
        assert!(parent.commands().any(|c| {
            matches!(c, Command::Create(v) if v.index == child && v.particle.is_empty())
        }));
        let (path, doc) = PassiveObjectDocument::load(&pvf, id)?;
        assert!(ObjectDefinition::audit_document(&pvf, id, path, doc).is_err());
    }
    let aura = ObjectDefinition::load(&pvf, 8443)?;
    assert!(aura.commands().any(|c| {
        matches!(c, Command::Create(v) if v.index == 8444 && v.particle.ends_with("totem_time.ptl"))
    }));
    Ok(())
}
