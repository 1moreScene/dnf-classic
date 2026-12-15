//! 场景粒子管理。一次创建请求独立持有生成时钟，已生成粒子的寿命与生成器分开。
use crate::{
    action::Command,
    animation::{AnimationClip, CNRDAnimation},
    particle::{Emitter, ParticleMotion, Spawn},
    passive_object::{ObjectDefinition, ObjectEmitter, ObjectWorld},
    random::{INITIAL_GLOBAL_RANDOM_SEED, SeededRandom},
};
use anyhow::{Result, ensure};
use dnf_pvf::{Archive, ani::Animation, particle::ParticleDocument, passive_object::relative};
use std::sync::Arc;

enum Source {
    Passive(ObjectEmitter),
    Graphics(Arc<GraphicSource>),
}
#[derive(Clone)]
enum Graphic {
    Image(String, i32),
    Animation(String, Arc<AnimationClip>),
}
/// 解析后的图像粒子资源只保存不可变数据。同一组 ANI 可由任意数量的发射器共享。
#[derive(Clone)]
pub struct GraphicSource {
    /// 原 881831…88191F 将本次抽到的同一张图写入粒子的每一帧。
    image: Option<(String, i32)>,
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

    /// 预载重复使用的图像粒子，物理和动画时钟仍按每个实例独立创建。
    pub fn load(a: &Archive, path: &str) -> Result<Arc<Self>> {
        let d = ParticleDocument::parse(&a.read(path)?)?;
        ensure!(
            d.diagnostics.is_empty() && d.kind == "[animation]",
            "invalid graphic particle {path}"
        );
        Self::from_document(a, path, d)
    }
    /// ANI 路径按 PTL 目录解析，IMG 使用图集名和帧号。
    fn from_document(a: &Archive, path: &str, d: ParticleDocument) -> Result<Arc<Self>> {
        let mut graphics = Vec::with_capacity(d.objects.len());
        for (name, index) in &d.objects {
            if *index == -1 {
                let path = relative(path, name)?;
                let clip = AnimationClip::from_animation(&Animation::parse(&a.read(&path)?)?)?;
                graphics.push(Graphic::Animation(path, Arc::new(clip)));
            } else {
                ensure!(*index >= 0, "invalid PTL image frame");
                graphics.push(Graphic::Image(name.clone(), *index));
            }
        }
        Ok(Arc::new(Self {
            image: None,
            scale: 1.,
            document: Arc::new(d),
            graphics,
        }))
    }
}
pub enum Visual {
    Image(String, i32),
    Animation(String, CNRDAnimation),
}
pub struct Particle {
    pub image: Option<(String, i32)>,
    pub scale: f32,
    pub motion: ParticleMotion,
    pub visual: Visual,
    pub document: Arc<ParticleDocument>,
}
struct Generator {
    owner: u32,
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
        position: [f32; 3],
        right: bool,
        now: i32,
    ) -> Result<Self> {
        let d = ParticleDocument::parse(&a.read(path)?)?;
        ensure!(d.diagnostics.is_empty(), "{path}: {:?}", d.diagnostics);
        let source = match d.kind.as_str() {
            "[passive object]" => Source::Passive(ObjectEmitter::load(a, path)?),
            "[animation]" => Source::Graphics(GraphicSource::from_document(a, path, d)?),
            other => anyhow::bail!("{path}: unsupported particle type {other}"),
        };
        Ok(Self {
            owner,
            position,
            right,
            source,
            clock: Emitter::new(now),
        })
    }
    /// 达到数量或时间上限停止生成，未设上限的连续生成器随来源消亡。
    fn advance(
        &mut self,
        world: &mut ObjectWorld,
        particles: &mut Vec<Particle>,
        now: i32,
        quality: usize,
        rng: &mut SeededRandom,
    ) -> Result<bool> {
        if now.wrapping_sub(self.clock.origin_ms) < 0 {
            return Ok(true);
        }
        let doc = match &self.source {
            Source::Passive(creator) => &creator.particle,
            Source::Graphics(g) => &g.document,
        };
        // 无上限的连续生成器只在来源存活期间发射，有限的销毁特效可独立播放。
        let parent = if matches!(self.source, Source::Passive(_))
            || (doc.max_count <= 0 && doc.max_time <= 0)
        {
            world
                .instances
                .iter()
                .find(|o| o.id == self.owner && !o.dead)
                .map(|o| o.position())
        } else {
            None
        };
        if doc.max_count <= 0 && doc.max_time <= 0 && parent.is_none() {
            return Ok(false);
        }
        let spawns = self
            .clock
            .advance(doc, now, self.position, self.right, quality, || {
                ((rng.next_value() >> 7) as f32) / 16777216.
            })?;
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
                for spawn in spawns {
                    let visual = match &g.graphics[spawn.object] {
                        Graphic::Animation(path, clip) => Visual::Animation(
                            path.clone(),
                            CNRDAnimation::new(clip.clone(), spawn.at)?,
                        ),
                        Graphic::Image(path, frame) => Visual::Image(path.clone(), *frame),
                    };
                    particles.push(Particle {
                        image: g.image.as_ref().map(|(name, count)| {
                            (name.clone(), (rng.next_value() % *count as u32) as i32)
                        }),
                        scale: g.scale,
                        motion: ParticleMotion::new(spawn, self.right),
                        visual,
                        document: g.document.clone(),
                    });
                }
            }
        }
        Ok(!self.clock.complete(doc, now))
    }
}
pub struct ParticleScene {
    generators: Vec<Generator>,
    pub particles: Vec<Particle>,
    pub quality: usize,
    random: SeededRandom,
}
impl Default for ParticleScene {
    /// 与游戏公共随机机制共享初始种子定义，互不改写战斗通知的随机状态。
    fn default() -> Self {
        Self {
            generators: Vec::new(),
            particles: Vec::new(),
            quality: 0,
            random: SeededRandom {
                seed: INITIAL_GLOBAL_RANDOM_SEED,
            },
        }
    }
}
impl ParticleScene {
    /// 51F090 将单个 ANI 放在世界坐标。无 PTL 时以 ANI 本身的时长回收。
    pub(crate) fn animation(
        &mut self,
        path: &str,
        clip: &Arc<AnimationClip>,
        point: [i32; 3],
        at: i32,
    ) -> Result<()> {
        let spawn = Spawn {
            object: 0,
            at,
            position: point.map(|a| a as f32),
            rotation: [0.; 3],
            rate: 1.,
        };
        self.particles.push(Particle {
            image: None,
            scale: 1.,
            motion: ParticleMotion::new(spawn, true),
            visual: Visual::Animation(path.to_owned(), CNRDAnimation::new(clip.clone(), at)?),
            document: Arc::default(),
        });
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
        let position = std::array::from_fn(|k| {
            (point[k]
                - if k == 0 && !right {
                    -doc.creation_pos[k]
                } else {
                    doc.creation_pos[k]
                }) as f32
        });
        self.generators.push(Generator {
            owner: 0,
            source: Source::Graphics(source.clone()),
            clock: Emitter::new(now),
            position,
            right,
        });
        Ok(doc.sound.clone())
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

    /// 520160 在指定时刻开始已装入的有限发射器，发射完成后保留仍在运动的实例。
    pub(crate) fn emit_graphics(
        &mut self,
        source: Arc<GraphicSource>,
        position: [i32; 3],
        now: i32,
    ) {
        self.generators.push(Generator {
            owner: 0,
            source: Source::Graphics(source),
            clock: Emitter::new(now),
            position: position.map(|v| v as f32),
            right: true,
        });
    }
    /// 消费发射请求。新对象的行为在下一轮收集，避免相互引用的脚本递归创建。
    pub fn advance(&mut self, a: &Archive, world: &mut ObjectWorld, now: i32) -> Result<()> {
        world.collect_outputs();
        let commands = std::mem::take(&mut world.outputs);
        for (owner, pos, right, cmd) in commands {
            match cmd {
                Command::Particle(path, offset) => {
                    let position = std::array::from_fn(|k| {
                        pos[k] as f32 + offset[k] as f32 * if k == 0 && !right { -1. } else { 1. }
                    });
                    let g = Generator::new(a, &path, owner, position, right, now)?;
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
                    let facing = c.direction.unwrap_or(right);
                    if c.particle.is_empty() {
                        world.create(definition.into(), position, facing, now)?;
                    } else {
                        // 此字段是给已选 OBJ 安装的运动参数，允许 PTL 没有 object 表。
                        let d = ParticleDocument::parse(&a.read(&c.particle)?)?;
                        ensure!(
                            d.diagnostics.is_empty(),
                            "invalid ACT movement particle {}",
                            c.particle
                        );
                        let spawn = Spawn {
                            object: 0,
                            at: now,
                            position,
                            rotation: d.rotation.map(|v| v as f32),
                            rate: 1.,
                        };
                        world.spawn(
                            definition.into(),
                            Some(d.into()),
                            ParticleMotion::new(spawn, facing),
                        )?;
                    }
                    if let Some(object) = world.instances.last_mut() {
                        object.level = c.level;
                    }
                }
                _ => world.outputs.push((owner, pos, right, cmd)),
            }
        }
        self.advance_instances(world, now)
    }

    /// 场景纯显示发射与 ACT 指令共用同一个物理、播放和回收循环。
    pub(crate) fn advance_instances(&mut self, world: &mut ObjectWorld, now: i32) -> Result<()> {
        let mut current = 0;
        while current < self.generators.len() {
            if self.generators[current].advance(
                world,
                &mut self.particles,
                now,
                self.quality,
                &mut self.random,
            )? {
                current += 1;
            } else {
                self.generators.remove(current);
            }
        }
        let mut current = 0;
        while current < self.particles.len() {
            let p = &mut self.particles[current];
            let alive = p.motion.advance(&p.document, now)?;
            let done = if let Visual::Animation(_, clock) = &mut p.visual {
                clock.advance(now)?;
                clock.finished && p.document.life.is_none()
            } else {
                false
            };
            if alive && !done {
                current += 1;
            } else {
                self.particles.remove(current);
            }
        }
        Ok(())
    }
}
