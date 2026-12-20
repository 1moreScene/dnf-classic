//! 641160、640640。范围、扫描时钟、属性和附层均由场地对象持有。
use super::*;
use crate::character::equipment_effects::{AuraActor, CNRDAuraModule};
use dnf_pvf::equipment::{ChangeStatus, ItemAura};

/// +104 的第六个参数与层号独立。同一层号可同时用于鬼神和脚下的阵圈。
pub(super) struct FieldMotions {
    ghost: [AttachedClip; 2],
    appear: Vec<AttachedClip>,
    stay: AttachedClip,
    disappear: AttachedClip,
}

impl FieldMotions {
    /// 6414D7..64154F、6407B6、640811。三种 CNGhost 共用六个动作槽。
    pub(super) fn ghost(a: &Archive, owner: &str, names: &[String]) -> Result<Box<Self>> {
        ensure!(names.len() == 6, "invalid CNGhost motions");
        let load = |i: usize, layer| AttachedClip::load(a, owner, &names[i], 0, layer);
        Ok(Box::new(Self {
            ghost: [load(0, 2)?, load(1, 1)?],
            appear: vec![load(2, 1)?, load(3, 2)?],
            stay: load(4, 2)?,
            disappear: load(5, 2)?,
        }))
    }

    /// 63EB67、63EB8F、63ED82、63F242、63F2AC。罗刹的第一张出现动画由 OBJ 主体播放。
    pub(super) fn rasa(a: &Archive, owner: &str, names: &[String]) -> Result<Box<Self>> {
        ensure!(names.len() == 5, "invalid CNEpidemicRasaCreater motions");
        let load = |i: usize, layer| AttachedClip::load(a, owner, &names[i], 0, layer);
        Ok(Box::new(Self {
            ghost: [load(3, 2)?, load(4, 3)?],
            appear: vec![load(0, 1)?],
            stay: load(1, 1)?,
            disappear: load(2, 1)?,
        }))
    }

    /// 4A8C30 写入节点 +19，4A7300 绘制地面附层，4A6E70 跳过相同节点。
    fn ground(clip: &AttachedClip, now: i32) -> Result<AttachedAnimation> {
        let mut layer = clip.start(now, 0.)?;
        layer.ground = true;
        Ok(layer)
    }

    /// 鬼神按脚底位置排序，阵圈从出现到消失均参与普通层的地面遍历。
    fn start(&self, layers: &mut Vec<AttachedAnimation>, now: i32) -> Result<()> {
        for clip in &self.ghost {
            layers.push(clip.start(now, 0.)?);
        }
        for clip in &self.appear {
            layers.push(Self::ground(clip, now)?);
        }
        Ok(())
    }

    /// 641491、6414BE 从最后一份出现动画和消失动画的时长取得切换点。
    fn advance(
        &self,
        layers: &mut Vec<AttachedAnimation>,
        phase: &mut u8,
        now: i32,
        age: i32,
        duration: i32,
    ) -> Result<()> {
        if *phase == 0 && age >= self.appear.last().unwrap().clip.duration_ms() {
            layers.retain(|e| {
                !self
                    .appear
                    .iter()
                    .any(|c| Arc::ptr_eq(&e.clock.clip, &c.clip))
            });
            layers.push(Self::ground(&self.stay, now)?);
            *phase = 1;
        }
        if *phase == 1 && age >= duration - self.disappear.clip.duration_ms() {
            layers.retain(|e| !Arc::ptr_eq(&e.clock.clip, &self.stay.clip));
            layers.push(Self::ground(&self.disappear, now)?);
            *phase = 2;
        }
        Ok(())
    }
}

pub(super) struct Field {
    duration: i32,
    phase: u8,
    scale: f32,
    pub(super) effects: Option<FieldEffects>,
}

pub(super) struct FieldEffects {
    pub(super) aura: CNRDAuraModule,
    second: ChangeStatus,
    enemy: bool,
}

impl factory::Class {
    /// 以原版对象类选择动作表，不按图片或动画文件名判断。
    fn field_motions(&self) -> Option<&FieldMotions> {
        match self {
            Self::CNGhost(clips) | Self::CNEpidemicRasaCreater(clips) => Some(clips),
            _ => None,
        }
    }
}
impl PassiveObject {
    /// 仅安装场地动画。寿命与缩放由各类的技能参数提供，不附加卡赞或普戾蒙的属性。
    pub(crate) fn start_field_motion(&mut self, duration: i32, scale: f32) -> Result<()> {
        let clips = self
            .definition
            .class
            .field_motions()
            .context("missing field motions")?;
        ensure!(
            self.khazan.is_none() && duration > 0 && scale.is_finite() && scale >= 0.,
            "invalid field motion"
        );
        clips.start(&mut self.attached, self.motion.spawn.at)?;
        self.khazan = Some(Box::new(Field {
            duration,
            phase: 0,
            scale,
            effects: None,
        }));
        Ok(())
    }

    /// 6411D6 普通地下城以等级列 0、2 提供力量和智力，列 1 为生命周期。
    pub(crate) fn install_khazan(
        &mut self,
        radius: i32,
        first: i32,
        second: i32,
        duration: i32,
    ) -> Result<()> {
        ensure!(
            matches!(self.definition.index, 20011 | 20013),
            "invalid aura field"
        );
        let change = |kind, value| ChangeStatus {
            kind,
            percent: false,
            value: value as f32,
        };
        // 641368、5C1E00 普戾蒙降低异常抗性和魔防。卡赞提高力量和智力。
        let enemy = self.definition.index == 20013;
        let (first, second) = if enemy {
            (change(26, -first), change(32, -second))
        } else {
            (change(0, first), change(1, second))
        };
        let spawn = self.motion.spawn.at;
        self.start_field_motion(duration, radius as f32 * (1. / 233.))?;
        self.khazan.as_mut().context("missing field")?.effects = Some(FieldEffects {
            aura: CNRDAuraModule::new(
                ItemAura {
                    radius,
                    change: first,
                },
                None,
                Some(spawn.wrapping_add(duration)),
            ),
            second,
            enemy,
        });
        self.class_sound(if enemy { "GHOST_BREMEN" } else { "GHOST_KAJAN" });
        Ok(())
    }
    /// 641491 取第四层时长，6414BE 从到期时刻减去消失动画时长。
    pub(super) fn update_field_motion(&mut self, now: i32) -> Result<()> {
        let clips = self
            .definition
            .class
            .field_motions()
            .context("missing field motions")?;
        let Some(field) = &mut self.khazan else {
            return Ok(());
        };
        let age = now.wrapping_sub(self.motion.spawn.at);
        if age >= field.duration {
            return self.destroy();
        }
        clips.advance(
            &mut self.attached,
            &mut field.phase,
            now,
            age,
            field.duration,
        )
    }
    /// 6413E2 只有场地四层乘半径倍率。
    pub fn field_scale(&self) -> Option<f32> {
        Some(self.khazan.as_ref()?.scale)
    }

    /// 640580、63EBA0 只改鬼神两层的 Alpha。BC7400 按原起止时间插值，C5C294 截断。
    pub fn ghost_alpha(&self, clock: &CNRDAnimation, now: i32) -> Option<u8> {
        let field = self.khazan.as_ref()?;
        let motions = self.definition.class.field_motions()?;
        if !motions
            .ghost
            .iter()
            .any(|c| Arc::ptr_eq(&clock.clip, &c.clip))
        {
            return None;
        }
        let age = now.wrapping_sub(self.motion.spawn.at);
        let alpha = match field.phase {
            0 => crate::random::interpolate_range(
                0.,
                180.,
                age,
                motions.appear.last()?.clip.duration_ms(),
            ),
            2 => {
                let span = motions.disappear.clip.duration_ms();
                crate::random::interpolate_range(180., 0., age - (field.duration - span), span)
            }
            _ => 180.,
        };
        Some(crate::numeric::truncate_i32(alpha) as u8)
    }
    /// 6412AD 本类扫描间隔为 100，两个属性共享同一批成员。
    pub(super) fn scan_khazan(&mut self, now: i32, team: u16, actors: &[AuraActor]) {
        let point = AuraActor {
            identity: self.local_identity(),
            position: self.position(),
            team,
            excluded: false,
        };
        if let Some(field) = self.khazan.as_mut().and_then(|f| f.effects.as_mut()) {
            field
                .aura
                .scan_relation(now, point, actors, 100, field.enemy);
        }
    }
}
impl ObjectWorld {
    /// 640980、640B2B 对同类阵比较力量，整组替换，防止多个施法者的数值相加。
    pub(crate) fn collect_khazan(
        &self,
        best: &mut std::collections::BTreeMap<(Identity, bool), [ChangeStatus; 2]>,
    ) {
        for f in self
            .instances
            .iter()
            .filter(|o| !o.dead)
            .filter_map(|o| o.khazan.as_ref()?.effects.as_ref())
        {
            for &target in &f.aura.members {
                if best
                    .get(&(target, f.enemy))
                    .is_none_or(|pair| pair[0].value.abs() < f.aura.aura.change.value.abs())
                {
                    best.insert(
                        (target, f.enemy),
                        [f.aura.aura.change.clone(), f.second.clone()],
                    );
                }
            }
        }
    }
}

/// 只驱动真实 OBJ 的绘制阶段。萨亚和罗刹不借用卡赞属性或播放卡赞的声音。
#[test]
fn swordman_field_layers() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    for index in [20011, 20012, 20013, 20040] {
        let def = Arc::new(ObjectDefinition::load(&pvf, index)?);
        let mut world = ObjectWorld::default();
        world.create(def.clone(), [0.; 3], true, 0)?;
        let rasa = index == 20040;
        let o = &mut world.instances[0];
        assert_eq!(o.animation.is_some(), rasa);
        let scale = 250. / 233.;
        o.start_field_motion(20000, scale)?;
        assert_eq!(o.body_scale(), if rasa { scale } else { 1. });
        assert_eq!(o.field_scale(), Some(scale));
        for (now, phase, alpha) in [
            (0, 0, 0),
            (520, 0, 90),
            (1040, 1, 180),
            (19680, 2, 180),
            (19840, 2, 90),
        ] {
            world.advance(now, [0; 3], true)?;
            let o = &world.instances[0];
            let mut slots = o
                .attached
                .iter()
                .map(|a| {
                    assert_eq!(o.ghost_alpha(&a.clock, now), (!a.ground).then_some(alpha));
                    let slot = def
                        .document
                        .motions
                        .iter()
                        .position(|name| a.path == relative(&def.owner, name).unwrap())
                        .unwrap();
                    (slot, a.layer, a.ground)
                })
                .collect::<Vec<_>>();
            // 主体换帧会重排附层容器。核对 +1C 地面遍历、+18 普通遍历各自的绘制次序。
            slots.sort_by_key(|&(_, order, ground)| (!ground, order));
            let expected = if rasa {
                vec![(phase, 1, true), (3, 2, false), (4, 3, false)]
            } else if phase == 0 {
                vec![(2, 1, true), (3, 2, true), (1, 1, false), (0, 2, false)]
            } else {
                vec![(3 + phase, 2, true), (1, 1, false), (0, 2, false)]
            };
            assert_eq!(slots, expected, "object {index} at {now}");
            assert!(world.object_auras().next().is_none());
        }
    }
    Ok(())
}
