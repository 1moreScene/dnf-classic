//! 63B99B 怖拉修主体只提供一套攻击框，三个身体附层和沼泽不复制判定。

pub(crate) const FIRST_SPLASH: u8 = 0;
pub(crate) const STOP_SHAKE: u8 = 1;
pub(crate) const SECOND_SPLASH: u8 = 2;

use crate::global::animation::{
    GetAnimationFrameIndex, IsEnd, ProcAnimation, SetAnimationCurrentTimeByFrame,
    SetfRotateAngle,
};
use crate::global::attack::SetCurrentAttackPower;
use crate::global::motion::GetUniformVelocity;
use super::*;
use crate::particle_scene::{GraphicSource, ParticleScene, Visual};

/// 63A0C0 触发灵魂吸收的攻击本体，沼泽与附层没有该回调。
pub(crate) const BLACHE_BODY: u16 = 20054;

#[derive(Default)]
pub(crate) struct Visuals {
    pub(crate) started: bool,
    emitters: Option<Emitters>,
}

struct Emitters {
    smoke: Emitter,
    splash: Emitter,
    stage: u8,
}

// 63BC89..63BD3B 顺序读取 DBA104、DBA128、DBA150。偏移以投影后的锚点为原点。
const FLOOR: [(f32, i32, [i32; 2]); 9] = [
    (1.5, 0, [0, 0]),
    (1.2, 540, [186, -54]),
    (0.85, 810, [339, 3]),
    (1.05, 580, [214, 64]),
    (1.2, 830, [-7, 76]),
    (1.05, 560, [-202, 64]),
    (1.05, 850, [-303, 10]),
    (0.85, 520, [-243, -63]),
    (1.2, 840, [-67, -84]),
];

// 63C16A、63C1D5、63C230 分别取 DBA1F0 的类型和 DBA198 的二维偏移。
const BUBBLES: [([i32; 2], usize); 11] = [
    ([-225, 0], 0),
    ([-105, 30], 0),
    ([-285, 5], 1),
    ([-315, -7], 0),
    ([-90, -20], 0),
    ([-150, 3], 0),
    ([-45, 12], 1),
    ([-323, -12], 0),
    ([-113, -23], 1),
    ([-195, 5], 1),
    ([-250, -5], 1),
];

pub(crate) struct Blache {
    bubbles: [EffectClip; 2],
    floor: Vec<AttachedClip>,
    splashes: Vec<AttachedClip>,
    smoke: Arc<GraphicSource>,
    splash: Arc<GraphicSource>,
    start: AttachedClip,
    body: Vec<AttachedClip>,
    final_attack: AttackInfo,
}
/// 63B43E..63B770 的 +8A8 每次更新至多前进一段。镜头与粒子分开消费同一组帧阈值。
pub(crate) fn surface_stage(stage: &mut u8, frame: usize) -> Option<u8> {
    let current = *stage;
    if frame < *[3, 7, 9].get(usize::from(current))? {
        return None;
    }
    *stage += 1;
    Some(current)
}

impl Blache {
    /// 63BC89 与 63BE12 共用地面布局和前四帧的时长覆盖，不修改其它实例的 ANI。
    fn spread_clips(a: &Archive, owner: &str, path: &str) -> Result<Vec<AttachedClip>> {
        let template = AttachedClip::load(a, owner, path, 0, 1)?;
        ensure!(template.clip.frames.len() >= 4, "incomplete Blache spread");
        let mut floor = Vec::with_capacity(FLOOR.len());
        for (i, (_, delay, _)) in FLOOR.iter().copied().enumerate() {
            let mut layer = template.clone();
            layer.layer = i as i32 + 1;
            let frames = &mut Arc::make_mut(&mut layer.clip).frames;
            crate::global::animation::SetFrameDelayTime(&mut frames[0], delay);
            if delay != 0 {
                for frame in &mut frames[1..=3] {
                    crate::global::animation::SetFrameDelayTime(frame, 0);
                }
            }
            floor.push(layer);
        }
        Ok(floor)
    }

    /// 由两个 OBJ 的动作表、ATK 和粒子资料取材，进入战斗后不再解析脚本。
    pub(crate) fn load(a: &Archive) -> Result<Self> {
        let (owner, swamp) = PassiveObjectDocument::load(a, 20053)?;
        let start = AttachedClip::load(a, &owner, &swamp.motions[0], 0, 1)?;
        let floor = Self::spread_clips(a, &owner, "Animation/Blache/SwampFloor.ani")?;
        ensure!(floor[0].clip.frames.len() > 17, "incomplete Blache floor");
        let splashes = Self::spread_clips(a, &owner, "Animation/Blache/SwampSplash.ani")?;
        let mut bubbles = [
            EffectClip::load(
                a,
                "passiveobject/character/swordman/animation/blache/bubble1.ani",
            )?,
            EffectClip::load(
                a,
                "passiveobject/character/swordman/animation/blache/bubble2.ani",
            )?,
        ];
        // 63C171 初始延迟为零，63CC4C 覆写首帧。
        for clip in &mut bubbles {
            crate::global::animation::SetFrameDelayTime(&mut Arc::make_mut(&mut clip.clip).frames[0], 0);
        }
        let (owner, body) = PassiveObjectDocument::load(a, u32::from(BLACHE_BODY))?;
        let smoke = crate::global::particle::CreateParticleCreater(a, &relative(&owner, "Particle/BlacheSmoke.ptl")?)?;
        let splash = crate::global::particle::CreateParticleCreater(a, &relative(&owner, "Particle/BlacheSplash.ptl")?)?;
        ensure!(body.motions.len() >= 12, "missing Blache motions");
        let layers = [1, 2, -1, 9, 10, 1, 2, 3, 4, 5, 6, 7]
            .into_iter()
            .enumerate()
            .map(|(i, layer)| AttachedClip::load(a, &owner, &body.motions[i], 0, layer))
            .collect::<Result<_>>()?;
        let final_attack = AttackInfo::from_script(&a.read(&relative(&owner, &body.attacks[0])?)?)?;
        Ok(Self {
            start,
            floor,
            splashes,
            bubbles,
            smoke,
            splash,
            body: layers,
            final_attack,
        })
    }
    /// 63AAF1 沼泽起手使用第零动作，层号为 1，63B99B 的身体层与主体同时进入。
    pub(crate) fn begin(&self, o: &mut PassiveObject, now: i32, damage: i32) -> Result<()> {
        if o.definition.index == 20053 {
            for (clip, (scale, _, offset)) in self.floor.iter().zip(FLOOR) {
                let mut layer = clip.start(now, 0.)?;
                layer.offset = offset;
                layer.scale = scale;
                o.attached.push(layer);
            }
            o.class_sound("S_SWAMP_CREATION");
        } else {
            for clip in &self.body[..3] {
                o.attached.push(clip.start(now, 0.)?);
            }
            o.attack
                .as_mut()
                .context("missing Blache first attack")?
                .damage = damage as f32;
        }
        Ok(())
    }
    /// 63BD95..63BF92 首次更新时给每一片水面创建独立场景动画，朝向重新抽取。
    pub(crate) fn spread(
        &self,
        o: &mut PassiveObject,
        scene: &mut ParticleScene,
        now: i32,
    ) -> Result<()> {
        if scene.quality >= 2 {
            o.attached.push(self.start.start(now, 0.)?);
        }
        if scene.quality >= 1 {
            let [x, y, _] = o.position();
            for (part, (scale, _, [dx, dy])) in self.splashes.iter().zip(FLOOR) {
                let point = [x + if o.motion.right { dx } else { -dx }, y + dy, 0];
                let right = scene.random_value() % 2 == 0;
                let layer = scene.animation(&part.path, &part.clip, point, now)?;
                layer.motion.right = right;
                layer.scale = scale;
            }
        }
        Ok(())
    }

    /// 63C0BF..63C298 按进度逐个加入气泡，第 2 类播完回到第 7 帧。主体第 2 帧统一解除。
    pub(crate) fn bubbles(
        &self,
        o: &mut PassiveObject,
        scene: &mut ParticleScene,
        now: i32,
        progress: f32,
        ended: bool,
    ) -> Result<()> {
        if ended {
            o.scene_effects.clear();
            return Ok(());
        }
        let n = GetUniformVelocity(0., 12., progress as i32 - 20, 80) as usize;
        let [x, y, _] = o.position();
        let count = n.min(BUBBLES.len());
        for &([dx, dy], kind) in BUBBLES.iter().take(count).skip(o.scene_effects.len()) {
            let pos = [x + if o.motion.right { dx } else { -dx }, y + dy, 0];
            let mut effect = self.bubbles[kind].CreatePooledObject(now, pos, scene.random_value() % 2 != 0)?;
            effect.independent = true;
            o.scene_effects.push(effect);
        }
        for (fx, (_, kind)) in o.scene_effects.iter_mut().zip(BUBBLES) {
            ProcAnimation(&mut fx.animation, now)?;
            if kind == 1 && IsEnd(&fx.animation) {
                SetAnimationCurrentTimeByFrame(&mut fx.animation, 7, now)?;
                ProcAnimation(&mut fx.animation, now)?;
            }
        }
        Ok(())
    }

    /// 63B9ED..63BB60 先附加光、烟和铺在水面的瓦片，再为两个 PTL 各自创建时钟。
    fn begin_body(&self, o: &mut PassiveObject, scene: &mut ParticleScene) -> Result<Emitters> {
        let at = o.motion.spawn.at;
        if scene.quality >= 1 {
            let mut light = self.body[3].start(at, 0.)?;
            light.offset[0] = -143;
            o.attached.push(light);
        }
        o.attached.push(self.body[4].start(at, 0.)?);
        let mut dx = -435;
        while dx < 410 {
            let mut tile = self.body[5].start(at, 0.)?;
            tile.offset[0] = dx.min(337);
            o.attached.push(tile);
            dx += 73 - (scene.random_value() % 5) as i32;
        }
        Ok(Emitters {
            smoke: scene.emitter(at),
            splash: scene.emitter(at),
            stage: FIRST_SPLASH,
        })
    }

    /// 63B4A5 与 63B672 复用同一发射器。每次重启后只改本批动画转角，运动轨迹仍由 PTL 决定。
    fn burst(
        &self,
        o: &PassiveObject,
        scene: &mut ParticleScene,
        clock: &mut Emitter,
        dx: i32,
        now: i32,
    ) -> Result<()> {
        let [x, y, z] = o.position();
        let right = o.motion.right;
        let point = [x + if right { dx } else { -dx }, y + 1, z + 200];
        clock.restart(now);
        let first = scene.particles.len();
        scene.emit_directed(&self.splash, clock, point, right, now, None)?;
        for i in first..scene.particles.len() {
            let roll = (scene.random_value() % 100) as i32;
            let angle = crate::random::interpolate_range(0., 6., roll, 99);
            if let Visual::Animation(_, animation) = &mut scene.particles[i].visual {
                SetfRotateAngle(animation, crate::numeric::truncate_i32(angle) as f32);
            }
        }
        Ok(())
    }

    /// 63B2F8..63B788 烟雾以第 4 个额外动作计时，水花只在主体跨过各阶段时发射一次。
    pub(crate) fn surfacing(
        &self,
        o: &mut PassiveObject,
        visuals: &mut Visuals,
        scene: &mut ParticleScene,
        now: i32,
    ) -> Result<()> {
        if visuals.emitters.is_none() {
            visuals.emitters = Some(self.begin_body(o, scene)?);
        }
        let emitters = visuals.emitters.as_mut().unwrap();
        if o.attached
            .iter()
            .any(|layer| layer.layer == self.body[4].layer && GetAnimationFrameIndex(&layer.clock) == Some(6))
        {
            let [x, y, z] = o.position();
            scene.emit_directed(
                &self.smoke,
                &mut emitters.smoke,
                [x, y + 1, z + 20],
                o.motion.right,
                now,
                None,
            )?;
        }
        let frame = o
            .animation
            .as_ref()
            .and_then(|clock| GetAnimationFrameIndex(clock))
            .unwrap_or_default();
        // +8A8 每轮最多推进一个阶段。第 7 帧只切换阶段，不发射水花。
        let (layers, dx): (&[usize], i32) = match surface_stage(&mut emitters.stage, frame) {
            Some(FIRST_SPLASH) => (&[6, 7, 8], -150),
            Some(SECOND_SPLASH) => (&[11, 9, 10], 150),
            _ => return Ok(()),
        };
        if scene.quality >= 1 {
            for &i in layers {
                o.attached.push(self.body[i].start(now, 0.)?);
            }
        }
        self.burst(o, scene, &mut emitters.splash, dx, now)?;
        Ok(())
    }

    /// 63C48D 检查中心层帧号，+905 保证两个声音只提交一次。
    pub(crate) fn floor_sound(o: &mut PassiveObject, sounded: &mut bool) {
        if !*sounded
            && o.attached
                .first()
                .is_some_and(|layer| GetAnimationFrameIndex(&layer.clock) >= Some(4))
        {
            o.class_sound("S_SWAMP");
            o.class_sound("S_LAND");
            *sounded = true;
        }
    }

    /// 63B788..63B7CB 在主体结束时令沼泽进入状态 4，所有地面层从第 17 帧开始消退。
    pub(crate) fn recede(o: &mut PassiveObject, now: i32) -> Result<()> {
        for layer in o.attached.iter_mut().take(FLOOR.len()) {
            SetAnimationCurrentTimeByFrame(&mut layer.clock, 17, now)?;
        }
        Ok(())
    }

    /// 63B3C3 切换 ATK 并清除上一段命中记录。第九帧只重算伤害。
    pub(crate) fn bite(&self, o: &mut PassiveObject, damage: i32, first: bool) {
        if first {
            o.attack = Some(self.final_attack.clone());
            o.history.reset_for_attack();
        }
        if let Some(a) = &mut o.attack {
            SetCurrentAttackPower(a, damage as f32);
        }
    }
}
