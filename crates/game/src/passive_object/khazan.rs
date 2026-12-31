//! 641160、640640。范围、扫描时钟、属性和附层均由场地对象持有。
use crate::global::attack::SetCurrentAttackBonusRate;
use crate::global::skill::{GetAttackBonusRate, GetSkill};
use super::*;
use crate::character::equipment_effects::{
    AuraActor, AuraChanges, AuraSource, CNRDAuraModule, object_in_range,
};
use dnf_pvf::equipment::{ChangeStatus, ItemAura};

#[cfg(test)]
mod tests;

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
        } else if *phase == 1 && age >= duration - self.disappear.clip.duration_ms() {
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
    initialized: bool,
    scale: f32,
    pub(super) effects: Option<FieldEffects>,
    attack: Option<PeriodicArea>,
    warning: Option<(i32, i32)>,
}

/// 578430、B2FAA0。首次立即触发，之后按原定间隔前进，每次更新最多发起一轮。
struct PeriodicArea {
    radius: i32,
    height: i32,
    interval: i32,
    next: Option<i32>,
    due: bool,
    expired: bool,
}

impl PeriodicArea {
    /// 641566 清掉计时器 +8，跨帧时不能把下一次触发点改为当前时刻加间隔。
    fn advance(&mut self, age: i32) -> bool {
        let next = *self.next.get_or_insert(age);
        self.due = age >= next;
        if self.due {
            self.next = Some(next.saturating_add(self.interval));
        }
        self.due
    }

    /// 6408AC..640916 以脚底到高度上限的中点作为接触点，Y 轴沿用场地距离。
    fn contact(
        &self,
        center: [i32; 3],
        [x, y, z]: [i32; 3],
    ) -> Option<crate::collision::CollisionBox> {
        if z > self.height || !object_in_range(center, [x, y, z], self.radius) {
            return None;
        }
        Some(crate::collision::CollisionBox::from_bounds([
            x,
            y,
            (z + self.height) / 2,
            0,
            0,
            0,
        ]))
    }
}

pub(super) struct FieldEffects {
    pub(super) aura: CNRDAuraModule,
    second: ChangeStatus,
    enemy: bool,
    direct: bool,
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
            initialized: false,
            scale,
            effects: None,
            attack: None,
            warning: None,
        }));
        Ok(())
    }

    /// 63ED88..63EDB0 将静态列 1 和第一次触发点写入创建者自己的计时器。
    pub(crate) fn install_rasa_field(
        &mut self,
        duration: i32,
        scale: f32,
        interval: i32,
    ) -> Result<()> {
        ensure!(interval > 0, "invalid Rasa interval");
        self.start_field_motion(duration, scale)?;
        self.khazan.as_mut().context("missing Rasa field")?.warning = Some((interval, interval));
        Ok(())
    }

    /// 63F020 先查到期，随后 B2FAFC 沿原间隔推进，卡顿后一帧至多补一轮。
    pub(crate) fn rasa_warning_due(&mut self, now: i32) -> bool {
        let Some(field) = &mut self.khazan else {
            return false;
        };
        let Some((interval, due)) = &mut field.warning else {
            return false;
        };
        let age = now.wrapping_sub(self.motion.spawn.at);
        if self.dead || age >= field.duration || age < *due {
            return false;
        }
        *due = due.wrapping_add(*interval);
        true
    }

    /// 6411D6 普通地下城以等级列 0、2 提供力量和智力，列 1 为生命周期。
    pub(crate) fn install_khazan(
        &mut self,
        radius: i32,
        first: i32,
        second: i32,
        duration: i32,
        attributes: &crate::character::attributes::CharacterAttributes,
        mode: i32,
    ) -> Result<()> {
        ensure!(
            matches!(self.definition.index, 20011 | 20013),
            "invalid aura field"
        );
        let change = |kind, value| crate::global::status::CreateChangeStatus(
            kind,
            false,
            value as f32,
        );
        // 641368、5C1E00 普戾蒙降低异常抗性和魔防。卡赞提高力量和智力。
        let enemy = self.definition.index == 20013;
        let direct = !enemy && mode == 4;
        // 64125D、641297、6413AC 先把整数写入单精度，再乘倍率，向零截断到物件字段。
        let scaled = |n: i32, category| {
            if direct {
                n
            } else {
                crate::numeric::truncate_i32(f64::from(n as f32) * attributes.scaling(category))
            }
        };
        let (first, second) = if enemy {
            (change(26, -first), change(32, -scaled(second, 1)))
        } else {
            (change(0, scaled(first, 3)), change(1, scaled(second, 5)))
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
            direct,
        });
        Ok(())
    }
    /// 641349 读取半径、高度和攻击间隔。原 64069F 只在鬼神登场时发声一次。
    pub(crate) fn install_saya(
        &mut self,
        radius: i32,
        height: i32,
        interval: i32,
        duration: i32,
    ) -> Result<()> {
        ensure!(
            self.definition.index == 20012 && radius > 0 && interval > 0,
            "invalid Saya field"
        );
        self.start_field_motion(duration, radius as f32 * (1. / 233.))?;
        self.khazan.as_mut().context("missing Saya field")?.attack = Some(PeriodicArea {
            radius,
            height,
            interval,
            next: None,
            due: false,
            expired: false,
        });
        Ok(())
    }

    /// 640665..640749 首次更新播放声音。萨亚在 578200 前按施法者当前技能等级读百分比。
    pub(super) fn initialize_field(
        &mut self,
        source: Option<&mut crate::skill::SkillSource<'_>>,
    ) -> Result<()> {
        let Some(field) = &mut self.khazan else {
            return Ok(());
        };
        if std::mem::replace(&mut field.initialized, true) {
            return Ok(());
        }
        let saya = field.attack.is_some();
        match self.definition.index {
            20011 => self.class_sound("GHOST_KAJAN"),
            20012 => self.class_sound("GHOST_SAYA"),
            20013 => self.class_sound("GHOST_BREMEN"),
            _ => return Ok(()),
        }
        if saya
            && let Some(source) = source
            && let Some(skill) = GetSkill(source.skills, 36)
        {
            let attack = self.attack.as_mut().context("missing Saya attack")?;
            SetCurrentAttackBonusRate(
                attack,
                GetAttackBonusRate(skill, 0, Some(source.modifier)) - 100,
            );
        }
        Ok(())
    }
    /// 6408DE 指定由目标控制端生成 13。普通攻击框不参与这次判定。
    pub fn target_controlled_area(&self) -> bool {
        self.triggered_contact() || self.fluore_circle() || self.khazan
            .as_ref()
            .is_some_and(|field| field.attack.is_some())
    }

    /// 667AE5 按指定目标的 +16C 选择通知方，球外的敌人仍接收相同爆炸的普通判交。
    pub fn target_controls_contact(&self, id: Identity) -> bool {
        self.target_controlled_area() || self.extruder_direct(id)
    }

    /// 64092C、5D7819 调用 4FAF50(1,1)，667BDA 指定的受体用 (1,0)。
    /// 附加回调则沿用触发时入队的两个实参，不能借用其他场地的 STUCK 规则。
    pub fn area_contact_flags(&self, id: Identity) -> [bool; 2] {
        self.triggered_data(id).map_or_else(|| [true, !self.extruder_direct(id)], |(_, flags)| flags)
    }

    /// 非触发帧不遍历目标列表。
    pub(crate) fn area_due(&self) -> bool {
        if self.extruder_due() { return true; }
        if self.triggered_contact() { return false; }
        if self.fluore_circle(){return !self.dead && self.fluore_due();}
        !self.dead
            && self
                .khazan
                .as_ref()
                .and_then(|f| f.attack.as_ref())
                .is_some_and(|a| a.due)
    }

    /// 5D77B7 的绑定场地逐受体计时，其余场地沿用原有的范围判定及场地时钟。
    pub fn area_contact_for(&self,id:[u16;2],at:[i32;3],height:i32,received:bool)->Option<crate::collision::CollisionBox>{
        if self.extruder_direct(id) { return self.shock_contact(id, at, height); }
        if self.triggered_contact() { return self.triggered_data(id).map(|(bounds, _)| bounds); }
        if self.fluore_circle(){self.fluore_contact(id,at,height,received)}else{self.area_contact(at,received)}
    }

    /// 本机发起时检查计时器，接收端只复核目标范围和本轮的命中历史。
    pub fn area_contact(
        &self,
        target: [i32; 3],
        received: bool,
    ) -> Option<crate::collision::CollisionBox> {
        let attack = self.khazan.as_ref()?.attack.as_ref()?;
        if self.dead || !self.attack_enabled || (!received && !attack.due) {
            return None;
        }
        attack.contact(self.position(), target)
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
        // 64092C 先完成到期帧的攻击再退出，物件在下一次更新前仍须能被命中分派找到。
        if let Some(attack) = &mut field.attack {
            if attack.expired {
                return self.destroy();
            }
            attack.expired = age >= field.duration;
            if attack.advance(age) {
                self.history.reset_for_attack();
            }
        }
        if age >= field.duration && field.attack.as_ref().is_none_or(|a| !a.due) {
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
    /// 6404D0、63E740 重写两个时间点。直至新期限仍允许扫描及攻击。
    pub(crate) fn dismiss_field(&mut self, now: i32) {
        if let (Some(field), Some(clips)) =
            (&mut self.khazan, self.definition.class.field_motions())
        {
            let age = now.wrapping_sub(self.motion.spawn.at);
            let span = clips.disappear.clip.duration_ms();
            field.duration = age.wrapping_add(span);
            if let Some(effects) = &mut field.effects {
                effects.aura.expires = Some(now.wrapping_add(span));
            }
        }
    }

    /// 已进入消失段的对象不能重复供技能计数。
    pub(crate) fn active_field(&self) -> bool {
        !self.dead && self.khazan.as_ref().is_some_and(|f| f.phase < 2)
    }

    /// 827D5D 只接受 CNGhost，上层场地使用 641160 安装的同一半径。
    pub(crate) fn ghost_contains(&self, point: [i32; 3]) -> bool {
        matches!(self.definition.class, factory::Class::CNGhost(_))
            && self.active_field()
            && self.field_scale().is_some_and(|scale| object_in_range(self.position(), point, (scale * 233.).round() as i32))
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
    /// 6411DC 默认 250，641238 与 6412AD 只有卡赞改为 100。两个属性共享一份来源。
    pub(super) fn scan_khazan(
        &mut self,
        now: i32,
        team: u16,
        actors: &[AuraActor],
        changes: &mut AuraChanges,
    ) {
        let point = AuraActor {
            identity: self.local_identity(),
            position: self.position(),
            team,
            excluded: false,
        };
        let source = AuraSource {
            actor: changes.owner.unwrap_or(point.identity),
            object: Some((self.id, self.motion.spawn.at)),
        };
        if let Some(field) = self.khazan.as_mut().and_then(|f| f.effects.as_mut()) {
            let (interval, kind) = if field.enemy {
                (250, 0x0e)
            } else {
                (100, 0x0d)
            };
            let scanned = field.aura.scan_field(
                now,
                interval,
                point,
                actors,
                field.enemy,
                kind,
                source,
                changes,
            );
            if !scanned {
                return;
            }
            for &target in &field.aura.members {
                let first = &field.aura.aura.change;
                // 640B67 旧 +78 保存正幅度，新 +8A8 在 640358 清零，不能比较两次 +8AC。
                changes.maintain_pair(
                    source,
                    target,
                    kind,
                    scanned,
                    |old| {
                        if field.enemy {
                            -old >= 0.
                        } else {
                            first.value <= old
                        }
                    },
                    |scene| {
                        let mut a = first.clone();
                        let mut b = field.second.clone();
                        if field.enemy {
                            b.value = crate::numeric::truncate_i32(
                                f64::from(b.value) / scene.scaling(target, 1),
                            ) as f32;
                        } else if !field.direct {
                            a.value = (f64::from(a.value) / scene.scaling(target, 3)) as f32;
                            b.value = (f64::from(b.value) / scene.scaling(target, 5)) as f32;
                        }
                        [a, b]
                    },
                );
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
