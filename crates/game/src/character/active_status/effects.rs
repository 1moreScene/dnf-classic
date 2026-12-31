//! 526460 绘制分派。主体暂停不应停止独立 ANI、PTL 的时钟。
use crate::global::animation::{
    AnimationSetPause, CreateAnimation, GetAnimationFrameIndex, IsEnd, ProcAnimation,
};
use super::{
    ActiveStatus::{self, *},
    ActiveStatuses,
};
use crate::{
    animation::{AnimationClip, CNRDAnimation},
    particle::Emitter,
    particle_scene::{GraphicSource, ParticleParent, ParticleScene},
    passive_object::EffectClip,
};
use anyhow::Result;
use dnf_pvf::{Archive, ani::Animation};
use std::sync::Arc;

pub struct StatusLayer {
    pub owner: Option<ActiveStatus>,
    pub path: String,
    pub animation: CNRDAnimation,
    /// 526807、5268EF 等先从屏幕纵坐标减去当前高度的比例，最后才截断。
    pub height_rate: Option<f32>,
    pub(crate) attachment_layer: Option<i32>,
    pub back: bool,
}
struct Stream {
    owner: Option<ActiveStatus>,
    source: Arc<GraphicSource>,
    clock: Emitter,
    image_rate: Option<[f32; 2]>,
    z: i32,
}
#[derive(Default)]
struct PoisonFloor {
    next: i32,
    clips: [Option<EffectClip>; 2],
}
impl PoisonFloor {
    /// 528F38..5290F5 在一次 PTL 更新后最多抽一次。命中时登记独立的地面 ANI，脱离宿主后继续播放。
    fn advance(
        &mut self,
        a: &Archive,
        scene: &mut ParticleScene,
        elapsed: i32,
        [x, y, _]: [i32; 3],
        right: bool,
        now: i32,
    ) -> Result<()> {
        if elapsed < self.next {
            return Ok(());
        }
        self.next = elapsed.saturating_add(300);
        if !scene.random_value().is_multiple_of(5) {
            return Ok(());
        }
        let index = (scene.random_value() & 1) as usize;
        let path = [
            "common/activestatus/animation/poisonfloor1.ani",
            "common/activestatus/animation/poisonfloor2.ani",
        ][index];
        let cached = &mut self.clips[index];
        if cached.is_none() {
            *cached = Some(EffectClip::load(a, path)?);
        }
        cached
            .as_ref()
            .unwrap()
            .emit(scene, [x, y, 0], right, Some("[bottom]"), now)
    }
}

#[derive(Default)]
pub(super) struct Visuals {
    particle_parent: Option<ParticleParent>,
    poison_floor: Option<Box<PoisonFloor>>,
    freeze_rate: Option<[f32; 2]>,
    pending: Vec<(Option<ActiveStatus>, i32, &'static str)>,
    pending_hits: Vec<(i32, i32, f32)>,
    hits_only: bool,
    weakness: Option<Box<[EffectClip; 2]>>,
    layers: Vec<StatusLayer>,
    streams: Vec<Stream>,
}
impl Visuals {
    /// 按原资源目录登记，首次实际绘制时才打开对应 PVF 文件。
    pub(super) fn start(&mut self, k: ActiveStatus, now: i32, first: bool) {
        // 52A284 每次附加都将上一次检查时间写为 -300。叠加不再创建一套挂件。
        if k == Poison {
            self.poison_floor.get_or_insert_with(Default::default).next = 0;
        }
        if !first {
            return;
        }
        let names: &[&str] = match k {
            Slow => &["slow"],
            Freeze => &["freeze1", "freeze2", "freeze3"],
            Poison => &["poisonparticle.ptl"],
            Stun => &["stun1", "stun2"],
            Curse => &["curseparticle.ptl"],
            Blind => &["blind1", "blind2"],
            Lightning => &["lightning"],
            Stone => &["stonecurse", "stonecursing.ptl"],
            Sleep => &["sleep"],
            Burn => &["activestatus_burndamage_effect"],
            WeaponBreak => &[
                "weaponbreaknormal",
                "weaponbreaklineardodge",
                "badeffectparticle.ptl",
            ],
            Haste => &[
                "move_speed_up",
                "attack_speed_up_back",
                "attack_speed_up_front",
            ],
            Bless => &[
                "pmattack.ptl",
                "pmdefense.ptl",
                "pattack.ptl",
                "pdefense.ptl",
            ],
            Confuse => &["confuse", "confuseglow"],
            Hold => &["hold", "hold", "hold"],
            ArmorBreak => &[
                "armorbreaknormal",
                "armorbreaklineardodge",
                "badeffectparticle.ptl",
            ],
            // 524FE7 → 524AAE 每个状态槽只保存一份循环 ANI，叠加与扣血都不重建。
            Bleeding => &["bleeding"],
            Element => &[],
        };
        self.pending
            .extend(names.iter().map(|&name| (Some(k), now, name)));
    }
    /// 52416B 暂停指定槽的独立 ANI。
    pub(super) fn pause(&mut self, kind: ActiveStatus, paused: bool, now: i32) -> Result<()> {
        for layer in self.layers.iter_mut().filter(|l| l.owner == Some(kind)) {
            AnimationSetPause(&mut layer.animation, paused, now)?;
        }
        Ok(())
    }
    /// 移除同一状态的全部挂件，不回收已经脱离主体的碎片。
    pub(super) fn end(&mut self, k: ActiveStatus, now: i32, entry: Option<&super::StatusInstance>) {
        self.pending.retain(|e| e.0 != Some(k));
        self.layers.retain(|l| l.owner != Some(k));
        self.streams.retain(|s| s.owner != Some(k));
        match k {
            Freeze => {
                // 52947A..529498、529145 超过初始时长一半时仅发射碎片。
                if entry.is_some_and(|v| v.shake_requested <= v.duration / 2) {
                    self.pending.push((None, now, "freezedie"));
                }
                self.pending.push((None, now, "freezeparticle.ptl"));
            }
            Stone => self.pending.push((None, now, "stonecursedestroy.ptl")),
            _ => {}
        }
    }
}
impl ActiveStatuses {
    /// 共用 +70 设置的角色跟随点。解除瞬间产生的粒子也要跟随到各自寿命结束。
    pub(crate) fn particle_parent(&mut self, position: [i32; 3]) -> &ParticleParent {
        let parent = self
            .visuals
            .particle_parent
            .get_or_insert_with(|| ParticleParent::new(position.into()));
        parent.set(position);
        parent
    }

    /// 523DCE..523E73 从第一受击动作首帧的裁剪宽高及 ANI 缩放计算冰层比例。
    pub fn set_freeze_frame(&mut self, size: [u16; 2], scale: [f32; 2]) {
        // D2BDF4、D29A18 存储单精度倒数，原指令在两次乘法完成后才写回单精度。
        let factors = [1.0_f32 / 130., 1.0_f32 / 140.];
        self.visuals.freeze_rate = Some(std::array::from_fn(|i| {
            (f64::from(size[i]) * f64::from(scale[i]) * f64::from(factors[i])) as f32
        }));
    }

    /// 4C1A56..4C1B25 在受击时取 +F0 高度，挂到当前受体。无异常槽，也不生成 0E。
    pub(crate) fn attach_weakness(&mut self, now: i32, height: i32, speed: f32) {
        self.visuals.pending_hits.push((now, height, speed));
    }

    /// 4BBD80 的末参为 1，主体改速时同步仍附着的命中动画。
    pub(crate) fn change_hit_speed(&mut self, speed: f32, now: i32) -> Result<()> {
        for (_, _, pending) in &mut self.visuals.pending_hits {
            *pending = speed;
        }
        for layer in &mut self.visuals.layers {
            if layer.owner.is_none() && layer.attachment_layer.is_some() {
                layer.animation.setSpeedRate(speed, now)?;
            }
        }
        Ok(())
    }

    /// 清除死亡对象的异常及通知，保留 +104 单独挂接的命中动画直至播放完毕。
    pub(crate) fn retain_hit_visuals(&mut self, alive: bool) -> bool {
        let v = &mut self.visuals;
        if alive {
            v.hits_only = false;
            return true;
        }
        // 死亡动作可能持续数十帧。只在死亡时清空一次状态表，之后只等末帧回收。
        if v.hits_only {
            return !v.pending_hits.is_empty() || !v.layers.is_empty();
        }
        v.layers.retain(|l| l.owner.is_none() && l.attachment_layer.is_some());
        if v.pending_hits.is_empty() && v.layers.is_empty() {
            return false;
        }
        let mut cleared = self.empty_like();
        cleared.visuals.hits_only = true;
        cleared.visuals.layers = std::mem::take(&mut self.visuals.layers);
        cleared.visuals.pending_hits = std::mem::take(&mut self.visuals.pending_hits);
        cleared.visuals.weakness = self.visuals.weakness.take();
        *self = cleared;
        true
    }

    /// 统一向本地和远端角色提交前后层。
    pub fn layers(&self) -> impl Iterator<Item = &StatusLayer> {
        self.visuals.layers.iter().chain(self.emp.iter().filter_map(|e|e.layer.as_ref()))
    }
    /// 只在新一组冰层即将创建时测量受击帧。解除同帧也可能直接登记碎冰。
    pub fn needs_freeze_frame(&self) -> bool {
        self.visuals.pending.iter().any(|&(owner, _, name)| {
            owner == Some(Freeze)
                || name == "freezeparticle.ptl" && self.visuals.freeze_rate.is_none()
        })
    }
    /// ANI 只更新各自时钟，绘制时再查询受体的当前高度、方向和离地坐标。
    pub fn advance_visuals(
        &mut self,
        a: &Archive,
        scene: &mut ParticleScene,
        position: [i32; 3],
        right: bool,
        now: i32,
    ) -> Result<()> {
        for e in &mut self.emp { e.advance(a, now)?; }
        let poison = self.get(Poison);
        let poison_elapsed =
            (poison.is_active() && !poison.is_paused()).then(|| poison.elapsed(Some(0)));
        let v = &mut self.visuals;
        // 状态结束只停发，已经交给场景的粒子仍要跟随宿主直到各自寿命结束。
        if let Some(parent) = &v.particle_parent {
            parent.set(position);
        }
        let mut hold = [0.85_f32, 0.55, 0.25].into_iter();
        let previous_count = v.layers.len();
        for (at, height, speed) in v.pending_hits.drain(..) {
            if v.weakness.is_none() {
                v.weakness = Some(Box::new([
                    EffectClip::load(a, "common/hiteffect/animation/weakness.ani")?,
                    EffectClip::load(a, "common/hiteffect/animation/weakness_dodge.ani")?,
                ]));
            }
            for (order, clip) in [100, 99].into_iter().zip(v.weakness.as_deref().unwrap()) {
                let mut animation = clip.start(at)?;
                animation.image_position_offset[1] = -height;
                animation.ignore_parent_direction = true;
                animation.setSpeedRate(speed, at)?;
                v.layers.push(StatusLayer {
                    path: clip.path.into(),
                    owner: None,
                    animation,
                    height_rate: None,
                    attachment_layer: Some(order),
                    back: false,
                });
            }
        }
        for (owner, at, name) in v.pending.drain(..) {
            let common = matches!(owner, Some(Haste | Bless));
            let root = if common {
                "common/commoneffect"
            } else {
                "common/activestatus"
            };
            let folder = if common { "status_effect/" } else { "" };
            if name.ends_with(".ptl") {
                let path = format!("{root}/particle/{folder}{name}");
                let source = crate::global::particle::CreateParticleCreater(a, &path)?;
                v.streams.push(Stream {
                    owner,
                    source,
                    clock: scene.emitter(at),
                    // 529290..5292B5 对本次散出的每个碎片另乘 1.5。
                    image_rate: if name == "freezeparticle.ptl" {
                        v.freeze_rate.map(|rate| rate.map(|axis| axis * 1.5))
                    } else {
                        None
                    },
                    // 5299C1、529A3D、528EDD 写入 Z+70。529AFA 仅将祝福的第一组抬高 50。
                    z: match (owner, name) {
                        (Some(Poison | Curse | WeaponBreak | ArmorBreak), _) => 70,
                        (Some(Bless), "pmattack.ptl") | (None, "freezeparticle.ptl") => 50,
                        _ => 0,
                    },
                });
            } else {
                let path = format!("{root}/animation/{folder}{name}.ani");
                let clip = AnimationClip::from_animation(&Animation::parse(&a.read(&path)?)?)?;
                let mut animation = CreateAnimation(Arc::new(clip), at)?;
                // 523E60 为三个冰层写入相同的比例，529175 将它保留给脱离角色的碎冰。
                if owner == Some(Freeze) || name == "freezedie" {
                    animation.image_rate = v.freeze_rate;
                }
                let height_rate = match owner {
                    Some(Bleeding) => Some(0.8),
                    Some(Hold) => hold.next(),
                    _ => None,
                };
                // 52A993、52AAF2 先挂普通层 1，再挂加色层 2。与贴图名称及帧效果无关。
                let attachment_layer = if matches!(owner, Some(WeaponBreak | ArmorBreak)) {
                    Some(1 + v.layers.iter().filter(|l| l.owner == owner).count() as i32)
                } else {
                    None
                };
                v.layers.push(StatusLayer {
                    path,
                    owner,
                    animation,
                    height_rate,
                    attachment_layer,
                    // 525D40、526B27、526BB3 和 526C3F 按前后层参数选择不同 ANI。
                    back: matches!(
                        name,
                        "freeze1" | "stun1" | "blind1" | "attack_speed_up_back"
                    ),
                });
            }
        }
        if v.layers.len() != previous_count {
            // 4C9F4C 倒序检查后层，4CA001 顺序检查前层。同槽的三张冰层和三条束缚保留构造次序。
            v.layers
                .sort_by_key(|layer| match (layer.owner, layer.attachment_layer) {
                    (Some(kind), _) if layer.back => (0, -(kind as i32)),
                    // 4A72A0 的正层挂接先于前层 +18C。
                    (_, Some(order)) => (1, order),
                    (Some(kind), _) => (2, kind as i32),
                    (None, _) => (3, 0),
                });
        }
        for layer in &mut v.layers {
            ProcAnimation(&mut layer.animation, now)?;
        }
        // 525D79 冰层保留前后两面，第三层结束即停止绘制。
        v.layers.retain(|l| {
            !IsEnd(&l.animation) || (l.owner == Some(Freeze) && !l.path.ends_with("/freeze3.ani"))
        });
        // 527217..527256 按石化 ANI 当前帧逐步抬高发射原点。
        let stone_z = v
            .layers
            .iter()
            .find(|l| l.owner == Some(Stone))
            .and_then(|l| GetAnimationFrameIndex(&l.animation))
            .unwrap_or_default() as i32
            * 10;
        let mut i = 0;
        while i < v.streams.len() {
            let stream = &mut v.streams[i];
            let mut anchor = position;
            anchor[2] += if stream.owner == Some(Stone) {
                stone_z
            } else {
                stream.z
            };
            // 524F94、525057 额外调用 +70。中毒、石化及解除碎片只设置发射位置。
            let alive = if matches!(stream.owner, Some(Bless | Curse | WeaponBreak | ArmorBreak)) {
                let parent = v
                    .particle_parent
                    .get_or_insert_with(|| ParticleParent::new(position.into()));
                scene.emit_attached(&stream.source, &mut stream.clock, anchor, now, parent)?
            } else {
                scene.emit_following(
                    &stream.source,
                    &mut stream.clock,
                    anchor,
                    now,
                    stream.image_rate,
                )?
            };
            if alive {
                i += 1;
            } else {
                v.streams.remove(i);
            }
        }
        if let (Some(floor), Some(elapsed)) = (&mut v.poison_floor, poison_elapsed) {
            floor.advance(a, scene, elapsed, position, right, now)?;
        }
        Ok(())
    }
}

/// 528F38 只在达到下一次检查时抽取，成功时才消耗第二个数。释放状态后地面图仍按自身 ANI 到期。
#[test]
fn status_projection_poison_floor() -> Result<()> {
    use crate::{
        particle_scene::{ParticleRandom, Visual},
        passive_object::ObjectWorld,
        random::SeededRandom,
    };
    let archive = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &Default::default(),
    )?;
    let random = ParticleRandom {
        clock: || 0,
        ..Default::default()
    };
    let mut scene = ParticleScene::default();
    scene.configure(Default::default(), &random);
    let mut floor = PoisonFloor::default();
    let mut objects = ObjectWorld::default();
    for (time, right, expected) in [
        (0, false, None),
        (300, false, Some(0)),
        (600, true, Some(1)),
    ] {
        let seed = (0..)
            .find(|&seed| {
                let mut r = SeededRandom { seed };
                (r.next_value() % 5 == 0).then(|| r.next_value() % 2) == expected
            })
            .unwrap();
        random.state.borrow_mut().seed = seed;
        let point = [100 + time, 123, 70];
        let count = scene.particles.len();
        floor.advance(&archive, &mut scene, time, point, right, time)?;
        assert_eq!(
            scene.particles.len(),
            count + usize::from(expected.is_some())
        );
        let after = random.state.borrow().seed;
        floor.advance(&archive, &mut scene, time + 299, [0; 3], !right, time + 299)?;
        assert_eq!(random.state.borrow().seed, after);
        let Some(index) = expected else { continue };
        let p = scene.particles.last().unwrap();
        let Visual::Animation(path, _) = &p.visual else {
            unreachable!()
        };
        assert!(path.ends_with(&format!("poisonfloor{}.ani", index + 1)));
        assert_eq!(p.layer()?, dnf_pvf::town::Layer::Bottom);
        assert_eq!(p.motion.position, [point[0] as f32, 123., 0.]);
        assert_eq!(p.motion.right, right);
    }
    drop(floor);
    scene.advance_instances(&mut objects, 1000)?;
    assert_eq!(scene.particles.len(), 2);
    scene.advance_instances(&mut objects, 10000)?;
    assert!(scene.particles.is_empty());
    Ok(())
}
