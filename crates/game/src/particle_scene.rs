//! 场景粒子管理。一次创建请求独立持有生成时钟，已生成粒子的寿命与生成器分开。
use crate::{
    action::Command,
    animation::{AnimationClip, CNRDAnimation},
    particle::{Emitter, ParticleMotion, Spawn},
    particle_quality::EffectFrame,
    physics::RelativePosition,
    passive_object::{ObjectDefinition, ObjectEmitter, ObjectWorld},
    random::{INITIAL_GLOBAL_RANDOM_SEED, SeededRandom, next_time_random},
};
use anyhow::{Context, Result, ensure};
use dnf_pvf::{Archive, ani::Animation, particle::ParticleDocument, passive_object::relative};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

#[derive(Clone)]
pub struct ParticleRandom {
    pub state: Rc<RefCell<SeededRandom>>,
    pub clock: fn() -> u32,
}
impl Default for ParticleRandom {
    /// 独立运行时持有自己的全局状态，客户端向各场景安装同一个句柄。
    fn default() -> Self {
        Self {
            state: Rc::new(RefCell::new(SeededRandom {
                seed: INITIAL_GLOBAL_RANDOM_SEED,
            })),
            clock: crate::character::damage::system_milliseconds,
        }
    }
}
impl ParticleRandom {
    /// 92B830 的空指针分支逐次读取系统毫秒，取值后立即释放共享借用。
    pub fn next_value(&mut self) -> u32 {
        next_time_random(None, &mut self.state.borrow_mut(), &mut self.clock)
    }
}

enum Source {
    Passive(ObjectEmitter),
    Graphics(Arc<GraphicSource>),
}
#[derive(Clone)]
enum Graphic {
    Empty,
    Missing(String),
    Image(String, i32),
    Animation(String, Arc<AnimationClip>),
}
/// 解析后的图像粒子资源只保存不可变数据。同一组 ANI 可由任意数量的发射器共享。
#[derive(Clone)]
pub struct GraphicSource {
    /// 原 881831…88191F 将本次抽到的同一张图写入粒子的每一帧。
    image: Option<(String, i32)>,
    overlay: Option<(String,Arc<AnimationClip>,String)>,
    scale: f32,
    document: Arc<ParticleDocument>,
    graphics: Vec<Graphic>,
}
impl GraphicSource {
    /// 运行时参数只覆盖这一次发射的 PTL。其它实例仍使用原始脚本和时钟。
    pub(crate) fn parameters(&mut self) -> &mut ParticleDocument {
        Arc::make_mut(&mut self.document)
    }

    /// 881ED2 对当前发射器的数据修改首帧时长，不改共享 ANI。
    pub(crate) fn first_delay(&mut self, delay: i32) {
        for graphic in &mut self.graphics {
            if let Graphic::Animation(_, clip) = graphic
                && let Some(frame) = Arc::make_mut(clip).frames.first_mut()
            {
                frame.delay_ms = delay;
            }
        }
    }

    /// 88187C 图集和子图数量由实际创建者提供，场景对每个实例独立抽样一次。
    pub(crate) fn replace_images(&mut self, image: String, count: i32, scale: f32) {
        self.image = Some((image, count));
        self.scale = scale;
    }

    /// 6428A0 将附层和主图绑定到同一粒子、同一张随机下标，保留独立的 ANI 时钟。
    pub(crate) fn image_layer(&mut self, a:&Archive, path:&str, image:&str)->Result<()> {
        let clip=AnimationClip::from_animation(&Animation::parse_for_playback(&a.read(path)?)?)?;
        self.overlay=Some((path.into(),Arc::new(clip),image.into()));
        Ok(())
    }

    /// 预载重复使用的图像粒子，物理和动画时钟仍按每个实例独立创建。
    pub fn load(a: &Archive, path: &str) -> Result<Arc<Self>> {
        let d = ParticleDocument::parse_for_playback(&a.read(path)?)?;
        ensure!(
            d.diagnostics.is_empty() && d.kind == "[animation]",
            "invalid graphic particle {path}"
        );
        Self::from_document(a, path, d)
    }
    /// 保留原始槽位和展开后的缺失路径，便于归档审计及逐条诊断。
    pub fn missing_animations(&self) -> impl Iterator<Item = &str> {
        self.graphics.iter().filter_map(|g| match g {
            Graphic::Missing(path) => Some(path.as_str()),
            _ => None,
        })
    }

    /// ANI 路径按 PTL 目录解析，IMG 使用图集名和帧号。
    fn from_document(a: &Archive, path: &str, d: ParticleDocument) -> Result<Arc<Self>> {
        let mut graphics = Vec::with_capacity(d.objects.len());
        for (name, index) in &d.objects {
            // 93BFD0..93C01B 空名创建没有动画的对象，不解析相对路径。
            if name.is_empty() {
                graphics.push(Graphic::Empty);
            } else if *index == -1 {
                let path = relative(path, name)?;
                let Ok(entry) = a.find(&path) else {
                    graphics.push(Graphic::Missing(path));
                    continue;
                };
                let clip = AnimationClip::from_animation(&Animation::parse_for_playback(
                    &a.read_entry(entry)?,
                )?)?;
                graphics.push(Graphic::Animation(path, Arc::new(clip)));
            } else {
                ensure!(*index >= 0, "invalid PTL image frame");
                graphics.push(Graphic::Image(name.clone(), *index));
            }
        }
        Ok(Arc::new(Self {
            image: None,
            overlay: None,
            scale: 1.,
            document: Arc::new(d),
            graphics,
        }))
    }
}
pub enum Visual {
    Empty,
    Image(String, i32),
    Animation(String, CNRDAnimation),
}
/// 456960 保存跟随对象。场景可共用，坐标只在同一宿主的粒子之间共享。
pub type ParticleParent = Rc<Cell<[i32; 3]>>;

struct Attachment {
    parent: ParticleParent,
    offset: RelativePosition,
}

pub struct Particle {
    attachment: Option<Attachment>,
    pub image: Option<(String, i32)>,
    pub overlay: Option<Box<(String,CNRDAnimation,String)>>,
    pub scale: f32,
    pub motion: ParticleMotion,
    pub visual: Visual,
    pub document: Arc<ParticleDocument>,
}
struct Generator {
    attached: Option<[i32; 3]>,
    ends_owner: bool,
    owner: Option<u32>,
    source: Source,
    clock: Emitter,
    position: [f32; 3],
    right: bool,
}
impl Generator {
    /// 按 PTL 自身目录解出 ANI 路径，IMG 则保留图集名和帧号。
    fn new(
        a: &Archive,
        path: &str,
        owner: u32,
        random: &mut ParticleRandom,
        position: [f32; 3],
        right: bool,
        now: i32,
    ) -> Result<Self> {
        let d = ParticleDocument::parse_for_playback(&a.read(path)?)?;
        ensure!(d.diagnostics.is_empty(), "{path}: {:?}", d.diagnostics);
        let source = match d.kind.as_str() {
            "[passive object]" => Source::Passive(ObjectEmitter::load(a, path)?),
            "[animation]" => Source::Graphics(GraphicSource::from_document(a, path, d)?),
            other => anyhow::bail!("{path}: unsupported particle type {other}"),
        };
        Ok(Self {
            attached: None,
            ends_owner: false,
            owner: Some(owner),
            position,
            right,
            source,
            clock: Emitter::scene(now, random.next_value()),
        })
    }
    /// 达到数量或时间上限停止生成，未设上限的连续生成器随来源消亡。
    fn advance(
        &mut self,
        world: &mut ObjectWorld,
        particles: &mut Vec<Particle>,
        now: i32,
        frame: EffectFrame,
        rng: &mut ParticleRandom,
    ) -> Result<bool> {
        if now.wrapping_sub(self.clock.origin_ms) < 0 {
            return Ok(true);
        }
        let doc = match &self.source {
            Source::Passive(creator) => &creator.particle,
            Source::Graphics(g) => &g.document,
        };
        // 无上限的连续生成器只在来源存活期间发射，有限的销毁特效可独立播放。
        let parent = if self.attached.is_some()
            || matches!(self.source, Source::Passive(_))
            || (doc.max_count <= 0 && doc.max_time <= 0)
        {
            world
                .instances
                .iter()
                .find(|o| Some(o.id) == self.owner && !o.dead)
                .map(|o| o.position())
        } else {
            None
        };
        if self.ends_owner
            && !world
                .instances
                .iter()
                .any(|o| Some(o.id) == self.owner && !o.dead)
        {
            return Ok(false);
        }
        if let Some(offset) = self.attached {
            let Some(pos) = parent else { return Ok(false) };
            let point = std::array::from_fn(|i| pos[i].wrapping_add(offset[i]));
            self.position = Emitter::origin(doc, point, self.right);
        }
        if doc.max_count <= 0 && doc.max_time <= 0 && self.owner.is_some() && parent.is_none() {
            return Ok(false);
        }
        let spawns = self.clock.advance_frame(
            doc,
            now,
            self.position,
            self.right,
            EffectFrame {
                local_owner: frame.local_owner && self.owner.is_none(),
                ..frame
            },
            || rng.next_value(),
        )?;
        match &self.source {
            Source::Passive(creator) => {
                let start = world.instances.len();
                creator.spawn_objects(world, spawns, self.right)?;
                // 长帧补发的对象可能已经播完甚至已销毁。只推进本批过期的发射时刻，
                // 产生的子命令仍在下一轮由场景收取，避免递归发射。
                for object in &mut world.instances[start..] {
                    if object.motion.spawn.at != now {
                        object.update(
                            now,
                            parent.unwrap_or_else(|| object.position()),
                            parent.is_some(),
                        )?;
                    }
                }
            }
            Source::Graphics(g) => {
                g.create(particles, spawns, self.right, None, rng)?;
            }
        }
        Ok(!self.clock.complete())
    }
}
impl GraphicSource {
    /// 共用图像和动画实例构造，状态粒子和物件粒子使用相同的出生时间。
    fn create(
        self: &Arc<Self>,
        particles: &mut Vec<Particle>,
        spawns: Vec<Spawn>,
        right: bool,
        image_rate: Option<[f32; 2]>,
        rng: &mut ParticleRandom,
    ) -> Result<()> {
        let g = self;
        for spawn in spawns {
            let visual = match &g.graphics[spawn.object] {
                // ADABA7..ADABCD 无帧时动画结束。有独立寿命的运动块仍继续推进。
                Graphic::Missing(_) if g.document.life.unwrap_or_default() == 0 => continue,
                Graphic::Missing(_) | Graphic::Empty => Visual::Empty,
                Graphic::Animation(path, clip) => {
                    let mut animation = CNRDAnimation::new(clip.clone(), spawn.at)?;
                    animation.image_rate = image_rate;
                    Visual::Animation(path.clone(), animation)
                }
                Graphic::Image(path, frame) => Visual::Image(path.clone(), *frame),
            };
            particles.push(Particle {
                attachment: None,
                image: g
                    .image
                    .as_ref()
                    .map(|(name, count)| (name.clone(), (rng.next_value() % *count as u32) as i32)),
                overlay:match &g.overlay {
                    Some((path,clip,img))=>Some(Box::new((path.clone(),CNRDAnimation::new(clip.clone(),spawn.at)?,img.clone()))),
                    None=>None,
                },
                scale: g.scale,
                motion: ParticleMotion::new(spawn, right),
                visual,
                document: g.document.clone(),
            });
        }
        Ok(())
    }
}
impl ParticleScene {
    /// 93C1E3 → 521B70 只给本批新粒子登记相对位置，保留创建区域的随机偏移。
    pub fn emit_attached(
        &mut self,
        g: &Arc<GraphicSource>,
        clock: &mut Emitter,
        position: [i32; 3],
        now: i32,
        parent: &ParticleParent,
    ) -> Result<bool> {
        let first = self.particles.len();
        let alive = self.emit_following(g, clock, position, now, None)?;
        let origin = parent.get();
        for p in &mut self.particles[first..] {
            p.attachment = Some(Attachment {
                parent: parent.clone(),
                offset: RelativePosition::bind(p.motion.spawn.position.map(|v| v as i32), origin),
            });
        }
        Ok(alive)
    }

    /// 角色持有连续发射时钟，已发出的粒子继续交给场景推进至自然消失。
    pub fn emit_following(
        &mut self,
        g: &Arc<GraphicSource>,
        clock: &mut Emitter,
        position: [i32; 3],
        now: i32,
        image_rate: Option<[f32; 2]>,
    ) -> Result<bool> {
        self.emit_directed(g, clock, position, true, now, image_rate)
    }

    /// 832A77 逐帧更新喷口朝向。旧粒子保留产生时的方向，新粒子按当时的方向展开。
    pub(crate) fn emit_directed(
        &mut self,
        g: &Arc<GraphicSource>,
        clock: &mut Emitter,
        position: [i32; 3],
        right: bool,
        now: i32,
        image_rate: Option<[f32; 2]>,
    ) -> Result<bool> {
        let d = &g.document;
        // 450D40 直接覆盖创建位置。通用发射器会累加 PTL 声明，故在此先扣去该初值。
        let origin = Emitter::origin(d, position, right);
        let spawns = clock.advance_frame(d, now, origin, right, self.frame(), || {
            self.random.next_value()
        })?;
        g.create(
            &mut self.particles,
            spawns,
            right,
            image_rate,
            &mut self.random,
        )?;
        Ok(!clock.complete())
    }
}
/// 520160 按动作拥有发射器。换动作时对象放弃时钟，已经发射的粒子继续由场景回收。
pub(crate) struct MotionEmitter {
    pub source:Arc<GraphicSource>,
    pub point:[i32;3],
    pub scale:f32,
    pub start:i32,
    /// 原类按当前状态决定是否调用+5C，暂停期间保留原生成时钟。
    pub enabled:bool,
    clock: Option<Emitter>,
}

impl MotionEmitter {
    /// 同一份 PTL 在不同原点使用独立发射时钟，共享不可变资源。
    pub(crate) fn new(source:&Arc<GraphicSource>,point:[i32;3],scale:f32,start:i32)->Self {
        Self {source:source.clone(),point,scale,start,enabled:true,clock:None}
    }
}

pub struct ParticleScene {
    monster_graphics: std::collections::BTreeMap<String, Arc<GraphicSource>>,
    generators: Vec<Generator>,
    pub particles: Vec<Particle>,
    pub quality: usize,
    settings: EffectFrame,
    random: ParticleRandom,
}
impl Default for ParticleScene {
    /// 单独构造时使用独立时钟，接入角色或地图时绑定本次客户端的公共随机状态。
    fn default() -> Self {
        Self {
            monster_graphics: Default::default(),
            generators: Vec::new(),
            particles: Vec::new(),
            quality: 0,
            settings: Default::default(),
            random: Default::default(),
        }
    }
}
impl ParticleScene {
    /// 92B830 取场景当前的公共随机数，独立动画的朝向和角度不改变运动块的抽样。
    pub(crate) fn random_value(&mut self) -> u32 {
        self.random.next_value()
    }

    /// 51F090 将单个 ANI 放入场景，返回实例以设置朝向和缩放。无 PTL 时按 ANI 时长回收。
    pub(crate) fn animation(
        &mut self,
        path: &str,
        clip: &Arc<AnimationClip>,
        point: [i32; 3],
        at: i32,
    ) -> Result<&mut Particle> {
        let spawn = Spawn {
            object: 0,
            at,
            position: point.map(|a| a as f32),
            rotation: [0.; 3],
            variation: Default::default(),
        };
        self.particles.push(Particle {
            attachment: None,
            image: None,
            overlay: None,
            scale: 1.,
            motion: ParticleMotion::new(spawn, true),
            visual: Visual::Animation(path.to_owned(), CNRDAnimation::new(clip.clone(), at)?),
            document: Arc::default(),
        });
        Ok(self.particles.last_mut().unwrap())
    }

    /// AF0843…AF09B7 的临时粒子发生器只调用一次 +5C，提交本批后立即销毁。
    /// 450D40 写绝对中心，持续喷射依靠后续 ACT 再次触发，不能留下无限发射器。
    fn emit_monster_particle(&mut self, a: &Archive, world: &mut ObjectWorld, path: &str,
        owner: u32, pos: [i32; 3], offset: [i32; 3], right: bool, now: i32) -> Result<()> {
        let point = std::array::from_fn(|k| pos[k] + offset[k]);
        // 风暴等循环中，同一份 PTL 和所引用的 ANI 只解包一次。每次派发仍有独立随机数和时钟。
        let mut generator = if let Some(source) = self.monster_graphics.get(path) {
            Generator {
                source: Source::Graphics(source.clone()),
                attached: None, ends_owner: false, owner: Some(owner),
                position: point.map(|n| n as f32), right,
                clock: Emitter::scene(now, self.random.next_value()),
            }
        } else {
            let generator = Generator::new(a, path, owner, &mut self.random, point.map(|n| n as f32), right, now)?;
            if let Source::Graphics(source) = &generator.source {
                self.monster_graphics.insert(path.to_owned(), source.clone());
            }
            generator
        };
        let doc = match &generator.source {
            Source::Passive(e) => &e.particle,
            Source::Graphics(g) => &g.document,
        };
        // AF0843 的怪物主体发射不属于 ObjectWorld 内的某个子 OBJ。
        // 仅本次 +5C 需要存活，正频率 PTL 也必须消费首粒额度。
        if matches!(generator.source, Source::Graphics(_)) && owner == 0 {
            generator.owner = None;
        }
        generator.position = Emitter::origin(doc, point, right);
        if let Some(s) = &doc.sound {
            world.outputs.push((owner, pos, right, Command::Sound(s.clone())));
        }
        let frame = self.frame();
        let mut batch = Vec::new();
        generator.advance(world, &mut batch, now, frame, &mut self.random)?;
        for mut particle in batch {
            if particle.advance(now)? {
                self.particles.push(particle);
            }
        }
        Ok(())
    }

    /// 6BC08B..6BC0E1 让发射器跟随怪物物件。各怪物的本地编号独立，已发射的粒子进入公共场景。
    pub fn advance_monster_particles(&mut self, pvf: &Archive, world: &mut ObjectWorld,
        local: &mut Option<Box<Self>>, now: i32) -> Result<()> {
        let emitter = |c: &Command| matches!(c, Command::AttachedParticle(_) | Command::Particle(..));
        if !world.outputs.is_empty() {
            let commands: Vec<_> = world.outputs.extract_if(.., |v| emitter(&v.3)).collect();
            for (owner, pos, right, cmd) in commands {
                match cmd {
                    Command::AttachedParticle(path) => {
                        let scene = local.get_or_insert_with(Box::default);
                        scene.random = self.random.clone();
                        scene.attach(pvf, &path, owner, pos, right, now)?;
                    }
                    Command::Particle(path, offset) => self.emit_monster_particle(pvf, world, &path, owner, pos, offset, right, now)?,
                    _ => unreachable!(),
                }
            }
        }
        let Some(scene) = local.as_mut() else { return Ok(()) };
        scene.random = self.random.clone();
        scene.quality = self.quality;
        scene.settings = self.settings;
        scene.advance_instances(world, now)?;
        self.particles.append(&mut scene.particles);
        if scene.generators.is_empty() {
            *local = None;
        }
        Ok(())
    }

    /// 物件创建的跟随型发射器在宿主回收时停止，已经射出的粒子保留自身时钟。
    fn attach(&mut self, a: &Archive, path: &str, owner: u32, pos: [i32; 3], right: bool, now: i32) -> Result<()> {
        let mut g = Generator::new(a, path, owner, &mut self.random, pos.map(|v| v as f32), right, now)?;
        g.attached = Some([0; 3]);
        self.generators.push(g);
        Ok(())
    }

    /// 4EBD0B 显式设定发射中心。抵消 Emitter 内会按朝向再次加入的创建坐标。
    pub fn emit_at(
        &mut self,
        source: &Arc<GraphicSource>,
        point: [i32; 3],
        right: bool,
        now: i32,
    ) -> Result<Option<String>> {
        let doc = &source.document;
        ensure!(
            doc.frequency == Some(-1.) && doc.max_count > 0,
            "expected finite attack particle"
        );
        self.emit_at_position(source, point, right, now);
        Ok(doc.sound.clone())
    }
    /// 520160 在给定位置启动独立的场景粒子，保留单批或限时连续发射的 PTL 时钟。
    pub(crate) fn emit_at_position(
        &mut self,
        source: &Arc<GraphicSource>,
        point: [i32; 3],
        right: bool,
        now: i32,
    ) {
        let position = Emitter::origin(&source.document, point, right);
        self.generators.push(Generator {
            attached: None,
            ends_owner: false,
            owner: None,
            source: Source::Graphics(source.clone()),
            clock: Emitter::scene(now, self.random.next_value()),
            position,
            right,
        });
    }
    /// 角色受击的独立单批发射直接复用预载资源，不重新读档或遍历场景查找父对象。
    pub fn emit_burst(
        &mut self,
        source: &Arc<GraphicSource>,
        position: [i32; 3],
        now: i32,
    ) -> Result<()> {
        let doc = &source.document;
        ensure!(
            doc.frequency == Some(-1.) && doc.max_count > 0 && doc.sound.is_none(),
            "expected silent finite particle burst"
        );
        self.emit_graphics(source.clone(), position, now);
        Ok(())
    }

    /// 地图显示粒子随地图释放，不查找同号的战斗对象。
    pub fn emit_map(&mut self, a: &Archive, path: &str, position: [i32; 3]) -> Result<()> {
        self.emit_graphics(GraphicSource::load(a, path)?, position, 0);
        Ok(())
    }

    /// 520160 在指定时刻开始已装入的有限发射器，发射完成后保留仍在运动的实例。
    pub(crate) fn emit_graphics(
        &mut self,
        source: Arc<GraphicSource>,
        position: [i32; 3],
        now: i32,
    ) {
        self.generators.push(Generator {
            attached: None,
            ends_owner: false,
            owner: None,
            source: Source::Graphics(source),
            clock: Emitter::scene(now, self.random.next_value()),
            position: position.map(|v| v as f32),
            right: true,
        });
    }
    /// 消费发射请求。新对象的行为在下一轮收集，避免相互引用的脚本递归创建。
    pub fn advance(&mut self, a: &Archive, world: &mut ObjectWorld, now: i32) -> Result<()> {
        world.resolve_directed(now)?;
        for obj in world.instances.iter_mut().filter(|obj|!obj.dead && !obj.motion_emitters.is_empty()) {
            for stream in &mut obj.motion_emitters {
                if !stream.enabled {continue;}
                let clock=stream.clock.get_or_insert_with(||self.emitter(stream.start));
                let first=self.particles.len();
                self.emit_directed(&stream.source,clock,stream.point,obj.motion.right,now,None)?;
                for particle in &mut self.particles[first..] {
                    particle.scale*=stream.scale;
                }
            }
            obj.motion_emitters.retain(|e|e.clock.as_ref().is_none_or(|c|!c.complete()));
        }
        world.collect_outputs();
        let commands = std::mem::take(&mut world.outputs);
        for (owner, pos, right, cmd) in commands {
            match cmd {
                Command::GasParticle(path) => {
                    // 6B7511 只在开始时写一次位置。6B756D 读取发射器的完成位，不等待末粒消失。
                    let mut g = Generator::new(
                        a,
                        &path,
                        owner,
                        &mut self.random,
                        pos.map(|v| v as f32),
                        right,
                        now,
                    )?;
                    g.ends_owner = true;
                    self.generators.push(g);
                }
                Command::AttachedParticle(path) => {
                    self.attach(a, &path, owner, pos, right, now)?;
                }
                Command::FollowingParticle(path, offset) => {
                    let mut g = Generator::new(
                        a,
                        &path,
                        owner,
                        &mut self.random,
                        pos.map(|v| v as f32),
                        right,
                        now,
                    )?;
                    g.attached = Some(offset);
                    self.generators.push(g);
                }
                Command::Particle(path, offset) => {
                    let position = std::array::from_fn(|k| {
                        pos[k] as f32 + offset[k] as f32 * if k == 0 && !right { -1. } else { 1. }
                    });
                    let g =
                        Generator::new(a, &path, owner, &mut self.random, position, right, now)?;
                    let doc = match &g.source {
                        Source::Passive(e) => &e.particle,
                        Source::Graphics(g) => &g.document,
                    };
                    if let Some(s) = &doc.sound {
                        world
                            .outputs
                            .push((owner, pos, right, Command::Sound(s.clone())));
                    }
                    self.generators.push(g);
                }
                Command::Create(c) => {
                    let mut position = c.position.map(|v| v as f32);
                    if !c.map_position {
                        if c.my_direction && !right {
                            position[0] = -position[0];
                        }
                        for k in 0..3 {
                            position[k] += pos[k] as f32;
                        }
                    } else if c.object_z {
                        position[2] += pos[2] as f32;
                    }
                    let definition = ObjectDefinition::load(a, c.index)?;
                    let direction = c.direction.unwrap_or_else(|| right.into());
                    let facing = direction.initial_right();
                    let particle = if c.particle.is_empty() {
                        None
                    } else {
                        let d = ParticleDocument::parse_for_playback(&a.read(&c.particle)?)?;
                        ensure!(
                            d.diagnostics.is_empty(),
                            "invalid ACT movement particle {}",
                            c.particle
                        );
                        Some(std::sync::Arc::new(d))
                    };
                    if c.warning.is_some() {
                        world.act_warning(a, definition.into(), particle, &c, direction, now)?;
                    } else if let Some(parent) = c.parent {
                        let net = c.controller.context("missing ACT controller")?[0];
                        if let Some(particle) = particle {
                            world.create_moving(
                                crate::passive_object::ObjectSpawn {
                                    definition: definition.into(),
                                    level: c.level,
                                    master: c.master,
                                },
                                particle,
                                c.position,
                                facing,
                                now,
                                Some((parent, net)),
                            )?;
                        } else {
                            world.send_child(
                                parent,
                                net,
                                crate::passive_object::ObjectSpawn {
                                    definition: definition.into(),
                                    level: c.level,
                                    master: c.master,
                                },
                                c.position,
                                direction,
                                now,
                            )?;
                        }
                    } else {
                        let rotation = particle
                            .as_ref()
                            .map_or([0.; 3], |p| p.rotation.map(|v| v as f32));
                        let spawn = Spawn {
                            object: 0,
                            at: now,
                            position,
                            rotation,
                            variation: Default::default(),
                        };
                        world.spawn_registered(
                            crate::passive_object::ObjectSpawn {
                                definition: definition.into(),
                                level: c.level,
                                master: c.master.or_else(|| Some(world.local_key(owner))),
                            },
                            particle,
                            ParticleMotion::new(spawn, facing),
                            false,
                            None,
                        )?;
                    }
                }
                _ => world.outputs.push((owner, pos, right, cmd)),
            }
        }
        self.advance_instances(world, now)
    }

    /// 安装外层帧样本，不按发射器、角色或房间另计帧率。
    pub fn configure(&mut self, frame: EffectFrame, random: &ParticleRandom) {
        self.settings = frame;
        self.quality = frame.grade;
        self.random = random.clone();
    }

    /// 从角色运行时复用伤害等调用点的全局状态和时钟，允许离线校验注入时钟。
    pub(crate) fn bind_random(&mut self, damage: &crate::character::damage::DamageRuntime) {
        self.random = ParticleRandom {
            state: damage.random.clone(),
            clock: damage.clock,
        };
    }

    /// 保留独立播放时的手动档入口。
    pub fn set_effect_rate(&mut self, value: u32) {
        if value <= 3 {
            self.quality = value as usize;
        }
    }

    /// 同一帧中的跟随粒子与场景发射使用完全相同的分档。
    pub fn frame(&self) -> EffectFrame {
        EffectFrame {
            grade: self.quality,
            ..self.settings
        }
    }

    /// 93B340 在创建时抽取刷新间隔，不等到第一批运动块发射。
    pub fn emitter(&mut self, now: i32) -> Emitter {
        Emitter::scene(now, self.random.next_value())
    }

    /// 场景纯显示发射与 ACT 指令共用同一个物理、播放和回收循环。
    pub(crate) fn advance_instances(&mut self, world: &mut ObjectWorld, now: i32) -> Result<()> {
        let frame = self.frame();
        let mut current = 0;
        while current < self.generators.len() {
            if self.generators[current].advance(
                world,
                &mut self.particles,
                now,
                frame,
                &mut self.random,
            )? {
                current += 1;
            } else {
                let g = self.generators.remove(current);
                if g.ends_owner
                    && let Some(owner) = g.owner
                {
                    world.finish_gas(owner)?;
                }
            }
        }
        // 先推进，再稳定压缩一次，避免整批到期时反复搬移后续粒子。
        let mut error = None;
        self.particles.retain_mut(|p| {
            if error.is_some() {
                return true;
            }
            match p.advance(now) {
                Ok(alive) => alive,
                Err(e) => {
                    error = Some(e);
                    true
                }
            }
        });
        if let Some(e) = error {
            return Err(e);
        }
        Ok(())
    }
}
impl Particle {
    /// 同一粒子的动画和运动使用同一帧时间。
    fn advance(&mut self, now: i32) -> Result<bool> {
        let p = self;
        // 522D96、523217 每帧重设运动块的原点，再按原年龄计算 PTL 位移。
        if let Some(binding) = &p.attachment {
            p.motion.spawn.position = binding.offset.resolve(binding.parent.get());
        }
        let alive = p.motion.advance(&p.document, now)?;
        if let Some(layer)=p.overlay.as_mut() {
            layer.1.advance(now)?;
        }
        let done = if let Visual::Animation(_, clock) = &mut p.visual {
            clock.advance(now)?;
            clock.finished && p.document.life.unwrap_or_default() == 0
        } else {
            false
        };
        Ok(alive && !done)
    }
    /// 9134E4 与场景共用图层表，913D50 默认普通层。
    pub fn layer(&self) -> Result<dnf_pvf::town::Layer> {
        use dnf_pvf::town::Layer;
        self.document
            .layer
            .as_deref()
            .map(Layer::parse)
            .transpose()
            .map(|v| v.unwrap_or(Layer::Normal))
    }
}
