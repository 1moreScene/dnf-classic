//! 场景粒子管理。一次创建请求独立持有生成时钟，已生成粒子的寿命与生成器分开。
use crate::global::animation::{AnimationProc, CreateAnimation, IsEnd, SetfRotateAngle};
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
#[cfg(test)]
#[path = "particle_scene/particle_scene_test.rs"]
mod tests;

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
    Image(Arc<str>, i32),
    Animation(Arc<str>, Arc<AnimationClip>),
}
/// 解析后的图像粒子资源只保存不可变数据。同一组 ANI 可由任意数量的发射器共享。
#[derive(Clone)]
pub struct GraphicSource {
    /// 原 881831…88191F 将本次抽到的同一张图写入粒子的每一帧。
    image: Option<(String, i32)>,
    /// 只由声明按批次顺序写帧的有限发射器提供，不能额外消耗随机数。
    indexed_image:Option<String>,
    overlay: Option<(String,Arc<AnimationClip>,String)>,
    overlay_order: i32,
    angle_offset: Option<f32>,
    scale: f32,
    document: Arc<ParticleDocument>,
    graphics: Vec<Graphic>,
    paired_animations: Vec<(Graphic, (String, Arc<AnimationClip>, String))>,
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
                crate::global::animation::SetFrameDelayTime(frame, delay);
            }
        }
    }

    /// 88187C 图集和子图数量由实际创建者提供，场景对每个实例独立抽样一次。
    pub(crate) fn replace_images(&mut self, image: String, count: i32, scale: f32) {
        self.image = Some((image, count));
        self.scale = scale;
    }

    /// 626D5B、626E8F 按 ANI 自身的帧表绘制附加层，不覆盖为主粒子抽取的 IMG。
    pub(crate) fn animation_layer(&mut self, path: &str, clip: Arc<AnimationClip>) {
        self.overlay = Some((path.into(), clip, String::new()));
    }

    /// 64DC54、64DC88 按层号附加 ANI，并把运动轴投影角及偏移同步给主图和附层。
    pub(crate) fn oriented_layer(&mut self, path:&str, clip:Arc<AnimationClip>, order:i32, offset:f32){
        self.animation_layer(path,clip);
        self.overlay_order=order;
        self.angle_offset=Some(offset);
    }

    /// 6428A0 将附层和主图绑定到同一粒子、同一张随机下标，保留独立的 ANI 时钟。
    pub(crate) fn image_layer(&mut self, a:&Archive, path:&str, image:&str)->Result<()> {
        let clip=AnimationClip::from_animation(&Animation::parse_for_playback(&a.read(path)?)?)?;
        self.overlay=Some((path.into(),Arc::new(clip),image.into()));
        Ok(())
    }

    /// 6B09D7、6B0D00、6B18D2。空槽 PTL 在 +5C 返回后为一批中的每个粒子抽取一对 ANI。
    pub(crate) fn paired_animations(a:&Archive, path:&str, pairs:&[(String,String)], order:i32)->Result<Arc<Self>> {
        let mut source=Self::load(a,path)?;
        let g=Arc::make_mut(&mut source);
        ensure!(matches!(g.graphics.as_slice(),[Graphic::Empty])&&!pairs.is_empty(),"invalid particle animation pairs");
        let clip=|name:&str| -> Result<Arc<AnimationClip>> {
            Ok(Arc::new(AnimationClip::from_animation(&Animation::parse_for_playback(&a.read(name)?)?)?))
        };
        for (main,overlay) in pairs {
            g.paired_animations.push((Graphic::Animation(main.as_str().into(),clip(main)?),
                (overlay.clone(),clip(overlay)?,String::new())));
        }
        g.overlay_order=order;
        Ok(source)
    }

    /// 预载重复使用的图像粒子，物理和动画时钟仍按每个实例独立创建。
    pub fn load(a: &Archive, path: &str) -> Result<Arc<Self>> {
        let d = crate::global::particle::GetParticleInfo(a, path)?;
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
                graphics.push(Graphic::Animation(path.into(), Arc::new(clip)));
            } else {
                ensure!(*index >= 0, "invalid PTL image frame");
                graphics.push(Graphic::Image(name.as_str().into(), *index));
            }
        }
        Ok(Arc::new(Self {
            image: None,
            indexed_image:None,
            overlay: None,
            overlay_order: 0,
            angle_offset: None,
            scale: 1.,
            document: Arc::new(d),
            graphics,
            paired_animations:Vec::new(),
        }))
    }
}
pub enum Visual {
    Empty,
    Image(Arc<str>, i32),
    Animation(Arc<str>, CNRDAnimation),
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
    pub overlay_order: i32,
    pub scale: f32,
    pub motion: ParticleMotion,
    pub visual: Visual,
    pub document: Arc<ParticleDocument>,
}
struct Generator {
    attached: Option<[i32; 3]>,
    ends_owner: bool,
    owner: Option<u32>,
    // 仅作查找起点。实例表压缩、交换或换房后仍须核对本地对象编号。
    owner_index: usize,
    source: Source,
    clock: Emitter,
    position: [f32; 3],
    right: bool,
}
impl ParticleScene {
    /// 按场景复用同一路径的图形 PTL 和 ANI。每次请求仍创建独立时钟，物件模板不进入图形缓存。
    fn generator(
        &mut self,
        a: &Archive,
        path: &str,
        owner: u32,
        position: [f32; 3],
        right: bool,
        now: i32,
    ) -> Result<Generator> {
        let source = if let Some(source) = self.graphics.get(path) {
            Source::Graphics(source.clone())
        } else {
            let d = crate::global::particle::GetParticleInfo(a, path)?;
            ensure!(d.diagnostics.is_empty(), "{path}: {:?}", d.diagnostics);
            match d.kind.as_str() {
                "[passive object]" => Source::Passive(ObjectEmitter::load(a, path)?),
                "[animation]" => {
                    let source = GraphicSource::from_document(a, path, d)?;
                    self.graphics.insert(path.to_owned(), source.clone());
                    Source::Graphics(source)
                }
                other => anyhow::bail!("{path}: unsupported particle type {other}"),
            }
        };
        Ok(Generator {
            attached: None,
            ends_owner: false,
            owner: Some(owner),
            owner_index: 0,
            position,
            right,
            source,
            clock: self.emitter(now),
        })
    }

    /// 物件表内的持续发射器共用本地编号。4ABEE3 更新跟随位置，6B7511 的气体只设置初始位置。
    fn object_generator(
        &mut self, a: &Archive, world: &ObjectWorld, owner: u32, pos: [i32; 3],
        right: bool, command: Command, now: i32,
    ) -> Result<Generator> {
        let (path, offset) = match command {
            Command::AttachedParticle(path) => (path, Some([0; 3])),
            Command::FollowingParticle(path, offset) => (path, Some(offset)),
            Command::GasParticle(path) => (path, None),
            _ => unreachable!(),
        };
        let mut g = self.generator(a, &path, owner, pos.map(|v| v as f32), right, now)?;
        if let Some(offset) = offset {
            g.bind(world, offset);
        } else {
            // 6B756D 读取发射器的完成位，不等待末粒消失。
            g.ends_owner = true;
        }
        Ok(g)
    }
}
impl Generator {
    /// 6B8B40…6B8BD4 对每个发射器的三轴两组运动参数先作有符号乘法再除以 100。
    /// 6B8A10…6B8A2C 只调整新发射的动画。共用的 PTL 与 ANI 继续保留原值。
    fn bind(&mut self, world: &ObjectWorld, offset: [i32; 3]) {
        self.attached = Some(offset);
        let Some(percent) = crate::global::object::GetMoveParent(world, self.owner, &mut self.owner_index)
            .and_then(|o| o.attached_particle_percent())
        else {
            return;
        };
        if percent == 100 {
            return;
        }
        let Source::Graphics(source) = &mut self.source else {
            return;
        };
        let source = Arc::make_mut(source);
        source.scale *= f32::from(percent) * 0.01;
        if source
            .document
            .axes
            .iter()
            .any(|a| a.first != [0; 2] || a.second != [0; 2])
        {
            for axis in &mut source.parameters().axes {
                for v in axis.first.iter_mut().chain(&mut axis.second) {
                    *v = v.wrapping_mul(i32::from(percent)) / 100;
                }
            }
        }
    }

    /// 达到数量或时间上限停止生成，未设上限的连续生成器随来源消亡。
    fn advance(
        &mut self,
        world: &mut ObjectWorld,
        particles: &mut Vec<Particle>,
        batch: &mut Vec<Spawn>,
        now: i32,
        frame: EffectFrame,
        rng: &mut ParticleRandom,
    ) -> Result<bool> {
        let elapsed = now.wrapping_sub(self.clock.origin_ms);
        if elapsed < 0 {
            return Ok(true);
        }
        let doc = match &self.source {
            Source::Passive(creator) => &creator.particle,
            Source::Graphics(g) => &g.document,
        };
        // 93DF20 单批的每一粒都用发射器年龄。即使此刻从零倍率恢复，过期批次也不会
        // 再取样或选图。会触发宿主销毁的气体及物件发射仍按原完成位处理。
        if !self.ends_owner
            && matches!(self.source, Source::Graphics(_))
            && doc.frequency == Some(-1.)
            && doc.life.is_some_and(|life| life > 0 && elapsed >= life)
        {
            return Ok(false);
        }
        // 无上限的连续生成器只在来源存活期间发射，有限的销毁特效可独立播放。
        let parent = if self.ends_owner
            || self.attached.is_some()
            || matches!(self.source, Source::Passive(_))
            || (doc.max_count <= 0 && doc.max_time <= 0)
        {
            crate::global::object::GetMoveParent(world, self.owner, &mut self.owner_index).map(|o| o.position())
        } else {
            None
        };
        if self.ends_owner && parent.is_none() {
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
        let frame = EffectFrame {
            local_owner: frame.local_owner && self.owner.is_none(),
            ..frame
        };
        match &self.source {
            Source::Passive(creator) => {
                let spawns =
                    self.clock
                        .advance_frame(doc, now, self.position, self.right, frame, || {
                            rng.next_value()
                        })?;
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
                self.clock.advance_into(
                    doc,
                    now,
                    self.position,
                    self.right,
                    frame,
                    || rng.next_value(),
                    batch,
                )?;
                g.create(particles, batch, self.right, None, rng)?;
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
        spawns: &[Spawn],
        right: bool,
        image_rate: Option<[f32; 2]>,
        rng: &mut ParticleRandom,
    ) -> Result<()> {
        let g = self;
        for (ordinal,&spawn) in spawns.iter().enumerate() {
            let rotation=g.angle_offset.map_or(0.,|offset|crate::particle::screen_rotation_offset([spawn.rotation[0],spawn.rotation[1]],offset));
            let (graphic,overlay)=if g.paired_animations.is_empty() {
                (&g.graphics[spawn.object],g.overlay.as_ref())
            } else {
                let i=rng.next_value() as usize % g.paired_animations.len();
                let (graphic,overlay)=&g.paired_animations[i];
                (graphic,Some(overlay))
            };
            let visual = match graphic {
                // ADABA7..ADABCD 无帧时动画结束。有独立寿命的运动块仍继续推进。
                Graphic::Missing(_) if g.document.life.unwrap_or_default() == 0 => continue,
                Graphic::Missing(_) | Graphic::Empty => Visual::Empty,
                Graphic::Animation(path, clip) => {
                    let mut animation = CreateAnimation(clip.clone(), spawn.at)?;
                    animation.image_rate = image_rate;
                    SetfRotateAngle(&mut animation, rotation);
                    Visual::Animation(path.clone(), animation)
                }
                Graphic::Image(path, frame) => Visual::Image(path.clone(), *frame),
            };
            particles.push(Particle {
                attachment: None,
                image:g.indexed_image.as_ref().map(|name|(name.clone(),ordinal as i32)).or_else(||g.image.as_ref()
                    .map(|(name,count)|(name.clone(),(rng.next_value()%*count as u32) as i32))),
                overlay_order:g.overlay_order,
                overlay: match overlay {
                    Some((path, clip, img)) => {
                        let mut layer = CreateAnimation(clip.clone(), spawn.at)?;
                        SetfRotateAngle(&mut layer, rotation);
                        Some(Box::new((path.clone(),layer,img.clone())))
                    }
                    None => None,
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
                offset: crate::global::motion::moveWithParent(p.motion.spawn.position.map(|v| v as i32), origin),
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
        clock.advance_into(
            d,
            now,
            origin,
            right,
            self.frame(),
            || self.random.next_value(),
            &mut self.batch,
        )?;
        g.create(
            &mut self.particles,
            &self.batch,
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
    /// 以相机中心发射的纯图形 PTL 保留原始创建宽度，切换画幅时从原值换算。
    screen_area: Option<i32>,
    pub scale:f32,
    pub start:i32,
    /// 原类按当前状态决定是否调用+5C，暂停期间保留原生成时钟。
    pub enabled:bool,
    clock: Option<Emitter>,
}

#[allow(non_snake_case)]
impl MotionEmitter {
    /// A307 取此发射器实际使用的 PTL 参数，只读，不重复加载原文件。
    fn getParticleInfo(&self) -> &ParticleDocument {
        &self.source.document
    }

    /// A308 450D40 只更新下一次发射的三轴原点，已生成粒子的运动保持独立。
    pub(crate) fn SetPos(&mut self, point: [i32; 3]) {
        self.point = point;
    }

    /// 同一份 PTL 在不同原点使用独立发射时钟，共享不可变资源。
    pub(crate) fn new(source:&Arc<GraphicSource>,point:[i32;3],scale:f32,start:i32)->Self {
        Self {source:source.clone(),point,screen_area:None,scale,start,enabled:true,clock:None}
    }

    /// 48F660、48F6C0 取粒子层的相机偏移。水平起点为画面中心，纵向保留调用方的原偏移。
    pub(crate) fn screen_centered(source: &Arc<GraphicSource>, y: i32, start: i32) -> Self {
        let mut stream = Self::new(source, [0, y, 0], 1., start);
        stream.screen_area = Some(stream.getParticleInfo().area[0]);
        stream
    }

    /// 只改新一批的发射原点和随机范围，已生成的粒子沿用自身的世界运动块。
    fn emission_point(&mut self, frame: EffectFrame) -> [i32; 3] {
        use crate::world::{VIEW_WIDTH, WORLD_Y_OFFSET};
        let Some(area) = self.screen_area else { return self.point };
        let [x, y] = frame.layer_origin(self.getParticleInfo()).unwrap_or([0, WORLD_Y_OFFSET]);
        let width = (area * frame.view_width + VIEW_WIDTH / 2) / VIEW_WIDTH;
        if self.getParticleInfo().area[0] != width {
            Arc::make_mut(&mut self.source).parameters().area[0] = width;
        }
        [frame.view_width / 2 - x, self.point[1] + WORLD_Y_OFFSET - y, self.point[2]]
    }

    /// 456910 只重启发射时钟，已交给场景的粒子保留各自的寿命。
    pub(crate) fn Restart(&mut self, now: i32) {
        self.start = now;
        if let Some(clock) = &mut self.clock {
            clock.restart(now);
        }
    }
}

pub struct ParticleScene {
    graphics: std::collections::BTreeMap<String, Arc<GraphicSource>>,
    batch: Vec<Spawn>,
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
            graphics: Default::default(),
            batch: Vec::new(),
            generators: Vec::new(),
            particles: Vec::new(),
            quality: 0,
            settings: Default::default(),
            random: Default::default(),
        }
    }
}
impl ParticleScene {
    /// 520160 将 PTL 产生的实例逐个登记在当前场景。5504B0 换房仅移交选中的实体。
    /// 保留模板、画质和随机状态，角色或附加状态持有的连续发射时钟仍由原持有者推进。
    pub(crate) fn reset_for_room(&mut self) {
        self.generators = Vec::new();
        self.particles = Vec::new();
        self.batch = Vec::new();
    }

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
        // 裸 ANI 共用空 PTL 声明，时钟、位置和帧状态仍由每个粒子持有。
        static BARE: std::sync::LazyLock<Arc<ParticleDocument>> = std::sync::LazyLock::new(Arc::default);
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
            overlay_order: 0,
            scale: 1.,
            motion: ParticleMotion::new(spawn, true),
            visual: Visual::Animation(path.into(), CreateAnimation(clip.clone(), at)?),
            document: BARE.clone(),
        });
        Ok(self.particles.last_mut().unwrap())
    }

    /// AF0843…AF09B7 的临时粒子发生器只调用一次 +5C，提交本批后立即销毁。
    /// 450D40 写绝对中心，持续喷射依靠后续 ACT 再次触发，不能留下无限发射器。
    fn emit_monster_particle(
        &mut self,
        a: &Archive,
        world: &mut ObjectWorld,
        path: &str,
        owner: u32,
        pos: [i32; 3],
        offset: [i32; 3],
        right: bool,
        now: i32,
    ) -> Result<()> {
        let point = std::array::from_fn(|k| pos[k] + offset[k]);
        let mut generator = self.generator(a, path, owner, point.map(|n| n as f32), right, now)?;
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
            world
                .outputs
                .push((owner, pos, right, Command::Sound(s.clone())));
        }
        let frame = self.frame();
        let first = self.particles.len();
        generator.advance(
            world,
            &mut self.particles,
            &mut self.batch,
            now,
            frame,
            &mut self.random,
        )?;
        self.advance_particles(first, now)
    }

    /// 6BC08B..6BC0E1 让发射器跟随怪物物件。各怪物的本地编号独立，已发射的粒子进入公共场景。
    pub fn advance_monster_particles(
        &mut self,
        pvf: &Archive,
        world: &mut ObjectWorld,
        local: &mut Option<Box<Self>>,
        now: i32,
    ) -> Result<()> {
        let emitter = |c: &Command| {
            matches!(c, Command::AttachedParticle(_) | Command::FollowingParticle(..)
                | Command::GasParticle(_) | Command::Particle(..) | Command::ParticleAt(_))
        };
        if !world.outputs.is_empty() {
            let commands: Vec<_> = world.outputs.extract_if(.., |v| emitter(&v.3)).collect();
            for (owner, pos, right, cmd) in commands {
                match cmd {
                    Command::AttachedParticle(_) | Command::FollowingParticle(..) | Command::GasParticle(_) => {
                        let g = self.object_generator(pvf, world, owner, pos, right, cmd, now)?;
                        let scene = local.get_or_insert_with(Box::default);
                        scene.generators.push(g);
                    }
                    Command::Particle(path, offset) => self
                        .emit_monster_particle(pvf, world, &path, owner, pos, offset, right, now)?,
                    Command::ParticleAt(path) => {
                        // 4ADC33 交付时来源可能已经移除，和角色物件一样只推进新产生的这一批。
                        let first = self.particles.len();
                        self.emit_graphic_once(pvf, world, owner, pos, right, &path, None, now)?;
                        self.advance_particles(first, now)?;
                    }
                    _ => unreachable!(),
                }
            }
        }
        let Some(scene) = local.as_mut() else {
            return Ok(());
        };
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
        crate::global::particle::CreateParticle(self, source, point, right, now);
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
            owner_index: 0,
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

    /// 按路径共享图形 PTL 与 ANI。调用者改写图像或发射参数时只复制本次使用的声明。
    fn graphic_source(&mut self, a: &Archive, path: &str) -> Result<Arc<GraphicSource>> {
        if let Some(source) = self.graphics.get(path) {
            return Ok(source.clone());
        }
        let source = crate::global::particle::CreateParticleCreater(a, path)?;
        self.graphics.insert(path.to_owned(), source.clone());
        Ok(source)
    }

    /// 地图显示粒子随地图释放，不查找同号的战斗对象。
    pub fn emit_map(&mut self, a: &Archive, path: &str, position: [i32; 3]) -> Result<()> {
        let source = self.graphic_source(a, path)?;
        self.emit_graphics(source, position, 0);
        Ok(())
    }

    /// 610710 → 5EF130 的 CNParticleFactory 只在首次更新时按 [int data] 第三项展开。
    /// 621C13..621C89 用地砖总宽除以原创建宽度的整数商调整密度，并将横坐标置于地图中心。
    pub fn emit_map_object(
        &mut self,
        a: &Archive,
        path: &str,
        mut position: [i32; 3],
        index: u32,
        data: &[i32],
        map_width: i32,
    ) -> Result<()> {
        let factory = matches!(index, 1..=9 | 13..=21 | 51 | 52);
        if !factory && index != 1053 {
            return self.emit_map(a, path, position);
        }
        // 6220BC、621AF8 把 +880 交给 +0C。93DD21 将它加到发射时钟，不改变地图时钟。
        let elapsed = if factory { data.first().copied().unwrap_or_default() } else { 0 };
        let mut source = self.graphic_source(a, path)?;
        if !factory {
            // 62D400 只在入图执行一次 +5C，62D3F0 不继续发射。留下场景粒子，释放发射器。
            self.emit_once(&source, position, true, 0)?;
            return Ok(());
        }
        if data.get(2) == Some(&1) {
            let doc = Arc::make_mut(&mut source).parameters();
            ensure!(doc.area[0] > 0 && map_width > 0, "invalid CNParticleFactory width");
            let copies = map_width / doc.area[0];
            if let Some(freq) = &mut doc.frequency && *freq != -1. {
                *freq *= copies as f32;
            }
            doc.max_count = doc.max_count.wrapping_mul(copies);
            doc.area[0] = map_width;
            position[0] = map_width / 2;
        }
        // 621CCC 和 62D45D 都经 +28 覆盖三轴，局部鱼群、气泡和灯光同样不叠加 creation pos。
        crate::global::particle::CreateParticle(self, &source, position, true, elapsed.wrapping_neg());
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
            owner_index: 0,
            source: Source::Graphics(source),
            clock: Emitter::scene(now, self.random.next_value()),
            position: position.map(|v| v as f32),
            right: true,
        });
    }
    /// 6951D0、695340 等原生实例在自己的运动更新后发射。角色、地图和怪物只在所属表推进一次。
    pub(crate) fn advance_motion_emitters(&mut self, obj: &mut crate::passive_object::PassiveObject, now:i32) -> Result<()> {
        if obj.dead || obj.motion_emitters.is_empty() {return Ok(());}
        // 678E3A..678EEA 弹体运动之后才把发射点交给粒子流，已经发出的粒子不再跟随。
        let shot=obj.gunner_bullet.then(||obj.position());
        for stream in &mut obj.motion_emitters {
            if let Some(point)=shot {crate::global::particle::SetCNRDObjectParticlePos(stream, point);}
            if !stream.enabled {continue;}
            let point = stream.emission_point(self.frame());
            let clock=stream.clock.get_or_insert_with(||self.emitter(stream.start));
            let first=self.particles.len();
            self.emit_directed(&stream.source,clock,point,obj.motion.right,now,None)?;
            for particle in &mut self.particles[first..] {
                particle.scale*=stream.scale;
            }
        }
        obj.motion_emitters.retain(|e|e.clock.as_ref().is_none_or(|c|!c.complete()));
        Ok(())
    }
    /// 656CFD、688215、694A4F 只执行一次 +5C，520160 接收该批实例。
    /// +28 已写入世界坐标。宿主同帧注销不撤回本批，零档也不排队等待下一帧。
    pub(crate) fn emit_once(
        &mut self,
        source: &Arc<GraphicSource>,
        point: [i32; 3],
        right: bool,
        now: i32,
    ) -> Result<()> {
        let mut clock = self.emitter(now);
        self.emit_directed(source, &mut clock, point, right, now, None)?;
        Ok(())
    }

    /// 角色、怪物和地图物件都在这一帧消费 +5C 的结果，声音与可选图集沿用原发射位置。
    fn emit_graphic_once(
        &mut self,
        a: &Archive,
        world: &mut ObjectWorld,
        owner: u32,
        pos: [i32; 3],
        right: bool,
        path: &str,
        image: Option<String>,
        now: i32,
    ) -> Result<()> {
        let mut source = self.graphic_source(a, path)?;
        if image.is_some() {
            Arc::make_mut(&mut source).indexed_image = image;
        }
        self.emit_once(&source, pos, right, now)?;
        if let Some(sound) = &source.document.sound {
            world.outputs.push((owner, pos, right, Command::Sound(sound.clone())));
        }
        Ok(())
    }

    /// 消费发射请求。新对象的行为在下一轮收集，避免相互引用的脚本递归创建。
    pub fn advance(&mut self, a: &Archive, world: &mut ObjectWorld, now: i32) -> Result<()> {
        world.resolve_directed(now)?;
        for obj in world.instances.iter_mut().filter(|obj|!obj.dead) {
            // 6B7910 在每个地火实例上推进粒子。MAP 创建物由控制席对象表持有，怪物表有自己的入口。
            // 67DC81、67DFB5 属于施法者物件的区域粒子，不改变 4FAF50 的控制席。
            if obj.character_native_particles() {
                obj.native_particles(self,now)?;
            }
            obj.emit_nen_blast(self,&mut world.effects,now)?;
            self.advance_motion_emitters(obj,now)?;
        }
        world.collect_outputs();
        // 没有创建命令时保留原有输出，避免把每条声音、震屏通知搬到一个新向量。
        if !world.outputs.iter().any(|v| {
            matches!(
                v.3,
                Command::GasParticle(_)
                    | Command::ParticleAt(_)
                    | Command::IndexedParticle(..)
                    | Command::AttachedParticle(_)
                    | Command::FollowingParticle(..)
                    | Command::Particle(..)
                    | Command::Create(_)
            )
        }) {
            return self.advance_instances(world, now);
        }
        let mut commands = std::mem::take(&mut world.outputs);
        for (owner, pos, right, cmd) in commands.drain(..) {
            match cmd {
                Command::IndexedParticle(path, image) => self
                    .emit_graphic_once(a, world, owner, pos, right, &path, Some(image), now)?,
                Command::ParticleAt(path) => self
                    .emit_graphic_once(a, world, owner, pos, right, &path, None, now)?,
                Command::AttachedParticle(_) | Command::FollowingParticle(..) | Command::GasParticle(_) => {
                    let g = self.object_generator(a, world, owner, pos, right, cmd, now)?;
                    self.generators.push(g);
                }
                Command::Particle(path, offset) => {
                    let position = std::array::from_fn(|k| {
                        pos[k] as f32 + offset[k] as f32 * if k == 0 && !right { -1. } else { 1. }
                    });
                    let g = self.generator(a, &path, owner, position, right, now)?;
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
                        let d = crate::global::particle::GetParticleInfo(a, &c.particle)?;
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
                        crate::global::projectile::AddObject(world,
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
        if world.outputs.is_empty() {
            world.outputs = commands;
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

    /// 延迟发射期间粒子列表可以为空，检查退场时还要确认没有等待发射的生成器。
    pub fn generator_count(&self) -> usize {
        self.generators.len()
    }

    /// 场景发射器和运动物件持有的轨迹发射器分开管理，统计时各计一次。
    pub fn generator_count_with_objects(&self, world: &ObjectWorld) -> usize {
        self.generator_count()
            + world.instances.iter().map(|o| o.motion_emitters.len()).sum::<usize>()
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
        if self.generators.is_empty() && self.particles.is_empty() {
            // 连续发射期间复用峰值容量。完整空闲帧归还批量死亡特效占用的空间。
            self.reset_for_room();
            return Ok(());
        }
        let frame = self.frame();
        let mut result = Ok(());
        // 按登记顺序推进和注销，气体结束对后续生成器立即可见。批量到期只做一次稳定压缩。
        self.generators.retain_mut(|g| {
            if result.is_err() {
                return true;
            }
            match g.advance(
                world,
                &mut self.particles,
                &mut self.batch,
                now,
                frame,
                &mut self.random,
            ) {
                Ok(true) => true,
                Ok(false) => {
                    if g.ends_owner
                        && let Some(owner) = g.owner
                    {
                        result = world.finish_gas(owner);
                    }
                    false
                }
                Err(e) => {
                    result = Err(e);
                    true
                }
            }
        });
        result?;
        self.advance_particles(0, now)
    }

    /// 临时怪物发射只推进追加的部分，不能再次推进同帧更早提交的粒子。
    fn advance_particles(&mut self, first: usize, now: i32) -> Result<()> {
        let mut result = Ok(());
        let mut keep = |p: &mut Particle| {
            if result.is_err() {
                return true;
            }
            match p.advance(now) {
                Ok(alive) => alive,
                Err(e) => {
                    result = Err(e);
                    true
                }
            }
        };
        if first == 0 {
            self.particles.retain_mut(keep);
        } else {
            self.particles
                .extract_if(first.., |p| !keep(p))
                .for_each(drop);
        }
        result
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
        if let Some(layer) = p.overlay.as_mut() {
            AnimationProc(&mut layer.1, now)?;
        }
        let done = if let Visual::Animation(_, clock) = &mut p.visual {
            AnimationProc(clock, now)?;
            IsEnd(clock) && p.document.life.unwrap_or_default() == 0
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

#[cfg(test)]
#[path = "particle_scene/members_test.rs"]
mod members_test;
