//! 64A4D0、64ADF0、64AFB0、64BEF0 的暗天波动眼被动对象，共用角色对象时钟与命中历史。
use crate::global::animation::{
    CreateAnimation, GetAnimationFrameIndex, IsEnd, ProcAnimation, SetfRotateAngle,
};
use crate::global::attack::{SetCurrentAttackBonusRate, SetCurrentAttackPower};
use super::*;
use crate::{
    character::action_effects::ScreenPlacement,
    particle_scene::{GraphicSource, MotionEmitter},
    random::interpolate_range,
};
use factory::Class;
use crate::age_type::AgeType;

/// 64B660 和 78C07C 读取同一份剑士 SD，距离和时间不从动画文件名推断。
pub(crate) struct Parameters {
    spear: [i32; 7],
    pub claw_start: i32,
    pub claws: u8,
    pub claw_y: i32,
    pub wheel_x: i32,
    pub wheel_z: i32,
    pub break_time: i32,
}
impl Parameters {
    /// DEA2D8..DEA32B 每三个有符号整数是一支枪的生成点。
    pub(crate) const SPEARS: [[i32; 3]; 7] = [
        [-80, 30, 20],
        [-60, 30, 90],
        [-50, 20, 140],
        [0, 0, 170],
        [50, -20, 140],
        [60, -30, 90],
        [80, -30, 80],
    ];
    /// 64B69D..64B7EA 在目标区域内外取不同的落点。
    pub(crate) fn load(a: &Archive) -> Result<Self> {
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?;
        Ok(Self {
            spear: [
                sd.int("we spear x min")?,
                sd.int("we spear x max")?,
                sd.int("we spear y min")?,
                sd.int("we spear y max")?,
                sd.int("we spear z max")?,
                sd.int("we spear x default")?,
                sd.int("we spear z default")?,
            ],
            claw_start: sd.int("we claw x init offset")?,
            claws: sd.int("we claw count")?.try_into()?,
            claw_y: sd.int("we claw y term")?,
            wheel_x: sd.int("we wheel x offset")?,
            wheel_z: sd.int("we wheel z offset")?,
            break_time: sd.int("we finish break time")?,
        })
    }
}
impl ObjectWorld {
    /// 64B890 取给定坐标范围内当前 HP 最大的活动对象，未找到时用脚本默认点。
    pub(crate) fn eye_target(&self, p: &Parameters, [x, y, z]: [i32; 3], sign: i32) -> [i32; 3] {
        let [xmin, xmax, ymin, ymax, zmax, dx, dz] = p.spear;
        let best = self
            .scene
            .iter()
            .filter(|t| {
                let [tx, ty, tz] = t.position;
                t.alive
                    && !matches!(t.kind, Kind::Passive(_))
                    && (xmin..=xmax).contains(&((tx - x) * sign))
                    && (ymin..=ymax).contains(&(ty - y))
                    && (0..=z + zmax).contains(&tz)
            })
            .max_by_key(|t| t.hp);
        let Some(t) = best else {
            return [x + sign * dx, y, dz];
        };
        // 64B98D 直接调 +F0，不经过 +308 的当前帧受击检查。
        let height = self.target_body_height(t.key).unwrap_or_default();
        [t.position[0], t.position[1], t.position[2] + height / 2]
    }
}

pub(crate) struct Claw {
    pub data: [u8; 9],
    pub power: i32,
    pub position: [i32; 3],
    pub right: bool,
}
impl Claw {
    /// 78C14B、64AD04 和 649DD0 保存未扰动坐标，避免地刺每次累积偏移。
    pub(crate) fn new(
        [x, y, z]: [i32; 3],
        right: bool,
        power: i32,
        index: u8,
        count: u8,
        mut random: impl FnMut() -> u32,
    ) -> Self {
        let mut data = [0; 9];
        data[..3].copy_from_slice(&[1 + (random() % 2) as u8, index, count]);
        let mut vary = |a, b| interpolate_range(a, b, (random() % 100) as i32, 99) as i32;
        let position = [x + vary(-10., 10.), y + vary(-5., 5.), z];
        let scale = vary(90., 110.) * if index + 1 == count { 150 } else { 100 } / 100;
        for (n, value) in [x, y, scale].into_iter().enumerate() {
            data[3 + 2 * n..5 + 2 * n].copy_from_slice(&(value as i16).to_le_bytes());
        }
        Self {
            data,
            power,
            position,
            right,
        }
    }

    /// 64AE1C..64AF45 原封包由三个字节、两个有符号短整数及一个无符号短整数构成。
    pub(crate) fn valid(data: &[u8; 9], expected: u8) -> bool {
        let scale = u16::from_le_bytes([data[7], data[8]]);
        matches!(data[0], 1 | 2)
            && data[1] < data[2]
            && data[2] == expected
            && if data[1] + 1 == expected {
                (135..=165).contains(&scale)
            } else {
                (90..=110).contains(&scale)
            }
    }
}

/// 64BF60..64C03C 的 24 个屏幕点，每轮无放回选取。
const EYES: [[i32; 2]; 24] = [
    [90, 30],
    [200, 25],
    [300, 1],
    [360, 30],
    [470, 20],
    [625, 25],
    [10, 70],
    [120, 75],
    [235, 75],
    [465, 90],
    [545, 60],
    [640, 90],
    [65, 130],
    [165, 140],
    [290, 145],
    [365, 110],
    [560, 135],
    [115, 190],
    [220, 195],
    [35, 220],
    [312, 210],
    [450, 225],
    [585, 225],
    [450, 160],
];

pub(super) struct Sources {
    clips: Vec<AttachedClip>,
    extra: Option<AttackInfo>,
    claw: [i32; 3],
    wheel: [i32; 3],
    timing: [i32; 4],
    movement: Option<Arc<ParticleDocument>>,
    tail: Arc<Vec<(EffectClip, i32)>>,
    particles: Vec<Arc<GraphicSource>>,
}
impl Sources {
    /// OBJ 额外动作和攻击都按登记顺序解释，64AE71 的天照与 64A7E1 的天眼另有动态动画。
    pub(super) fn load(
        a: &Archive,
        index: u32,
        owner: &str,
        d: &PassiveObjectDocument,
    ) -> Result<Self> {
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/swordman.sd")?)?;
        let mut clips = d
            .motions
            .iter()
            .enumerate()
            .map(|(i, name)| AttachedClip::load(a, owner, name, 0, i as i32 + 1))
            .collect::<Result<Vec<_>>>()?;
        let extra = d
            .attacks
            .first()
            .map(|path| AttackInfo::from_script(&a.read(&relative(owner, path)?)?))
            .transpose()?;
        let mut tail = vec![];
        let mut particles = vec![];
        let mut movement = None;
        let mut add = |name: &str| -> Result<()> {
            clips.push(AttachedClip::load(
                a,
                owner,
                &format!("Animation/WaveEye/{name}.ani"),
                0,
                1,
            )?);
            Ok(())
        };
        match index {
            20055 => {
                for i in 0..12 {
                    let p = [
                        "passiveobject/character/swordman/animation/waveeye/speartail1.ani",
                        "passiveobject/character/swordman/animation/waveeye/speartail2.ani",
                        "passiveobject/character/swordman/animation/waveeye/speartail3.ani",
                    ][i / 4];
                    tail.push((EffectClip::load(a, p)?, 15));
                }
            }
            20056 => {
                add("Claw1")?;
                add("Claw2")?;
            }
            20057 => {
                movement = Some(Arc::new(crate::global::particle::GetParticleInfo(a, "passiveobject/character/swordman/particle/waveeyewheel.ptl")?))
            }
            20058 => {
                for name in [
                    "FinishEye1",
                    "FinishEye2",
                    "FinishEyeLight",
                    "FinishGlass1",
                    "FinishGlass2",
                    "FinishGlassBreak",
                    "FinishEyeHorror1",
                    "FinishEyeHorror2",
                    "FinishEyeTN1",
                    "FinishEyeTN2",
                ] {
                    add(name)?;
                }
                for name in ["bigglass", "smallglass", "flash"] {
                    particles.push(crate::global::particle::CreateParticleCreater(
                        a,
                        &format!(
                            "passiveobject/character/swordman/particle/waveeyefinish{name}.ptl"
                        ),
                    )?);
                }
            }
            _ => anyhow::bail!("invalid wave eye object"),
        }
        Ok(Self {
            clips,
            extra,
            claw: [
                sd.int("we claw create term")?,
                sd.int("we claw x term")?,
                sd.int("we claw y term")?,
            ],
            wheel: [
                sd.int("we wheel stay time")?,
                sd.int("we wheel move time")?,
                sd.int("we wheel hit count")?,
            ],
            timing: [
                sd.int("we finish eye time")?,
                sd.int("we finish light delay")?,
                sd.int("we finish glass start time")?,
                sd.int("we finish break time")?,
            ],
            movement,
            tail: Arc::new(tail),
            particles,
        })
    }
}

/// 64B220 每只天眼的三层具有独立时钟、旋转和缩放。坐标直接来自屏幕表。
pub struct ScreenLayer {
    pub placement: ScreenPlacement,
    pub position: [i32; 2],
    pub scale: f32,
    pub path: String,
    pub animation: CNRDAnimation,
    pub alpha: u8,
    at: i32,
    light: bool,
}
pub(super) enum Object {
    Spear {
        to: [i32; 3],
        at: Option<i32>,
        angle: f32,
    },
    Claw {
        base: [i32; 3],
        index: u8,
        count: u8,
        sent: bool,
    },
    Wheel {
        at: Option<i32>,
        moving: bool,
        hit: i32,
    },
    Finish {
        layers: Vec<ScreenLayer>,
        glass: bool,
        burst: Option<i32>,
    },
}

/// 64A8C1..64A976 同一只眼的上下层使用相同随机数，光芒用新角度并经 4BA080 写 4。
fn eye_layers(
    s: &Sources,
    now: i32,
    age_type: AgeType,
    quality: usize,
    random: &mut SeededRandom,
) -> Result<Vec<ScreenLayer>> {
    let mut layers = Vec::new();
    let mut points = EYES.to_vec();
    for i in 0..24 {
        let point = points.remove(random.next_value() as usize % points.len());
        // 64A795 的 TN 在检查特效档位和抽选 Horror 之前就确定，光芒始终共用。
        let pair = if age_type == AgeType::Teen {
            [9, 10]
        } else if quality >= 2 && random.next_value() & 1 == 0 {
            [7, 8]
        } else {
            [1, 2]
        };
        let mut vary =
            |a, b| interpolate_range(a, b, (random.next_value() % 100) as i32, 99) as f32;
        let delta = vary(0., 1.);
        let angle = vary(-0.34, 0.34);
        for j in [pair[0], pair[1], 3] {
            let light = j == 3;
            let at = now.wrapping_add(i * (s.timing[0] / 23) + if light { s.timing[1] } else { 0 });
            let mut animation = CreateAnimation(s.clips[j].clip.clone(), at)?;
            SetfRotateAngle(
                &mut animation,
                if light { vary(-1.57, 1.57) } else { angle },
            );
            if light {
                animation.set_flip_type(4);
            }
            layers.push(ScreenLayer {
                placement: ScreenPlacement::Point,
                position: point,
                scale: if light {
                    0.5 + 0.5 * delta
                } else {
                    0.7 + 0.3 * delta
                },
                path: s.clips[j].path.clone(),
                animation,
                alpha: 255,
                at,
                light,
            });
        }
    }
    Ok(layers)
}

impl PassiveObject {
    /// 64B220 只显示已到时的眼和光芒，本体 FinishHit 的命中独立于这些画面。
    pub fn wave_eye_layers(&self) -> impl Iterator<Item = &ScreenLayer> {
        let layers: &[ScreenLayer] = match self.eye.as_deref() {
            Some(Object::Finish { layers, .. }) => layers,
            _ => &[],
        };
        layers.iter().filter(|e| {
            GetAnimationFrameIndex(&e.animation).is_some()
                && (!e.light || !IsEnd(&e.animation))
                && e.alpha != 0
        })
    }

    /// 64A4D0、64ADF0 读创建扩展数据，角色本体与远端物件共用装配入口。
    pub(crate) fn install_eye(
        &mut self,
        data: &[u8],
        now: i32,
        age_type: AgeType,
        quality: usize,
    ) -> Result<()> {
        let def = self.definition.clone();
        let Class::WaveEye(s) = &def.class else {
            anyhow::bail!("invalid eye object")
        };
        let attack = self.attack.as_mut().context("missing eye attack")?;
        if def.index == 20058 {
            SetCurrentAttackPower(attack, self.level as f32);
        } else {
            SetCurrentAttackBonusRate(attack, self.level);
        }
        let object = match def.index {
            20055 => {
                let to = std::array::from_fn(|i| {
                    i16::from_le_bytes([data[i * 2], data[i * 2 + 1]]) as i32
                });
                let speed = f32::from_le_bytes(data[6..].try_into()?);
                let [x, y, z] = self.position();
                let angle = crate::global::math::Atan2((y - z - to[1] + to[2]) as f32, ((to[0] - x) * if self.motion.right { 1 } else { -1 }) as f32);
                let body = self.animation.as_mut().context("missing spear")?;
                SetfRotateAngle(body, angle);
                body.setSpeedRate(speed, now)?;
                let mut flash = s.clips[1].start(now, angle)?;
                flash.clock.setSpeedRate(speed, now)?;
                flash.layer = -1;
                self.attached.push(flash);
                Object::Spear {
                    to,
                    at: None,
                    angle,
                }
            }
            20056 => {
                let c = &s.clips[usize::from(data[0] - 1)];
                self.install_motion(c.path.clone(), Some(c.clip.clone()), now)?;
                self.scale_motion(u16::from_le_bytes([data[7], data[8]]) as f32 * 0.01)?;
                if data[1] + 1 == data[2] {
                    self.eye_extra_attack(s)?;
                }
                Object::Claw {
                    base: [
                        i16::from_le_bytes([data[3], data[4]]) as i32,
                        i16::from_le_bytes([data[5], data[6]]) as i32,
                        0,
                    ],
                    index: data[1],
                    count: data[2],
                    sent: false,
                }
            }
            20057 => {
                self.attached.push(s.clips[0].start(now, 0.)?);
                Object::Wheel {
                    at: None,
                    moving: false,
                    hit: 0,
                }
            }
            20058 => Object::Finish {
                layers: eye_layers(s, now, age_type, quality, &mut self.random)?,
                glass: false,
                burst: None,
            },
            _ => anyhow::bail!("invalid eye index"),
        };
        self.eye = Some(Box::new(object));
        Ok(())
    }

    /// 64AF45、64BBCA 切换攻击副本保留本枚伤害加成。
    fn eye_extra_attack(&mut self, s: &Sources) -> Result<()> {
        let mut info = s.extra.clone().context("missing wave eye attack")?;
        SetCurrentAttackBonusRate(&mut info, self.level);
        self.attack = Some(info);
        Ok(())
    }

    /// 64AA30 的移动、64ABB0 的后继、64BA20 的多段命中和 64C1A0 的终结。
    pub(super) fn advance_eye(
        &mut self,
        now: i32,
        parent: [i32; 3],
        children: &mut Vec<Claw>,
        _effects: &mut Vec<WorldAnimation>,
    ) -> Result<()> {
        let def = self.definition.clone();
        let Class::WaveEye(s) = &def.class else {
            return Ok(());
        };
        let age = now.wrapping_sub(self.motion.spawn.at);
        let right = self.motion.right;
        let mut eye = self.eye.take().context("missing wave eye")?;
        match eye.as_mut() {
            Object::Spear { to, at, angle } => {
                if at.is_none() && self.animation.as_ref().is_some_and(|c| IsEnd(c)) {
                    self.install_motion(
                        s.clips[0].path.clone(),
                        Some(s.clips[0].clip.clone()),
                        now,
                    )?;
                    self.animation.as_mut().unwrap().rotation = *angle;
                    self.tail = Some(DrawTail::new(s.tail.clone(), self.motion.position));
                    *at = Some(now);
                }
                if let Some(start) = *at {
                    let clock = self.animation.as_ref().unwrap();
                    let ms = now.wrapping_sub(start);
                    let duration = clock.clip.frames[0].delay_ms;
                    ensure!(duration > 0, "invalid spear delay");
                    self.motion.position = std::array::from_fn(|i| {
                        let origin = self.motion.spawn.position[i] as i32;
                        (origin + ((to[i] - origin) * ms / duration)) as f32
                    });
                    let tail = self.tail.as_mut().unwrap();
                    tail.advance(self.motion.position, now, right)?;
                    for (n, layer) in tail.frames.iter_mut().enumerate() {
                        SetfRotateAngle(&mut layer.animation, *angle);
                        layer.alpha = Some(interpolate_range(255., 80., n as i32, 11) as u8);
                    }
                    if IsEnd(clock) {
                        self.destroy()?;
                    }
                }
            }
            Object::Claw {
                base,
                index,
                count,
                sent,
            } => {
                let [term, dx, dy] = s.claw;
                if !*sent && age >= term && *index + 1 < *count && !self.remote {
                    let [x, y, z] = *base;
                    let next = [
                        x + if right { -dx } else { dx },
                        y + if *index % 2 == 0 { dy } else { -dy },
                        z,
                    ];
                    children.push(Claw::new(
                        next,
                        right,
                        self.level,
                        *index + 1,
                        *count,
                        || self.random.next_value(),
                    ));
                    *sent = true;
                }
            }
            Object::Wheel { at, moving, hit } => {
                if at.is_none()
                    && self
                        .attached
                        .first()
                        .is_none_or(|a| GetAnimationFrameIndex(&a.clock).is_some_and(|f| f >= 2))
                {
                    let original = std::mem::take(&mut self.attached);
                    self.install_motion(
                        s.clips[1].path.clone(),
                        Some(s.clips[1].clip.clone()),
                        now,
                    )?;
                    self.attached = original;
                    self.attached.push(s.clips[2].start(now, 0.)?);
                    *at = Some(now);
                }
                if let Some(start) = *at {
                    let [stay, travel, count] = s.wheel;
                    let ms = now.wrapping_sub(start);
                    let interval = (stay + travel) / count;
                    if !*moving && ms >= stay {
                        self.eye_extra_attack(s)?;
                        let mut spawn = self.motion.spawn.clone();
                        spawn.at = now;
                        self.motion = ParticleMotion::new(spawn, right);
                        self.particle = s.movement.clone();
                        *moving = true;
                    }
                    if *hit < count - 1 && ms >= (*hit + 1) * interval {
                        self.history.reset_for_attack();
                        *hit += 1;
                    }
                    self.attack_enabled = ms < stay + travel;
                    if ms >= stay + travel + 100 {
                        self.destroy()?;
                    }
                }
            }
            Object::Finish {
                layers,
                glass,
                burst,
            } => {
                self.motion.position = parent.map(|n| n as f32);
                if !*glass && age >= s.timing[2] {
                    *glass = true;
                    self.class_sound("A_GLASS_BREAK");
                    for clip in &s.clips[4..6] {
                        layers.push(ScreenLayer {
                            placement: ScreenPlacement::Fill,
                            position: [0; 2],
                            scale: 1.,
                            path: clip.path.clone(),
                            animation: CreateAnimation(clip.clip.clone(), now)?,
                            alpha: 255,
                            at: now,
                            light: false,
                        });
                    }
                }
                if burst.is_none() && age >= s.timing[3] {
                    *burst = Some(now);
                    self.install_motion(
                        s.clips[0].path.clone(),
                        Some(s.clips[0].clip.clone()),
                        now,
                    )?;
                    self.class_sound("A_FINISH");
                    // 64C404..64C43A、64C5CD..64C618 取近景相机加 (320, 200)，主体仍跟随施法者。
                    for source in &s.particles {
                        crate::global::particle::AddParticleObject(MotionEmitter::screen_centered(source, 200, now), &mut self.motion_emitters);
                    }
                    layers.truncate(72);
                    layers.push(ScreenLayer {
                        placement: ScreenPlacement::Point,
                        position: [0; 2],
                        scale: 1.,
                        path: s.clips[6].path.clone(),
                        animation: CreateAnimation(s.clips[6].clip.clone(), now)?,
                        alpha: 255,
                        at: now,
                        light: true,
                    });
                }
                for layer in layers {
                    if now.wrapping_sub(layer.at) >= 0 {
                        ProcAnimation(&mut layer.animation, now)?;
                        // 64B252、64B2EB 分别对眼睛和光芒实例调用 AD8290，声音属于同一个终结物件。
                        if let Some(tag) = layer.animation.take_frame_sound() {
                            self.class_sound(tag);
                        }
                    }
                    if let Some(start) = *burst {
                        let elapsed = now.wrapping_sub(start);
                        layer.alpha = interpolate_range(255., 0., elapsed - 200, 200) as u8;
                    }
                }
                if let Some(start) = *burst {
                    if self.animation.as_ref().is_some_and(|c| IsEnd(c)) {
                        self.animation = None;
                    }
                    if now.wrapping_sub(start) >= 1000 {
                        self.destroy()?;
                    }
                }
            }
        }
        self.eye = Some(eye);
        Ok(())
    }
}
