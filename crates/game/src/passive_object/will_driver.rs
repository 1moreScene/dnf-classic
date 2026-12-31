//! 6B4480 的创建附加数据和 6B37A0 的状态变化。范围只在状态 3 存在。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::priest::will_driver::DriverPhase;

// 6B37A0 创建、落地和离场，和角色的初插、重插参数分开。
const PLACING: u8 = crate::passive_object::state::FIRST_CUSTOM;
const ACTIVE: u8 = 3;
use crate::global::animation::{AnimationSetPause, IsEnd, SetAnimationCurrentTimeByFrame};
use super::*;
use crate::character::weapon::PriestWeapon;
use crate::character::equipment_effects::{AuraActor, CNRDAuraModule};
use dnf_pvf::equipment::ItemAura;

/// 6B4062 与 6B3440 共用重插的第一帧延迟。
const REPLANT_MS: i32 = 0x46;

pub(crate) struct Field {
    phase: DriverPhase,
    weapon: PriestWeapon,
    impact: i32,
    aura: CNRDAuraModule,
    removed: Option<i32>,
    floor: bool,
    struck: bool,
}

impl AttachedClip {
    /// 6B43FE…6B4462 覆盖五个 ETC 槽。6B39AF、6B3511 和 6B3B46 另行指定地面位与结束卸载位。
    fn driver_layer(clips: &[Self], slot: usize, now: i32) -> Result<AttachedAnimation> {
        let mut layer = clips[slot].start(now, 0.)?;
        if matches!(slot, 0 | 2 | 6..=8) {
            layer.clock.set_flip_type(3);
        }
        layer.ground = matches!(slot, 0 | 2 | 4..=8);
        layer.clock.detach_on_finish = matches!(slot, 0..=2 | 9);
        Ok(layer)
    }

    /// 6B4283 原装备层次扣除 10000，保留每个部件的相互顺序。
    pub(crate) fn weapon(path: String, clip: Arc<AnimationClip>, priority: i32) -> Self {
        Self {
            path,
            clip,
            frame: 0,
            layer: priority - 10000,
        }
    }
}

impl PassiveObject {
    /// 角色重插时沿用物件生命周期中的离场编号。
    pub(crate) const WILL_DRIVER_REMOVED: u8 = 4;

    /// 6B40DA 取每条武器动画的末帧。时钟停在此帧，父角色切换动作不再覆盖它。
    pub(crate) fn place_weapon(&mut self, layers: &[AttachedClip], now: i32) -> Result<()> {
        for layer in layers {
            let mut instance = layer.start(now, 0.)?;
            SetAnimationCurrentTimeByFrame(
                &mut instance.clock,
                layer.clip.frames.len() as i32 - 1,
                now,
            )?;
            AnimationSetPause(&mut instance.clock, true, now)?;
            self.attached.push(instance);
        }
        Ok(())
    }

    /// 6B43D8、6B4673、6B35A0 的缩放、RGB 替换及重插时装备层的位置与透明度。
    pub fn driver_visual(
        &self,
        path: &str,
        now: i32,
    ) -> Option<(f32, Option<[u8; 3]>, Option<u8>, i32)> {
        let field = self.will_driver.as_ref()?;
        let factory::Class::WillDriver(clips) = &self.definition.class else {
            return None;
        };
        let slot = clips.iter().position(|clip| clip.path == path);
        let scale = match slot {
            Some(0) => field.impact as f32 * (1. / 170.),
            Some(6..=8) => field.aura.aura.radius as f32 * 0.0025,
            _ => 1.,
        };
        // DC9A28 每种武器三种颜色，6B35A0 仅覆盖 RGB，不动原帧透明度。
        const COLORS: [[u32; 3]; 5] = [
            [0x61fdff, 0x94fffb, 0x396500],
            [0xff8a00, 0xd8ff00, 0x692000],
            [0x66ff00, 0x00ff84, 0x989a00],
            [0xff008a, 0xff00b4, 0x5a3500],
            [0x003cff, 0x0091ff, 0x2c0085],
        ];
        let color = match slot {
            Some(5 | 6) => Some(0),
            Some(4 | 7) => Some(1),
            Some(8) => Some(2),
            _ => None,
        }
        .map(|i| {
            let [_, r, g, b] = COLORS[field.weapon.index()][i].to_be_bytes();
            [r, g, b]
        });
        // 6B400E…6B4086 武器层的两帧出自同一末帧。插值只改变武器偏移和透明度，
        // 不动碰撞中心、场地特效、原始帧和同一装备的其他实例。
        let elapsed = now.wrapping_sub(self.motion.spawn.at);
        if slot.is_none() && field.phase == DriverPhase::Replant && elapsed < REPLANT_MS && field.removed.is_none() {
            let blend = |a, b| crate::random::interpolate_range(a, b, elapsed, REPLANT_MS);
            return Some((scale, color, Some(blend(0., 255.) as u8), blend(-100., 0.) as i32));
        }
        Some((scale, color, None, 0))
    }

    /// 6B3D80 的能力是等级列的原数值，只有暴击与最后一类按十分之一换算。
    pub(crate) fn install_driver(&mut self, data: [u8; 6]) -> Result<()> {
        let weapon = PriestWeapon::try_from(i32::from(data[1])).map_err(anyhow::Error::msg)?;
        let phase = DriverPhase::from_native(i32::from(data[0]));
        ensure!(
            !matches!(phase, DriverPhase::Unrecognized(_))
                && matches!(self.definition.class, factory::Class::WillDriver(_)),
            "invalid WillDriver payload"
        );
        let value = f32::from(u16::from_le_bytes([data[2], data[3]]));
        let impact = i32::from(u16::from_le_bytes([data[4], data[5]])) / 2;
        let change = crate::global::status::CreateChangeStatus(
            [
                stat::PHYSICAL_CRITICAL,
                stat::STRENGTH,
                stat::ATTACK_SPEED,
                stat::MOVE_SPEED,
                stat::STUCK,
            ][weapon.index()],
            false,
            value * [0.1, 1., 1., 1., -0.1][weapon.index()],
        );
        self.will_driver = Some(Box::new(Field {
            phase,
            weapon,
            impact,
            aura: CNRDAuraModule::new(
                ItemAura {
                    change,
                    radius: self.level / 2,
                },
                None,
                None,
            ),
            removed: None,
            floor: false,
            struck: false,
        }));
        self.received_state = Some(PLACING);
        self.attack_enabled = false;
        Ok(())
    }

    /// 75BA10 只查询仍在场的物件，不把移除特效作为可再次收回的武器。
    pub(crate) fn driver_present(&self) -> bool {
        !self.dead
            && self
                .will_driver
                .as_ref()
                .is_some_and(|v| v.removed.is_none())
    }

    /// 6B37A0 的原派生类消费状态 3 和 4，不需要对应的脚本 ACT 槽。
    pub(super) fn driver_state(&mut self, state: u8, now: i32) -> Result<()> {
        let factory::Class::WillDriver(clips) = &self.definition.class else {
            anyhow::bail!("missing WillDriver animations")
        };
        let field = self
            .will_driver
            .as_mut()
            .context("missing WillDriver data")?;
        match (self.received_state, state) {
            (Some(PLACING), ACTIVE) => {
                self.attack_enabled = field.impact > 0;
                let weapon = field.weapon;
                for slot in 0..=6 {
                    self.attached
                        .push(AttachedClip::driver_layer(clips, slot, now)?);
                }
                self.class_sound("WD_CRASH");
                self.class_sound(
                    ["WD_CROSS", "WD_ROSANY", "WD_CROSS", "WD_SCYTHE", "WD_AXE"][weapon.index()],
                );
            }
            (Some(PLACING | ACTIVE), Self::WILL_DRIVER_REMOVED) => {
                field.removed = Some(now);
                field.aura.members.clear();
                self.attack_enabled = false;
                self.attached
                    .push(AttachedClip::driver_layer(clips, 9, now)?);
                self.class_sound("WD_DISAPPEAR");
            }
            _ => return Ok(()),
        }
        self.received_state = Some(state);
        Ok(())
    }

    /// 6B3440 等待阶段计时和启动动画。父角色死亡时立即解除增益，淡出独立继续。
    pub(super) fn update_driver(&mut self, now: i32, alive: bool) -> Result<()> {
        let field = self
            .will_driver
            .as_mut()
            .context("missing WillDriver field")?;
        if let Some(at) = field.removed {
            let elapsed = now.wrapping_sub(at);
            if elapsed >= 600 {
                self.destroy()?;
            } else if let factory::Class::WillDriver(clips) = &self.definition.class {
                // 6B3716…6B3782 → 649900 让 ETC 3…8 及装备层在插值后乘退场系数。
                // 起手三层和 Remove 按原帧播放，不参与衰减。
                let rate = crate::random::interpolate_range(255., 0., elapsed, 600) as u8;
                for layer in &mut self.attached {
                    if ![0, 1, 2, 9].iter().any(|&i| clips[i].owns(&layer.clock)) {
                        layer.clock.alpha_rate = Some(rate);
                    }
                }
            }
        } else if !alive {
            self.driver_state(Self::WILL_DRIVER_REMOVED, now)?;
        } else if self.received_state == Some(PLACING) {
            if !self.remote
                && now.wrapping_sub(self.motion.spawn.at)
                    >= if field.phase == DriverPhase::Replant { REPLANT_MS } else { 0 }
            {
                self.request_action(ActionTarget::Custom(1), now)?;
            }
        } else if !field.floor
            && let factory::Class::WillDriver(clips) = &self.definition.class
            && !self
                .attached
                .iter()
                .any(|v| clips[1].owns(&v.clock) && !IsEnd(&v.clock))
        {
            for slot in 7..=8 {
                self.attached
                    .push(AttachedClip::driver_layer(clips, slot, now)?);
            }
            field.floor = true;
        }
        Ok(())
    }

    /// 6B390A..6B3992 的范围攻击取地面目标的位置。普通物件仍走各自动画框。
    pub(crate) fn driver_contact(&self, pos: [i32; 3]) -> Option<crate::collision::CollisionBox> {
        let field = self.will_driver.as_ref()?;
        if !self.attack_enabled
            || field.struck
            || pos[2] > 0
            || crate::global::motion::GetDistanceObject(self.position(), pos, false) > field.impact
        {
            return None;
        }
        Some(crate::collision::CollisionBox {
            origin: [pos[0] as f32, pos[1] as f32, 0.],
            size: [0.; 3],
        })
    }
}

impl ObjectWorld {
    /// 整批敌对目标都检查过后关闭本次范围判定，保留物件供后续联机命中回放。
    pub(crate) fn finish_area_hits(&mut self) {
        for o in &mut self.instances {
            if o.received_state == Some(ACTIVE)
                && let Some(field) = &mut o.will_driver
            {
                field.struck = true;
            }
        }
    }

    /// 原物件以自己的位置做独立扫描，角色移动不拖动范围中心。
    pub(crate) fn scan_object_auras(&mut self, now: i32, team: u16, actors: &[AuraActor],
        changes: &mut crate::character::equipment_effects::AuraChanges) {
        for o in &mut self.instances {
            if !o.dead && o.apocalypse.is_some() {o.scan_apocalypse(now,team,actors,changes);}
            if !o.dead && o.additional.napalm.is_some() {o.scan_napalm(now,team,actors,changes);}
            if !o.dead && o.mage_storm.is_some() {o.scan_storm(now,team,actors,changes);}
            if !o.dead && o.mage_potion.is_some() {o.scan_lava(now,team,actors,changes);}
            if !o.dead && o.additional.priest_field.is_some() {o.scan_priest(now,team,actors,changes);}
            if !o.dead && o.khazan.is_some(){o.scan_khazan(now,team,actors,changes);}
            if o.dead || o.received_state != Some(ACTIVE) || o.will_driver.is_none() {
                continue;
            }
            let point = AuraActor {
                identity: o.local_identity(),
                position: o.position(),
                team,
                excluded: false,
            };
            if let Some(field) = &mut o.will_driver {
                field.aura.scan(now, point, actors, 250);
            }
        }
    }

    /// 将存活的范围模块交给与装备共用的属性投影。
    pub fn object_auras(&self) -> impl Iterator<Item = &CNRDAuraModule> {
        self.driver_auras().chain(self.instances.iter().filter(|o|!o.dead)
            .filter_map(|o|o.apocalypse_aura().or_else(||o.napalm_aura()).or_else(||o.priest_aura()).or_else(||match o.mage_potion.as_deref(){
                Some(mage::Potion::Lava{aura,..})=>Some(aura),
                _=>Some(&o.khazan.as_ref()?.effects.as_ref()?.aura)
            })))
    }
    /// 武器祝福与需要按组比较属性的场地分别结算。
    pub(crate) fn driver_auras(&self) -> impl Iterator<Item = &CNRDAuraModule> {
        self.instances
            .iter()
            .filter(|o| !o.dead && o.received_state == Some(ACTIVE))
            .filter_map(|o| Some(&o.will_driver.as_ref()?.aura))
    }
}
