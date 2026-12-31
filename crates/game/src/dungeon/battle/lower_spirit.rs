//! 82C170、82C430、82C5C0 的精灵装备、命中通知和声音时钟。
use dnf_pvf::equipment::change_status as stat;
use crate::global::animation::GetAnimationFrameIndex;
use crate::global::status::IsSetActiveStatus;
use super::*;
use crate::character::{
    active_status::{ActiveStatus, ActiveStatusSource},
    temporary_equipment::TemporaryEquipment,
};
use crate::passive_object::{AttachedAnimation, EffectClip};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Class {
    Naias,
    Stalker,
    Wisp,
}

impl Class {
    /// 7C22C0 走 7BBA10、7BBD30、7BBE30。CNNaias 保留独立的水波、反击和声音入口。
    pub(super) fn select(id: u16) -> Option<Self> {
        match id {
            id if native_rtti::naias(id.into()) => Some(Self::Naias),
            602 | 55019 | 60008 | 60113 => Some(Self::Stalker),
            603 | 55017 | 60009 | 60115 => Some(Self::Wisp),
            _ => None,
        }
    }

    /// 82ACD0、82AFA0 按原始攻击槽登记准备音、发声帧和攻击音。
    fn attack_audio(self, slot: usize) -> Option<(&'static str, usize, &'static str)> {
        match (self, slot) {
            (Self::Stalker, 0) => Some(("DARKSOUL_ATK_1_READY", 2, "DARKSOUL_ATK_1")),
            (Self::Stalker, 1) => Some(("DARKSOUL_ATK_2_READY", 3, "DARKSOUL_ATK_2")),
            (Self::Wisp, 0) => Some(("LIGHTSOUL_ATK_1_READY", 2, "LIGHTSOUL_ATK_1")),
            (Self::Wisp, 1) => Some(("LIGHTSOUL_ATK_2_READY", 4, "LIGHTSOUL_ATK_2")),
            _ => None,
        }
    }

    /// 8289E0 和 8248F0 的 +424 请求。查表等级与传给受体的异常等级分开。
    fn status(
        self,
        counter: bool,
        back: bool,
        level: i32,
        flags: u32,
        table: &dnf_pvf::active_status::ActiveStatusTable,
    ) -> Option<crate::attack::AttackActiveStatus> {
        let (kind, base, probability) = match self {
            Self::Stalker if counter => (ActiveStatus::Curse, 15, 100.),
            Self::Wisp if back => (ActiveStatus::Stun, 12, 10.),
            _ => return None,
        };
        let mut slot = kind.parameters(table, base, flags);
        slot.level = base + level;
        slot.probability = probability;
        Some(slot)
    }
}

pub(super) struct Parameters {
    pub(super) class: Class,
    equipment: TemporaryEquipment,
    pub(super) feedback: crate::object_feedback::CommandFeedback,
    pub(super) eat: Motion,
    flash: Option<Motion>,
}

pub(super) struct Death {
    body: EffectClip,
    glow: Option<EffectClip>,
}

impl Death {
    /// 82B270 和 82BAD0 均清空主体并独立登记死亡图形。后者另对动画按 D0 调用 ADDAC0。
    pub(super) fn load(pvf: &Archive, id: u16) -> Result<Option<Box<Self>>> {
        let path = match id {
            60006 => "monster/spirit/magewateranimation/die.ani",
            _ if native_rtti::naias(id.into()) => "monster/spirit/wateranimation/die.ani",
            602 => "monster/spirit/darkanimation/die.ani",
            603 => "monster/spirit/lightanimation/die.ani",
            60008 => "monster/spirit/magedarkanimation/die.ani",
            60009 => "monster/spirit/magelightanimation/die.ani",
            _ if native_rtti::soul_eter(id) => "monster/spirit/souleteranimation/die.ani",
            _ => return Ok(None),
        };
        Ok(Some(Box::new(Self {
            body: EffectClip::load(pvf, path)?,
            glow: (id == 603)
                .then(|| EffectClip::load(pvf, "monster/spirit/lightanimation/dieglow.ani"))
                .transpose()?,
        })))
    }
}

impl Parameters {
    /// +164 在登记自身时检查 +37C。地图和 16h 使用各自的模板，缓存可复制的临时装备。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        source: bool,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
    ) -> Result<Option<Arc<Self>>> {
        let Some(class) = Class::select(id) else {
            return Ok(None);
        };
        let path = match class {
            // 82C25D…82C2B2 只在有创建者时安装装备，取 E78C08，职业参数为零。
            Class::Naias => source.then_some("equipment/monster/spirit/magewaterglow.equ"),
            Class::Stalker => Some("equipment/monster/spirit/magedarkglow.equ"),
            Class::Wisp if source => Some("equipment/monster/spirit/magelightglow.equ"),
            Class::Wisp => Some("equipment/monster/spirit/light1glow.equ"),
        };
        let mut equipment = TemporaryEquipment::default();
        if let Some(path) = path {
            let key = equipment.cache(pvf, path, 0)?;
            equipment.activate(&key, true)?;
        }
        Ok(Some(Arc::new(Self {
            class,
            equipment,
            feedback: crate::object_feedback::CommandFeedback::load(pvf)?,
            eat: motion("[etc motion]", 0)?.context("missing CNSpirit EatDecoy")?,
            flash: if class == Class::Wisp {
                motion("[etc motion]", 3)?
            } else {
                None
            },
        })))
    }

    /// +268 在受体 +274 前调用，STUCK 不跳过，控制者通过公共 +424 入口处理概率和 0E。
    pub(super) fn hit_character(
        &self,
        player: &mut PlayerCharacter,
        identity: [u16; 2],
        attacker: &AttackerDamageProperties,
        counter: bool,
        back: bool,
    ) -> Result<()> {
        let r = &mut player.runtime;
        let Some(slot) = self.class.status(
            counter,
            back,
            attacker.level.into(),
            r.queue.object_flags,
            &r.resources.statuses.table,
        ) else {
            return Ok(());
        };
        IsSetActiveStatus(
            r,
            &slot,
            ActiveStatusSource {
                control: Default::default(),
                identity: Some(identity),
                parent: None,
                user: false,
                level: attacker.level.into(),
                intelligence: attacker.intelligence as i32,
            },
        )?;
        Ok(())
    }
}

/// 51F297、51DAA0 把本次出入场的对象通知已登记对象。824790、8248C0 只比较对方模板。
pub(super) fn notify(registered: &mut [Monster], index: u16, entered: bool) {
    let class = match index {
        602 => Class::Stalker,
        603 => Class::Wisp,
        _ => return,
    };
    for m in registered {
        if m.hp <= 0
            || m.acknowledged
            || !m
                .data
                .lower_spirit
                .as_ref()
                .is_some_and(|p| p.class == class)
        {
            continue;
        }
        // 82C430 先执行 824140 再重复一次 +6F8(1)，8241A0 只执行一次 +6F8(0)。
        if class == Class::Stalker {
            m.native.spirit_bonus += if entered { 2 * 5 } else { -5 };
        } else {
            let sign = if entered { 1 } else { -1 };
            m.native.spirit_bonus += 10 * sign;
            *m.native_multipliers.entry(stat::MOVE_SPEED).or_insert(1.) += (20 * sign) as f32 * 0.001;
        }
    }
}

impl Monster {
    /// 826B40 写 +150；826BB0 写 +28、+48，均在临时能力变化和倍率以前。
    pub(super) fn spirit_bonus(&self, class: Class) -> i32 {
        if self.native.spirit_bonus != 0
            && self
                .data
                .lower_spirit
                .as_ref()
                .is_some_and(|p| p.class == class)
        {
            self.native.spirit_bonus
        } else {
            0
        }
    }

    /// 4F7670→+43C→+8(1) 在首次绘制前使当前装备动作生效，不污染同一模板的其他实例。
    pub(super) fn init_lower_spirit(&mut self) {
        if let Some(p) = &self.data.lower_spirit {
            self.temporary_equipment = p.equipment.clone();
            self.refresh_instance_clip();
        }
    }

    /// 82B270 统一处理攻击、吞食和死亡。82BCA0 为光精灵的第二槽另挂 ETC3。
    pub(super) fn enter_lower_spirit(&mut self, now: i32) -> Result<()> {
        if self.state == State::Down && let Some(death) = &self.data.spirit_death {
            let mut effect = death.body.CreateDrawOnlyObject(now, self.position(), self.right)?;
            effect.scale = self.data.motion_scale;
            if let Some(glow) = &death.glow {
                effect.attached.push(AttachedAnimation {
                    offset: [0; 2],
                    scale: 1.,
                    ground: false,
                    path: glow.path.to_owned(),
                    clock: glow.start(now)?,
                    layer: 100,
                });
            }
            self.objects.effects.push(effect);
        }
        let Some(p) = self.data.lower_spirit.clone() else {
            return Ok(());
        };
        match self.state {
            State::Attack(i) => {
                let slot = self.data.skills[i].index;
                if let Some((ready, _, _)) = p.class.attack_audio(slot) {
                    self.native.sound_groups.push((-1, Some(ready)));
                }
                if slot == 1
                    && let Some(flash) = &p.flash
                {
                    Self::attach_layer(&mut self.attached, flash, 100, [0; 2], now)?;
                }
            }
            State::Spirit(18) => {
                self.enter_ador_decoy();
                let tag = match p.class {
                    Class::Naias => "WATERSOUL_CAST",
                    Class::Stalker => "DARKSOUL_CAST",
                    Class::Wisp => "LIGHTSOUL_CAST",
                };
                self.native.sound_groups.push((-1, Some(tag)));
            }
            State::Down => {
                // 82AFCE 写入 +1FF4 的原字符串就是 LIGHTSOUL_DMG，+1F7C 则是 LIGHTSOUL_DIE。
                let tag = match p.class {
                    Class::Naias => "WATERSOUL_DIE",
                    Class::Stalker => "DARKSOUL_DIE",
                    Class::Wisp => "LIGHTSOUL_DMG",
                };
                self.native.sound_groups.push((-1, Some(tag)));
            }
            _ => {}
        }
        Ok(())
    }

    /// 8272D0 出生与循环只启一次，攻击音使用当前帧达到阈值的第一次更新。
    pub(super) fn advance_lower_spirit(&mut self) {
        let Some(class) = self.data.lower_spirit.as_ref().map(|p| p.class) else {
            return;
        };
        match class {
            // 82A5F0 只登记准备声和攻击声，未写 +3080 的帧号表。由 advance_naias 推进入场声和冰波。
            Class::Naias => return,
            Class::Stalker => self.start_spirit_audio("DARKSOUL_01_LOOP", "DARKSOUL_CREATE"),
            Class::Wisp => self.start_spirit_audio("LIGHTSOUL_01_LOOP", "LIGHTSOUL_CREATE"),
        }
        if let State::Attack(i) = self.state
            && self.attack_motion.emitted == 0
            && let Some((_, threshold, sound)) = class.attack_audio(self.data.skills[i].index)
            && GetAnimationFrameIndex(&self.animation).is_some_and(|n| n >= threshold)
        {
            self.native.sound_groups.push((-1, Some(sound)));
            self.attack_motion.emitted = 1;
        }
    }

    /// 824970 的 +274 只让受击方控制席抽样。+2B4 取攻击者所属活动对象。
    pub(super) fn wisp_hit(
        &mut self,
        controller: bool,
        origin: [i32; 3],
        roll: impl FnOnce() -> u32,
    ) {
        if controller
            && self
                .data
                .lower_spirit
                .as_ref()
                .is_some_and(|p| p.class == Class::Wisp)
            && roll() % 100 < 10
        {
            let [x, y, _] = origin;
            self.native.wisp_warp = Some([x + if self.position()[0] < x { 50 } else { -50 }, y]);
        }
    }

    /// 4A646A 的方向零按横排搜索。接收通知时若尚未进入房间碰撞更新，在本体物理前消费。
    pub(super) fn apply_wisp_warp(&mut self, map: &CNRDMap) {
        let Some(goal) = self.native.wisp_warp.take() else {
            return;
        };
        let foot = self.footprint();
        let Some([x, y]) = CNRDMap::find_position_horizontal(goal, 100, 5, |x, y| {
            let at = CollisionFootprint {
                position: [x, y, 0],
                ..foot
            };
            map.can_place_instance(&at, self.data.floating_height, &[], &self.passage)
        }) else {
            return;
        };
        self.set_attack_position([x, y, self.position()[2]]);
        if let Some(axes) = &mut self.reaction.axes {
            axes[0].position = x as f32;
            axes[1].position = y as f32;
        }
    }

    /// 受体为怪物时仍从 +480 与 +338 判断破招和背击。物件的 +268 由其自身处理。
    pub(super) fn spirit_monster_hit(
        &self,
        target: &mut Monster,
        attack: &AttackInfo,
        direction: MovementDirection,
        player: &mut PlayerCharacter,
        now: i32,
    ) -> Result<()> {
        let Some(p) = &self.data.lower_spirit else {
            return Ok(());
        };
        let hit = target.scoring_hit(attack, direction);
        if let Some(slot) = p.class.status(
            hit.counter,
            hit.back,
            self.info.monster_level.into(),
            MONSTER,
            &player.runtime.resources.statuses.table,
        ) {
            target.install_hit_statuses(
                &mut player.runtime,
                &[slot],
                self.identity(),
                Some(self.status_source()),
                now,
                None,
                false,
                false,
            )?;
        }
        Ok(())
    }
}
