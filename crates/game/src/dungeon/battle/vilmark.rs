//! 7C22C0 派生类的怪物参数和实例状态。模板只持有资源，换装、计时和目标均属于实例。
use dnf_pvf::equipment::change_status as stat;
use crate::jobs::constants::job;
use crate::global::animation::{GetAnimationFrameIndex, ProcAnimation};
use crate::global::object::{GetYPos, IsBoss};
use crate::global::status::IsValidActiveStatus;
use super::*;
use crate::{
    character::{active_status::ActiveStatus, temporary_equipment::TemporaryEquipment},
    particle_scene::GraphicSource,
    passive_object::EffectClip,
};
use dnf_protocol::peer::SetStatePacket;

const TEETH: &str = "equipment/monster/lugaru/bloodteeth.equ";
const MASK: &str = "equipment/monster/lugaru/heart_50down.equ";
const EYES: &str = "equipment/monster/lugaru/heart_glow_eyes.equ";

pub(super) struct Parameters {
    ints: Vec<i32>,
    equipment: TemporaryEquipment,
    enchant: Option<EffectClip>,
    earthquake: Option<EffectClip>,
    cow: Option<Cow>,
}

struct Cow {
    fire: Arc<GraphicSource>,
    circle: EffectClip,
    shield: EffectClip,
}

#[derive(Default)]
pub(super) struct Instance {
    pub(super) pending: Vec<SetStatePacket>,
    observed: Option<crate::action::Key>,
    bleeding: Option<[u16; 2]>,
    equipped: bool,
    element: Option<i32>,
    layers: AttachedLayers,
    armed: bool,
    tint_offset: [i32; 2],
    tint_random: Option<crate::random::SeededRandom>,
    stage: usize,
    fired: bool,
    shield: Option<CNRDAnimation>,
    damage: BTreeMap<[u16; 2], i32>,
    since: i32,
    laser: Option<[u16; 2]>,
    grab_ready: i32,
    grab_protection: Option<i32>,
    ticking: bool,
    /// 7C95B0 的 17 与 7C9777 的 40002 共用对象号和地面坐标。04 的位置可落后一帧。
    pub(super) explosion: Option<(u16, [i32; 2])>,
    pub(super) received_explosion: bool,
    lightning: Option<(i32, usize, bool)>,
    pub(super) feedback: bool,
    alarm_spoken: bool,
    pub(super) received_thunder: u8,
    pub(super) received_laser: bool,
    pub(super) alarm: Option<([i32; 3], i32)>,
}

impl Parameters {
    /// 85AA10、85AC57、85650B 的 EQU 先缓存，只有实例换装时才启用。
    pub(super) fn load(pvf: &Archive, mob: &Doc, id: u16) -> Result<Option<Arc<Self>>> {
        let count = match id {
            5005 => 7,
            5007 => 17,
            50072 => 5,
            5006 | 60101 => 7,
            50070 | 60011 => 3,
            50071 => 19,
            17 => 15,
            _ => return Ok(None),
        };
        let row = mob.field("[int data]")?;
        let ints = (0..count).map(|n| row.integer(n)).collect::<Result<_>>()?;
        let mut equipment = TemporaryEquipment::default();
        for path in match id {
            5005 => &[TEETH][..],
            50072 => &[MASK, EYES],
            _ => &[],
        } {
            equipment.cache(pvf, path, 0)?;
        }
        let cow = if id == 17 {
            Some(Cow {
                fire: crate::global::particle::CreateParticleCreater(pvf, "monster/tau/particle/firebreath.ptl")?,
                circle: EffectClip::load(
                    pvf,
                    "monster/tau/metacowanimation/laserattackmagiccircle.ani",
                )?,
                shield: EffectClip::load(
                    pvf,
                    "monster/tau/metacowanimation/tauunbreakableeffect.ani",
                )?,
            })
        } else {
            None
        };
        let enchant = (id == 5007)
            .then(|| EffectClip::load(pvf, "common/commoneffect/animation/enchant.ani"))
            .transpose()?;
        Ok(Some(Arc::new(Self {
            ints,
            equipment,
            enchant,
            earthquake: (id == 60011)
                .then(|| EffectClip::load(pvf, "passiveobject/common/animation/earthquake.ani"))
                .transpose()?,
            cow,
        })))
    }
}

impl Monster {
    /// 500D20 的初始巡游保留到派生类首次检查，不能生成即按追击方向行走。
    pub(super) fn init_vilmark(&mut self, now: i32) -> Result<()> {
        let Some(p) = &self.data.vilmark else {
            return Ok(());
        };
        self.temporary_equipment = p.equipment.clone();
        let v = self.vilmark.as_mut().unwrap();
        v.since = now;
        // 7B7121 → 842720 在构造时启动首次投掷的十五秒计时。
        if self.info.monster_index == 17 {
            v.grab_ready = now.wrapping_add(15000);
        }
        if self.info.monster_index == 60011 {
            v.ticking = true;
            self.native
                .sound_groups
                .push((17, Some("ROBOT_CLICK_LOOP")));
        }
        if self.ivan_captain() {
            self.advance_ivan_tint(now);
        }
        if self.ivan() || self.info.monster_index == 60011 {
            self.initialize_native_ai_mode(now)?;
        }
        Ok(())
    }

    /// 855915 在已经选定且身份变化时才查状态十一。松口时复查的是实际抓咬目标。
    fn blood_target(&mut self, player: &PlayerCharacter, party: &PartyFrame<'_>, apcs: &[Apc]) {
        let target = self.control.target;
        let bite = self.bite_target();
        let bleeding = |key| match key {
            crate::action::Key::Character(id) => std::iter::once(player)
                .chain(party.others.iter().copied())
                .chain(apcs.iter().map(|a| &a.player))
                .any(|p| {
                    p.runtime.network_identity == Some(id)
                        && IsValidActiveStatus(&p.runtime, ActiveStatus::Bleeding)
                }),
            crate::action::Key::Monster(id) => party.before.iter().chain(party.after).any(|m| {
                m.identity() == id
                    && m.statuses
                        .as_ref()
                        .is_some_and(|s| s.has(ActiveStatus::Bleeding))
            }),
            _ => false,
        };
        let v = self.vilmark.as_mut().unwrap();
        v.bleeding = bite.filter(|&id| {
            bleeding(if id[0] == 0x111 {
                crate::action::Key::Character(id)
            } else {
                crate::action::Key::Monster(id)
            })
        });
        if target.is_some() && v.observed != target {
            v.observed = target;
            if target.is_some_and(bleeding) {
                self.request_speech(24, Some(0), false);
            }
        }
    }

    /// 855AC6 的出血检查只驱动第二条台词。
    pub(super) fn bite_target_bleeding(&self) -> bool {
        self.vilmark.as_ref().is_some_and(|v| v.bleeding.is_some())
    }

    /// 8564E7 的装配标志只在第一次抓咬时改变，重复咬击不叠层。
    pub(super) fn wear_blood_teeth(&mut self) -> Result<()> {
        if self.info.monster_index == 5005 && !self.vilmark.as_ref().unwrap().equipped {
            self.temporary_equipment.activate(TEETH, true)?;
            let rate = self.data.vilmark.as_ref().unwrap().ints[6] as f32 * 0.01;
            for kind in [stat::SPIRIT, stat::VITALITY, stat::ATTACK_SPEED, stat::MOVE_SPEED] {
                *self.native_multipliers.entry(kind).or_insert(1.) += rate;
            }
            self.native.sounds.push("BLOODGARU_SLAYER");
            self.vilmark.as_mut().unwrap().equipped = true;
        }
        Ok(())
    }

    /// 8581DB 状态十九只改变属性，不替换正在播放的动作。三层独立于换动作回收。
    fn change_element(&mut self, element: i32, now: i32) -> Result<bool> {
        if !(0..4).contains(&element) || self.hp <= 0 {
            return Ok(false);
        }
        let v = self.vilmark.as_mut().unwrap();
        if v.element.is_some() {
            return Ok(false);
        }
        v.element = Some(element);
        for (slot, layer) in [(7, 100), (8, 200), (2 + element as usize, 300)] {
            let m = &self.data.attack_motion.extra[&slot];
            Self::attach_layer(&mut v.layers, m, layer, [0; 2], now)?;
        }
        self.native.sounds.push("AURA_DEFEND");
        v.fired = true;
        Ok(true)
    }

    /// 85852B 清空当前攻击的元素集合，再写入所选属性。共享模板与其他实例不变。
    pub(super) fn enchanted_attack(&self, attack: &AttackInfo) -> Option<AttackInfo> {
        let element = self.vilmark.as_ref().and_then(|v| v.element);
        if element.is_none() && (!attack.weapon_damage_apply || self.attack_motion.enchantments.is_empty()) {
            return None;
        }
        let mut current = attack.clone();
        for e in &self.attack_motion.enchantments {
            e.install(&mut current, self.attack_motion.started);
        }
        if let Some(element) = element {
            current.setElement(element);
        }
        Some(current)
    }

    /// 85834B、8448EF 的实例附层与主体同锚点，护盾另外读取原构造器的体型。
    pub fn vilmark_layers(&self) -> impl Iterator<Item = (&str, &CNRDAnimation, [i32; 3], f32)> {
        self.vilmark.iter().flat_map(move |v| {
            let p = self.position();
            v.layers
                .iter()
                .map(move |(a, _)| (a.path.as_str(), &a.clock, p, a.scale))
                .chain(v.shield.iter().map(move |clock| {
                    let cow = self.data.vilmark.as_ref().unwrap().cow.as_ref().unwrap();
                    (
                        cow.shield.path,
                        clock,
                        [p[0], p[1] - 20, p[2]],
                        1.,
                    )
                }))
        })
    }

    /// 849620、8496D0 切换相同攻击表的启用位，50070 覆盖了参数布局。
    pub(super) fn ivan(&self) -> bool {
        native_rtti::krazy_ivan(self.info.monster_index)
    }

    /// 84AD3A…84AD63 的 +3064 是模板变体，与房间的精英或领主类型无关。
    pub(super) fn ivan_captain(&self) -> bool {
        self.info.monster_index == 50070
    }

    /// 84AFAB、84AFE8 经 +1D8 取两份 MOB 各自的追击增量，84AFF2 覆盖 +2460 第七项。
    pub(super) fn ivan_pursuit_speed(&self) -> i32 {
        self.data.vilmark.as_ref().unwrap().ints[if self.ivan_captain() { 2 } else { 6 }]
    }

    /// 848834 的 40008 与其他 4FA8F0 来源共享生成和接收流程。
    pub(super) fn ivan_level(&self) -> Option<i32> {
        self.ivan().then(|| {
            self.data.vilmark.as_ref().unwrap().ints[if self.ivan_captain() {
                1
            } else {
                4
            }]
        })
    }

    /// 848952 先抽 Y 再抽 X。同次绘制的各装备共用偏移，表现随机序列不推进战斗抽取。
    fn advance_ivan_tint(&mut self, now: i32) {
        use crate::random::{INITIAL_GLOBAL_RANDOM_SEED, SeededRandom, next_time_random};
        let v = self.vilmark.as_mut().unwrap();
        let rng = v.tint_random.get_or_insert(SeededRandom {
            seed: INITIAL_GLOBAL_RANDOM_SEED,
        });
        let mut offset = || (next_time_random(None, rng, &mut || now as u32) % 8) as i32 - 4;
        let y = offset();
        v.tint_offset = [offset(), y];
    }

    /// 848870 的 AD8760 重绘整套外观。上校后层抖动与前层预警可以同时存在。
    pub fn ivan_overlay(&self, front: bool) -> Option<([i32; 2], [u8; 4])> {
        if !self.ivan() || self.hp <= 0 || self.act_destroyed {
            return None;
        }
        let captain = self.ivan_captain();
        if !front {
            return captain.then(|| (self.vilmark.as_ref().unwrap().tint_offset, [255, 0, 0, 200]));
        }
        let alpha = if matches!(self.native_ai_mode.mode, 20 | 7) {
            150
        } else if captain {
            return None;
        } else {
            // 8488CD 的三个双精度常量来自 E7ABB8、D2CA48、E7ABB0。
            let age = self.last.unwrap_or(self.created).wrapping_sub(self.created);
            (60. + crate::global::math::Sin(f64::from(age) * 0.012566368) * 25.) as u8
        };
        Some(([0; 2], [255, 0, 0, alpha]))
    }

    /// 848B20 在 +2B8 取来源角色，+1C0 则查实际命中物件。格斗家仅接受 613646 构造的念气波。
    pub(super) fn ivan_hit(
        &mut self,
        x: i32,
        source: [u16; 2],
        job: i32,
        projectile: Option<u32>,
        now: i32,
    ) -> Result<()> {
        let captain = self.ivan_captain();
        let p = &self.data.vilmark.as_ref().unwrap().ints;
        if !captain
            && ((self.position()[0] - x).abs() < p[3]
                || projectile.is_none()
                || job == job::FIGHTER && projectile != Some(21002))
        {
            return Ok(());
        }
        let hp = i64::from(self.hp) * 100 / i64::from(self.max_hp().max(1));
        if hp <= i64::from(p[if captain { 0 } else { 5 }])
            && !self.damage_protected()
            && !self.vilmark.as_ref().unwrap().armed
        {
            self.control.target = Some(crate::action::Key::Character(source));
            // 848C4F、848C96…848CA3 上校直接发言，普通伊凡另过一次 50%。
            self.request_speech_with_chance(24, Some(4), (!captain).then_some(50));
            self.arm_ivan(1000, now)?;
        }
        Ok(())
    }

    /// 849B3E 的模式二十停止移动。延时消息十五在下一次公共通知调度时进入模式七。
    pub(super) fn arm_ivan(&mut self, delay: i32, now: i32) -> Result<()> {
        if self.vilmark.as_ref().unwrap().armed {
            return Ok(());
        }
        self.vilmark.as_mut().unwrap().armed = true;
        self.arm_goblin(delay, now)
    }

    /// 849060 经父类 848CF0 派发。十四在攻击槽一进入时立即通知，重复的延时消息不能再创建。
    pub(super) fn ivan_notification(&mut self, command: i32, now: i32) -> Result<()> {
        if self.hp <= 0 {
            return Ok(());
        }
        match command {
            15 => {
                self.change_native_ai_mode(7, now)?;
                // 848D1C 按对象类型跳过父类计时。84907E 对全部类型设置模式七。
                let kind = self.info.monster_type;
                self.ador.frenzy_since = if IsBoss(kind) || crate::combat::is_champion(kind) {
                    self.created
                } else {
                    now
                };
                self.native.sounds.push("GOBLIN_SUICIDAL");
            }
            14 => self.ador.explode = true,
            _ => {}
        }
        Ok(())
    }

    /// 840200 与 843530 只由受击控制者触发，比较单次伤害与来源脚点距离。
    pub(super) fn vilmark_hit(
        &mut self,
        x: i32,
        attacker: [u16; 2],
        damage: i32,
        now: i32,
    ) -> Result<()> {
        let id = self.info.monster_index;
        let dx = (self.position()[0] - x).abs();
        let p = &self.data.vilmark.as_ref().unwrap().ints;
        match id {
            50071 if dx >= p[9] && damage >= p[10] => {
                self.right = x > self.position()[0];
                self.start_native_slot(1, now)?;
            }
            17 if self.vilmark_slot() != Some(1) => {
                let v = self.vilmark.as_mut().unwrap();
                let amount = v.damage.entry(attacker).or_default();
                *amount = amount.saturating_add(damage);
                if now.wrapping_sub(v.since) >= p[6] {
                    v.since = now;
                    let target = v.damage.iter().find(|(_, d)| **d > p[7]).map(|(k, _)| *k);
                    v.damage.clear();
                    if let Some(target) = target {
                        self.start_native_slot(2, now)?;
                        self.vilmark.as_mut().unwrap().laser = Some(target);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 原请求直接传原槽号，不能把过滤后的动作表下标发给对端。
    pub(super) fn start_native_slot(&mut self, slot: usize, now: i32) -> Result<()> {
        let i = self
            .data
            .attack_slot(slot)
            .context("missing native monster attack")?;
        self.switch(State::Attack(i), now)
    }

    /// 取当前攻击的原始下标，待机、受击等状态没有攻击槽。
    fn vilmark_slot(&self) -> Option<usize> {
        if let State::Attack(i) = self.state {
            Some(self.data.skills[i].index)
        } else {
            None
        }
    }

    /// 8439AE 只在退出成功抓取的状态十七时重新计时，挥空不会触发该分支。
    pub(super) fn finish_cow_grab(&mut self, now: i32) {
        if self.info.monster_index == 17 && self.bite_target().is_some() {
            self.vilmark.as_mut().unwrap().grab_ready = now.wrapping_add(15000);
        }
    }

    /// 843C28 的喷火保护只在槽三内生效。
    pub(super) fn vilmark_armor(&self) -> bool {
        match self.info.monster_index {
            5005 => self.vilmark.as_ref().unwrap().equipped,
            50072 => self.vilmark.as_ref().unwrap().stage == 1,
            17 => self.vilmark_slot() == Some(3),
            _ => false,
        }
    }

    /// 84483D 与 844A3A 以存活的友方报警机器人决定命中开关。
    pub(super) fn vilmark_protected(&self) -> bool {
        self.vilmark
            .as_ref()
            .is_some_and(|v| v.shield.is_some() || v.alarm.is_some())
            || self.info.monster_index == 17 && self.vilmark_slot() == Some(1)
    }

    /// 通知等待期不允许普通攻击抢在延时回调前换动作。
    pub(super) fn vilmark_busy(&self) -> bool {
        self.info.monster_index == 60011 && self.vilmark.as_ref().unwrap().alarm.is_some()
            || self.ivan() && (self.native_ai_mode.mode == 20 || self.ador.explode)
            || self.ordinary_goblin_bomb() && self.ador.explode
            || self.info.monster_index == 50071 && self.vilmark_slot() == Some(1)
    }

    /// 50071 反击槽和机械牛阶段槽都由派生请求触发，伊凡模式七只选自爆。
    pub(super) fn vilmark_slot_enabled(&self, slot: usize) -> bool {
        if self.ivan() {
            return slot == usize::from(self.native_ai_mode.mode == 7);
        }
        !matches!(
            (self.info.monster_index, slot),
            (60011, _) | (50071, 1) | (17, 1 | 5)
        )
    }

    /// 85AC03 仅在受击状态且严格低于半血时替换面具，原腰部件同时卸下。
    pub(super) fn enter_vilmark(&mut self, previous: State, now: i32) -> Result<()> {
        let slot = self.vilmark_slot();
        match self.info.monster_index {
            50072
                if matches!(self.state, State::Knockback(_))
                    && i64::from(self.hp) * 2 < i64::from(self.max_hp())
                    && !self.vilmark.as_ref().unwrap().equipped =>
            {
                let slot = self
                    .temporary_equipment
                    .part(MASK)
                    .context("missing mask slot")?;
                self.temporary_equipment.activate(MASK, true)?;
                self.temporary_equipment.activate(EYES, true)?;
                self.remove_equipment(&[slot]);
                self.vilmark.as_mut().unwrap().equipped = true;
            }
            _ if self.ivan() && slot == Some(1) => self.ivan_notification(14, now)?,
            50071 => {
                if self.vilmark.as_ref().unwrap().fired {
                    self.native.sound_groups.push((0, None));
                }
                self.vilmark.as_mut().unwrap().fired = false;
            }
            17 => {
                // 843C90 的旧状态 9 跳 843A1D。退出被抓时用 D14 设置保护计时。
                if previous == State::Held && self.state != State::Held {
                    self.request_speech(24, Some(0), false); // 843A2B
                    self.vilmark.as_mut().unwrap().grab_protection =
                        Some(now.wrapping_add(self.data.vilmark.as_ref().unwrap().ints[14]));
                }
                let v = self.vilmark.as_mut().unwrap();
                if slot == Some(1) && v.stage < 4 {
                    v.stage += 1;
                }
                v.fired = false;
                if slot == Some(5) {
                    v.received_thunder = 0;
                }
                if slot == Some(2) {
                    v.received_laser = false;
                }
                v.laser = None;
                self.native.flame = None;
                if let State::Attack(i) = previous
                    && self.data.skills[i].index == 3
                {
                    self.native.sound_groups.push((16, None));
                }
                match slot {
                    Some(2) => self.native_layer(1, 100, [0; 2], now)?,
                    Some(3) => self
                        .native
                        .sound_groups
                        .push((16, Some("FLAMETHROWER_LOOP"))),
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// 83FCF7、840107 检查准备主体仍在播放才切 TackleRun。运动和攻击框继续使用原槽一。
    pub(super) fn advance_tackle(
        &mut self,
        map: &CNRDMap,
        now: i32,
        dt: i32,
        entered: &mut Vec<usize>,
        controller: bool,
        elapsed: i32,
    ) -> Result<bool> {
        let p = &self.data.vilmark.as_ref().unwrap().ints;
        let (ready, speed, acceleration) = (p[14], p[13], p[12]);
        if elapsed < ready {
            return Ok(true);
        }
        if self.attack_motion.extra != Some(1) {
            self.set_extra(1, now, entered)?;
            self.start_horizontal_slide(self.right, speed, -acceleration)?;
            self.native.sound_groups.push((0, Some("TAU_RUSH_LOOP")));
            self.vilmark.as_mut().unwrap().fired = true;
        }
        if controller {
            let before = self.position[0];
            let delta = dt.min(elapsed - ready);
            self.fly(map, delta)?;
            if delta > 0 && self.position[0] == before {
                self.switch(State::Waiting, now)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// 8581DB 的附加状态与 7C95B0 的报警位置独立于普通动作。
    pub(super) fn receive_vilmark_state(
        &mut self,
        map: &CNRDMap,
        state: u8,
        args: &[i32],
        now: i32,
    ) -> Result<Option<bool>> {
        match (self.info.monster_index, state, args) {
            (5007, 19, &[e]) => Ok(Some(self.change_element(e, now)?)),
            (60011, 17, &[uid, x, y])
                if self.hp > 0
                    && self.vilmark.as_ref().unwrap().alarm.is_none()
                    && (0..i32::from(u16::MAX)).contains(&uid)
                    && self.accept_alarm_position(map, uid as u16, [x, y]) =>
            {
                self.vilmark.as_mut().unwrap().explosion = Some((uid as u16, [x, y]));
                self.begin_alarm([x, y, 0], now);
                Ok(Some(true))
            }
            (5007, 19, _) | (60011, 17, _) => Ok(Some(false)),
            _ => Ok(None),
        }
    }

    /// 05 附加状态只发布一次，不覆盖同帧的攻击和受击请求。
    fn publish_vilmark(&mut self, state: u8, arguments: Vec<i32>) {
        let [network_id, object_id] = self.identity();
        self.vilmark.as_mut().unwrap().pending.push(SetStatePacket {
            network_id,
            object_id,
            state,
            arguments,
        });
    }

    /// 85AA60 的移动速度与霸体同挂同卸。8599AB 倒地后从最后一次检查重新计五秒。
    fn advance_heart(&mut self, now: i32) {
        let half = i64::from(self.hp) * 2 <= i64::from(self.max_hp());
        let v = self.vilmark.as_mut().unwrap();
        if self.state == State::Damage && v.stage != 0 {
            if v.stage == 1 {
                *self.native_multipliers.entry(stat::MOVE_SPEED).or_insert(1.) -= 0.5;
            }
            v.stage = 2;
            v.since = now;
        } else if v.stage == 0 && half || v.stage == 2 && now.wrapping_sub(v.since) >= 5000 {
            if v.stage == 0 {
                self.native.sounds.push("AURA_FURY");
            }
            v.stage = 1;
            *self.native_multipliers.entry(stat::MOVE_SPEED).or_insert(1.) += 0.5;
        }
    }

    /// 857A64 的 95% 阈值与 849B00 的生命和同伴条件检查由对象控制席执行。
    pub(super) fn advance_vilmark(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        if self.ivan_captain() {
            self.advance_ivan_tint(now);
        }
        match self.info.monster_index {
            5005 => self.blood_target(player, party, apcs),
            50072 => {
                if matches!(self.state, State::Knockback(_))
                    && !self.vilmark.as_ref().unwrap().equipped
                {
                    self.enter_vilmark(self.state, now)?;
                }
                self.advance_heart(now);
            }
            5007 => {
                let p = self.data.vilmark.clone().unwrap();
                if party.controller
                    && self.vilmark.as_ref().unwrap().element.is_none()
                    && (self.hp as f32 * 100. / self.max_hp() as f32) as i32 <= p.ints[2]
                {
                    let e = (player.runtime.damage.random_value() % 4) as i32;
                    if self.change_element(e, now)? {
                        self.publish_vilmark(19, vec![e]);
                    }
                }
                let mut pos = self.position();
                pos[2] += self.hit_height() / 2;
                let v = self.vilmark.as_mut().unwrap();
                if std::mem::take(&mut v.fired) {
                    p.enchant.as_ref().unwrap().emit(
                        &mut player.particles,
                        pos,
                        self.right,
                        None,
                        now,
                    )?;
                }
                Motion::advance_layers(&mut v.layers, now)?;
            }
            17 => self.advance_cow(player, party, apcs, map, now)?,
            60011 => self.advance_robot(player, party, map, now)?,
            _ => {}
        }
        Ok(())
    }
}

impl Monster {
    /// 7C9620 的爆炸等级来自报警机器人整数参数一。
    pub(super) fn robot_explosion_level(&self) -> i32 {
        self.data.vilmark.as_ref().unwrap().ints[1]
    }

    /// 7C9A91 怪物等级由报警机器人的第三项指定。
    pub(super) fn robot_level(&self) -> i32 {
        self.data.vilmark.as_ref().unwrap().ints[2]
    }

    /// 842953 的 MOB 固定为 60011，等级按整数参数十二，走直接召唤。
    pub(super) fn alarm_robot(&self) -> Option<(u16, u8)> {
        (self.info.monster_index == 17)
            .then(|| (60011, self.data.vilmark.as_ref().unwrap().ints[12] as u8))
    }

    /// 842D14 的十二组偏移每组最多三道落雷。
    pub(super) fn metacow_warning_count(&self) -> u8 {
        (self.data.vilmark.as_ref().unwrap().ints[4].clamp(0, 12) * 3) as u8
    }

    /// 842917 和 7C9A81 都把随机点传给 +BC，按当前地图轮廓找可放置位置。
    fn summon_at(&mut self, map: &CNRDMap, id: u16, level: u8, point: [i32; 2]) -> Result<()> {
        let foot = self.footprint();
        if let Some([x, y]) = crate::global::motion::SimpleMoveToNearMovablePos(point, 320, |x, y| {
            let mut f = foot;
            f.position = [x, y, 0];
            map.can_place_instance(&f, self.data.floating_height, &[], &self.passage)
        }) {
            self.queue_native_summon(id, level, false, [x, y, 0])?;
        }
        Ok(())
    }

    /// 844150 按动作分别消费一次性帧事件和持续喷射。843CC0 只在站立时跨入下一阶段。
    fn advance_cow(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let params = self.data.vilmark.clone().unwrap();
        let p = &params.ints;
        let cow = params.cow.as_ref().unwrap();
        let [x, y, z] = self.position();
        let sign = if self.right { 1 } else { -1 };
        let slot = self.vilmark_slot();
        let has_robot = party.before.iter().chain(party.after).any(|m| {
            m.info.monster_index == 60011 && !m.acknowledged && m.hp > 0 && m.team() == self.team()
        });
        // 8447B5…8447EF 被抓期间暂停检查。结束后只能消费一次。
        if self.state != State::Held && self.vilmark.as_ref().unwrap().grab_protection.is_some_and(|end| now.wrapping_sub(end) >= 0) {
            self.vilmark.as_mut().unwrap().grab_protection = None;
            self.request_speech(24, Some(1), false);
        }
        let stage = self.vilmark.as_ref().unwrap().stage;
        let max = self.max_hp();
        let v = self.vilmark.as_mut().unwrap();
        if has_robot {
            if v.shield.is_none() {
                // 8448BF 的 AD7B20 直接指定两轴倍率，8448EB 的节点纵偏移固定为 -20。
                let mut shield = cow.shield.start(now)?;
                shield.setImageRate([self.data.motion_scale; 2]);
                v.shield = Some(shield);
            }
            ProcAnimation(v.shield.as_mut().unwrap(), now)?;
        } else {
            v.shield = None;
        }
        if let Some(i) = self.data.attack_slot(4) {
            self.attack_timers[i].set_enabled(now.wrapping_sub(v.grab_ready) >= 0);
        }
        if self.state == State::Waiting
            && stage < 4
            && self.hp < (f64::from(max) * f64::from(p[stage]) * f64::from(0.01_f32)) as i32
            && party.controller
        {
            self.start_native_slot(1, now)?;
            return Ok(());
        }
        if std::mem::take(&mut v.feedback) {
            cow.circle.emit(
                &mut player.particles,
                [x + sign * 250, y, 0],
                self.right,
                None,
                now,
            )?;
            self.native.sounds.push("STONE_LASER_FIRE");
        }
        let frame = GetAnimationFrameIndex(&self.animation).unwrap_or_default();
        match slot {
            Some(0 | 2) if frame >= 4 && !v.fired => {
                v.fired = true;
                self.objects.outputs.push((
                    0,
                    [x, y, z],
                    self.right,
                    crate::action::Command::Shake([4, 500]),
                ));
                if slot == Some(2)
                    && party.controller
                    && let Some(id) = v.laser.take()
                {
                    let pos = std::iter::once(&*player)
                        .chain(party.others.iter().copied())
                        .chain(apcs.iter().map(|a| &a.player))
                        .find(|a| a.runtime.network_identity == Some(id) && !a.runtime.hp.dead)
                        .map(|a| a.runtime.position())
                        .or_else(|| {
                            party
                                .before
                                .iter()
                                .chain(party.after)
                                .find(|m| m.identity() == id && m.hp > 0)
                                .map(Monster::position)
                        });
                    if let Some([tx, ty, _]) = pos {
                        self.native.markers.push([tx, ty]);
                        self.native.sounds.push("STONE_LASER_FIRE");
                        cow.circle.emit(
                            &mut player.particles,
                            [x + sign * 250, y, 0],
                            self.right,
                            None,
                            now,
                        )?;
                    }
                }
            }
            Some(1) if frame >= 1 && !v.fired => {
                v.fired = true;
                self.native.sounds.push("R_HYPER_TAU_ATK");
                self.objects.outputs.push((
                    0,
                    [x, y, z],
                    self.right,
                    crate::action::Command::Shake([5, self.animation.clip.duration_ms()]),
                ));
                if party.controller && stage > 0 {
                    let (index, level) = self.alarm_robot().unwrap();
                    for _ in 0..p[7 + stage] {
                        let direction = if player.runtime.damage.random_value() % 100 < 50 {
                            1
                        } else {
                            -1
                        };
                        let point = [x, y].map(|a| {
                            a + direction * (player.runtime.damage.random_value() % 320) as i32
                        });
                        self.summon_at(map, index, level, point)?;
                    }
                    self.native.sounds.push("ROBOT_SUMMON_MONSTER");
                }
            }
            Some(3) if frame > 2 => {
                let emitter = self
                    .native
                    .flame
                    .get_or_insert_with(|| player.particles.emitter(now));
                if !player.particles.emit_directed(
                    &cow.fire,
                    emitter,
                    [x + sign * 245, y, z + 128],
                    self.right,
                    now,
                    None,
                )? && party.controller
                {
                    self.switch(State::Waiting, now)?;
                }
            }
            Some(5) if frame > 2 && !v.fired => {
                v.fired = true;
                v.lightning = Some((now, 0, self.right));
            }
            _ => {}
        }
        self.advance_cow_thunder(p, now, party.controller, player, party, map)?;
        Ok(())
    }

    /// 842CF0 的落雷计时独立于咆哮 ANI，三条轨迹经同一个 48012 预警消费者。
    fn advance_cow_thunder(
        &mut self,
        p: &[i32],
        now: i32,
        controller: bool,
        player: &PlayerCharacter,
        party: &PartyFrame<'_>,
        map: &CNRDMap,
    ) -> Result<()> {
        let Some((due, n, right)) = self.vilmark.as_ref().unwrap().lightning else {
            return Ok(());
        };
        if !controller || now.wrapping_sub(due) < 0 {
            return Ok(());
        }
        let [x, y, _] = self.position();
        let x = x + if right { 1 } else { -1 } * (25 + 50 * n as i32);
        let dy = (n as i32 + 1) * 10;
        let dir = std::iter::once(player)
            .chain(party.others.iter().copied())
            .find(|a| {
                a.runtime
                    .network_identity
                    .map(crate::action::Key::Character)
                    == self.control.target
            })
            .map_or(1, |a| if GetYPos(&a.runtime) > y { 1 } else { -1 });
        self.native.sounds.push("BEFORE_THUNDER");
        for d in [0, dy, -dy] {
            let mut foot = self.footprint();
            foot.position = [x, y + d * dir, 0];
            if map.can_place_instance(&foot, 0, &[], &self.passage) {
                self.native.lotus.push(dnf_protocol::peer::WarningData {
                    index: 30070,
                    level: 10,
                    speed: 200,
                    direction: 4,
                    position: [x as i16, (y + d * dir) as i16, 0],
                });
            }
        }
        self.vilmark.as_mut().unwrap().lightning = ((n + 1) < p[4].clamp(0, 12) as usize)
            .then_some((now.wrapping_add(p[5]), n + 1, right));
        Ok(())
    }

    /// 05 与 15 任一先到时记录控制席的落点，后一个包必须与第一个相符。
    pub(super) fn accept_alarm_position(&self, map: &CNRDMap, uid: u16, [x, y]: [i32; 2]) -> bool {
        (0..map.columns() as i32 * 16).contains(&x)
            && (0..map.rows() as i32 * 12).contains(&y)
            && self
                .vilmark
                .as_ref()
                .unwrap()
                .explosion
                .is_none_or(|old| old == (uid, [x, y]))
    }

    /// 7C9500 在基础思考之前锁定撤离点。模式二十五保留起点，不按每帧的新位置重设。
    pub(super) fn advance_robot_ai(&mut self, target: Option<[i32; 3]>, now: i32) -> Result<()> {
        if self.info.monster_index != 60011 {
            return Ok(());
        }
        if self.native_ai_mode.mode != 25
            && let Some([tx, ty, _]) = target
        {
            let [x, y, _] = self.position();
            self.set_native_ai_destination(
                [
                    x + if x < tx { -320 } else { 320 },
                    y + if y < ty { 64 } else { -64 },
                ],
                now,
            )?;
        }
        self.advance_native_ai_mode_base(target.is_some(), now)
    }

    /// 7C9490 和 7C9934 按机器人自身身份停止十七组。注销与倒计时可能发生在同一帧。
    pub(super) fn stop_robot_clock(&mut self) {
        if let Some(v) = &mut self.vilmark
            && std::mem::take(&mut v.ticking)
        {
            self.native.sound_groups.push((17, None));
        }
    }

    /// 7C9620 和接收状态十七都在原坐标播放一次震地，控制端另行创建伤害对象。
    fn begin_alarm(&mut self, pos: [i32; 3], now: i32) {
        self.vilmark.as_mut().unwrap().alarm = Some((pos, now));
        self.native.sounds.push("ROBOT_EX_02");
        self.stop_robot_clock();
    }

    /// 7C9820 只允许存活到倒计时终点的机器人发出爆炸和四次召唤。状态十七保存原坐标。
    fn advance_robot(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let p = self.data.vilmark.clone().unwrap();
        if let Some((pos, start)) = self.vilmark.as_ref().unwrap().alarm {
            if !self.vilmark.as_ref().unwrap().feedback {
                p.earthquake.as_ref().unwrap().emit(
                    &mut player.particles,
                    pos,
                    self.right,
                    None,
                    now,
                )?;
                self.vilmark.as_mut().unwrap().feedback = true;
            }
            if party.controller && now.wrapping_sub(start) >= 3000 {
                if !party.others.is_empty() {
                    party.summons.removed.push(
                        dnf_protocol::peer::ObjectMessage::Destroy(self.identity()).message()?,
                    );
                }
                self.retire_immediately(now)?;
            }
            return Ok(());
        }
        let left = p.ints[0] - now.wrapping_sub(self.created);
        // 7C9967…7C9990 倒计时正值先排除最后六百毫秒的引爆分支。
        if (601..3000).contains(&left) && !self.vilmark.as_ref().unwrap().alarm_spoken {
            self.vilmark.as_mut().unwrap().alarm_spoken = true;
            self.request_speech(24, Some(0), false);
        }
        // 7C98D2 比较当前主体。移动、停步或受击换掉 Boom 后要补回主体和附层。
        if (1..=600).contains(&left) && self.attack_motion.extra != Some(1) {
            self.set_extra(1, now, &mut vec![])?;
            self.native_layer(2, 100, [0, 0], now)?;
            if !self.vilmark.as_ref().unwrap().fired {
                self.vilmark.as_mut().unwrap().fired = true;
                self.stop_robot_clock();
                self.native.sounds.push("ROBOT_CLICK_EX");
            }
        }
        if left > 0 || !party.controller {
            return Ok(());
        }
        let pos = self.position();
        let def = self.data.attack_motion.stationary[&40002].clone();
        self.native_stationary(
            player,
            party,
            now,
            self.identity(),
            def,
            pos,
            self.right.into(),
            p.ints[1],
            false,
        )?;
        let id = self
            .objects
            .instances
            .last()
            .and_then(|o| o.peer_id)
            .context("missing robot explosion")?;
        self.publish_vilmark(17, vec![i32::from(id[1]), pos[0], pos[1]]);
        self.begin_alarm(pos, now);
        p.earthquake
            .as_ref()
            .unwrap()
            .emit(&mut player.particles, pos, self.right, None, now)?;
        self.vilmark.as_mut().unwrap().feedback = true;
        for child in [50071, 5005, 5006, 5007] {
            let [sx, sy] = [0; 2].map(|_| {
                if player.runtime.damage.random_value() % 100 < 50 {
                    1
                } else {
                    -1
                }
            });
            let point = [
                pos[0] + sx * (player.runtime.damage.random_value() % 240) as i32,
                pos[1] + sy * (player.runtime.damage.random_value() % 80) as i32,
            ];
            self.summon_at(map, child, p.ints[2] as u8, point)?;
        }
        Ok(())
    }
}

impl Battle {
    /// 7C9446、7C94AE 的计数按房间存活实例求值，接收席和控制席各自维护无对象的十九组。
    pub fn robot_alert(&self) -> Option<&'static str> {
        self.monsters
            .iter()
            .any(|m| {
                m.info.monster_index == 60011
                    && !m.acknowledged
                    && m.hp > 0
                    && m.vilmark.as_ref().unwrap().alarm.is_none()
            })
            .then_some("ROBOT_ALERT_LOOP")
    }
}
