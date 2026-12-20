//! 526460 绘制分派。主体暂停不应停止独立 ANI、PTL 的时钟。
use super::{
    ActiveStatus::{self, *},
    ActiveStatuses,
};
use crate::{
    animation::{AnimationClip, CNRDAnimation},
    particle::Emitter,
    particle_scene::{GraphicSource, ParticleParent, ParticleScene},
};
use anyhow::Result;
use dnf_pvf::{Archive, ani::Animation};
use std::sync::Arc;

pub struct StatusLayer {
    pub owner: Option<ActiveStatus>,
    pub path: String,
    pub animation: CNRDAnimation,
    pub z: i32,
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
pub(super) struct Visuals {
    particle_parent: Option<ParticleParent>,
    freeze_rate: Option<[f32; 2]>,
    pending: Vec<(Option<ActiveStatus>, i32, &'static str)>,
    layers: Vec<StatusLayer>,
    streams: Vec<Stream>,
}
impl Visuals {
    /// 按原资源目录登记，首次实际绘制时才打开对应 PVF 文件。
    pub(super) fn start(&mut self, k: ActiveStatus, now: i32) {
        let names: &[&str] = match k {
            Slow => &["slow"],
            Freeze => &["freeze1", "freeze2", "freeze3"],
            Poison => &["poisonfloor1", "poisonfloor2", "poisonparticle.ptl"],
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
            layer.animation.set_paused(paused, now)?;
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

    /// 统一向本地和远端角色提交前后层。
    pub fn layers(&self) -> impl Iterator<Item = &StatusLayer> {
        self.visuals.layers.iter()
    }
    /// 角色坐标已包含离地高度，控件只补加状态自身的偏移。
    pub fn advance_visuals(
        &mut self,
        a: &Archive,
        scene: &mut ParticleScene,
        position: [i32; 3],
        height: i32,
        now: i32,
    ) -> Result<()> {
        let v = &mut self.visuals;
        // 状态结束只停发，已经交给场景的粒子仍要跟随宿主直到各自寿命结束。
        if let Some(parent) = &v.particle_parent {
            parent.set(position);
        }
        let mut hold = [85, 55, 25].into_iter();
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
                let source = GraphicSource::load(a, &path)?;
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
                let mut animation = CNRDAnimation::new(Arc::new(clip), at)?;
                // 523E60 为三个冰层写入相同的比例，529175 将它保留给脱离角色的碎冰。
                if owner == Some(Freeze) || name == "freezedie" {
                    animation.image_rate = v.freeze_rate;
                }
                let z = match owner {
                    // 5267FB..526810 取角色高度乘 D156D4，再从屏幕纵坐标减去。
                    Some(Bleeding) => {
                        crate::numeric::truncate_i32(f64::from(height) * f64::from(0.8_f32))
                    }
                    Some(Stun | Blind) => height + 5,
                    Some(Confuse) => height + 50,
                    Some(Hold) => height * hold.next().unwrap() / 100,
                    _ => 0,
                };
                v.layers.push(StatusLayer {
                    path,
                    owner,
                    animation,
                    z,
                    // 525D40、526B27、526BB3 和 526C3F 按前后层参数选择不同 ANI。
                    back: matches!(
                        name,
                        "freeze1"
                            | "stun1"
                            | "blind1"
                            | "attack_speed_up_back"
                            | "poisonfloor1"
                            | "poisonfloor2"
                    ),
                });
            }
        }
        for layer in &mut v.layers {
            layer.animation.advance(now)?;
        }
        // 525D79 冰层保留前后两面，第三层结束即停止绘制。
        v.layers.retain(|l| {
            !l.animation.finished || (l.owner == Some(Freeze) && !l.path.ends_with("/freeze3.ani"))
        });
        // 527217..527256 按石化 ANI 当前帧逐步抬高发射原点。
        let stone_z = v
            .layers
            .iter()
            .find(|l| l.owner == Some(Stone))
            .and_then(|l| l.animation.frame)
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
        Ok(())
    }
}
