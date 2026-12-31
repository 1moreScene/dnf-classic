//! 龙人之塔。原生行动与 MOB 攻击槽分开，状态及物件由控制端发布。
use crate::character::damage::FallKind;
use crate::global::animation::{CreateAnimation, GetAnimationFrameIndex, IsEnd, ProcAnimation};
use crate::global::attack::GetAttackType;
use crate::global::object::{GetZPos, IsBoss, IsMyControlObject};
use super::*;
use crate::{action::Key, passive_object::EffectClip};
use dnf_protocol::peer::{
    MonsterMessagePacket, ParticleMovement, PassiveObjectPacket, SetStatePacket,
};

/// 623830 的 +884、+888 属于牢笼实例。两个落点可能先后捕获同一目标。
pub(super) struct CageOrigin {
    object: [u16; 2],
    target: [u16; 2],
    position: [i32; 3],
}

/// E1B814 与 E1BF0C 的共用虚函数，包括 7FE190、7FCCA0 和 7FE970。
pub(super) fn lakius(id:u16)->bool { matches!(id,71|50007) }

pub(super) struct Parameters {
    layers: BTreeMap<usize, Arc<Motion>>,
    call: Option<[i32; 2]>,
    split: Option<[EffectClip; 2]>,
    guard: Option<[EffectClip; 2]>,
    basis: i32,
    shot: Option<Projectile>,
}
#[derive(Clone, Copy)]
pub(super) struct Split {
    pub(super) side: u8,
    pub(super) uid: u16,
    origin: [i32; 3],
    start: i32,
    duration: i32,
    installed: bool,
}
/// 4FEF15 按受体记本次接触，异席的心脏攻击还要用原接触框核对 4BBE00。
struct BodyContact {
    target: [u16; 2],
    pending: Option<(u32, [i16; 5])>,
}
#[derive(Default)]
pub(super) struct Instance {
    body_contacts: Vec<BodyContact>,
    pub(super) split: Option<Split>,
    divided: bool,
    hidden: bool,
    next_cage: i32,
    shot_used: bool,
    replaying: bool,
    sound: bool,
    last_call: i32,
    alert: Option<[u16; 2]>,
    flap: bool,
    found: bool,
    backward: bool,
    biting: bool,
    // 8027D1 的命令字段与 801BCC 的发射准备位相互独立。
    wing_command: Option<u16>,
    pub(super) pending: Option<SetStatePacket>,
}
impl Parameters {
    /// 原版 +3B0 保留空槽位置。直接构造的幻影、格挡和下落物件从 EXE 中的路径加载。
    pub(super) fn load(
        pvf: &Archive,
        id: u16,
        basis: i32,
        mob: &Doc,
        motion: impl Fn(&str, usize) -> Result<Option<Motion>>,
        custom: &mut BTreeMap<usize, Motion>,
    ) -> Result<Option<Arc<Self>>> {
        let mut layers = BTreeMap::new();
        let slots: &[usize] = match id {
            50 => &[0, 8],
            51 => &[4],
            70 | 72 => &[0],
            _ if lakius(id) => &[0, 3, 4, 5],
            _ => return Ok(None),
        };
        for &i in slots {
            layers.insert(
                i,
                Arc::new(motion("[etc motion]", i)?.context("missing dragon layer")?),
            );
        }
        if lakius(id) {
            custom.insert(0, motion("[etc motion]", 1)?.context("missing guard")?);
        }
        let call = if matches!(id, 70 | 72) {
            Some(mob.field("[int data]")?.numbers()?)
        } else {
            None
        };
        let split = if id == 71 {
            Some([
                EffectClip::load(pvf, "monster/draconian/dlani/ef_hallucination1.ani")?,
                EffectClip::load(pvf, "monster/draconian/dlani/ef_hallucination2.ani")?,
            ])
        } else {
            None
        };
        let guard = if lakius(id) {
            Some([
                EffectClip::load(pvf, "character/swordman/effect/animation/guard/spark.ani")?,
                EffectClip::load(pvf, "monster/draconian/passiveobject/guardeffect.ani")?,
            ])
        } else {
            None
        };
        let shot = match id {
            _ if lakius(id) => Some(Projectile::load(
                pvf,
                267,
                "passiveobject/mapobject/trap/particle/cage.ptl",
            )?),

            _ => None,
        };
        Ok(Some(Arc::new(Self {
            basis,
            layers,
            call,
            split,
            guard,
            shot,
        })))
    }
}

impl Monster {
    /// 944736 在攻击者控制席仍需执行的本体回调。只转发具有这些回调的原动作。
    pub(super) fn dragon_body_callback(&self) -> bool {
        matches!(self.state, State::Attack(i) if self.info.monster_index == 50007
            || (matches!(self.info.monster_index, 50 | 71) && self.data.skills[i].index == 1))
    }

    /// 同一攻击对每个受体只登记一次。STUCK 也占用本轮命中，但不会产生额外 14h。
    pub(super) fn note_dragon_body_contact(&mut self, p: &HitPacket) -> bool {
        let pending =
            (self.dragon_heart() && !p.stuck).then_some((p.contact_x_bits, p.contact_remaining));
        let contacts = &mut self.dragon.as_mut().unwrap().body_contacts;
        if contacts.iter().any(|c| c.target == p.target) {
            return false;
        }
        contacts.push(BodyContact {
            target: p.target,
            pending,
        });
        true
    }

    /// 4BE060 在异席不写 HP，4BBF74 因而读回原值。只接收相同对象、接触框和原差额的一次回报。
    pub(super) fn take_heart_report(&mut self, p: &dnf_protocol::peer::HpDamagePacket) -> bool {
        if !p.critical
            || p.hp <= 0
            || p.damage != p.hp - p.hp / 3
            || p.applied != p.damage
            || p.additional != 0
            || p.response != 0
        {
            return false;
        }
        let Some(c) = self.dragon.as_mut().and_then(|d| {
            d.body_contacts.iter_mut().find(|c| {
                c.target == p.target && c.pending == Some((p.contact_x_bits, p.contact_remaining))
            })
        }) else {
            return false;
        };
        c.pending = None;
        true
    }

    /// 7FD110…7FD125 以原 HP 减商同时写入两个伤害字段，4BBF74 单独取受体实际 HP。
    fn heart_report(
        &self,
        target: [u16; 2],
        contact: CollisionBox,
        before: i32,
        hp: i32,
    ) -> dnf_protocol::peer::HpDamagePacket {
        let damage = before - before / 3;
        let mut report = crate::combat::damage_number::report(
            self.identity(),
            target,
            contact,
            crate::combat::damage::DamageCalculationResult {
                damage,
                critical: true,
                recorded_additional_damage: 0,
            },
            before,
            hp,
            0,
        );
        report.applied = damage;
        report
    }

    /// 7FD110 不检查 +40C 的返回值，异席向显示层和对等端发送原生命，不能代受体减血。
    pub(super) fn report_remote_heart(
        &self,
        p: &HitPacket,
        hp: i32,
        position: [i32; 3],
        registry: &mut summon::Registry,
    ) {
        if hp > 0 && self.dragon_heart() && !p.stuck {
            let contact = crate::combat::hit_receive::hit_contact(p);
            let report = self.heart_report(p.target, contact, hp, hp);
            registry.native_reports.push((report, position));
            registry.contact_creations.push(report.message());
        }
    }

    /// 7FD070 位于受体 +274 之前。+40C(当前 HP / 3, 0, 来源) 请求剩余生命，正值延迟同步。
    pub(super) fn heart_character(
        &self,
        p: &mut PlayerCharacter,
        contact: CollisionBox,
    ) -> Result<()> {
        let r = &mut p.runtime;
        let before = r.hp.value;
        if before > 0 && r.request_hp(before / 3, false)? {
            let target = r.network_identity.context("missing heart target")?;
            r.record_damage_report(self.heart_report(target, contact, before, r.hp.value))?;
        }
        Ok(())
    }

    /// 7FD0C9 的活动对象包含召唤怪物，复用 +410 赋值、复活和死亡流程，不再触发一次受击。
    pub(super) fn heart_monster(
        &self,
        target: &mut Monster,
        contact: CollisionBox,
        now: i32,
    ) -> Result<()> {
        let before = target.hp;
        if before > 0 {
            target.assign_act_hp(before / 3, now)?;
            target.record_damage(self.identity(), before - before / 3);
            target.sync.reports.push(self.heart_report(
                target.identity(),
                contact,
                before,
                target.hp,
            ));
        }
        Ok(())
    }

    /// E1B814 +314（7FCCA0）在 5074E0 返回后检查首个输出字节。4BBF84 按暴击标记写入 14h。
    pub(super) fn lakius_critical(
        &self,
        value: &mut crate::combat::damage::DamageCalculationResult,
    ) {
        if lakius(self.info.monster_index) && value.critical {
            value.damage = value.damage.wrapping_mul(2);
        }
    }
    /// 7FDD70 的起身请求直接使用原攻击槽三，不经过通用冲击波抽取。
    pub(super) fn dragon_rise(&mut self, now: i32) -> Result<bool> {
        if !lakius(self.info.monster_index) || !IsBoss(self.info.monster_type) {
            return Ok(false);
        }
        self.switch(
            State::Attack(self.data.attack_slot(3).context("missing spark")?),
            now,
        )?;
        Ok(true)
    }
    /// +2F4 关闭到状态十九，两个独立的幻影动画仍在原坐标播放。
    pub(super) fn dragon_hidden(&self) -> bool {
        self.dragon.as_ref().is_some_and(|d| d.hidden)
    }
    /// 状态十七由 AI 模式二十二退出，不能由 ANI 自动切回站立。
    pub(super) fn dragon_busy(&self) -> bool {
        self.dragon.as_ref().is_some_and(|d| {
            d.biting || d.hidden || d.split.is_some() || self.state == State::Custom(0)
        })
    }
    /// 7FD070 只对状态八的原槽一附加当前生命扣减。
    pub(super) fn dragon_heart(&self) -> bool {
        lakius(self.info.monster_index)
            && matches!(self.state,State::Attack(i) if self.data.skills[i].index==1)
    }
    /// 05 已由控制端执行过目标、全局占用和冷却检查。接收端不得用尚未到达的目标包重选槽零。
    pub(super) fn receive_cage_cast(&mut self, now: i32) -> Result<()> {
        let slot = self.data.attack_slot(4).context("missing cage")?;
        let d = self.dragon.as_mut().unwrap();
        d.replaying = true;
        let result = self.switch(State::Attack(slot), now);
        self.dragon.as_mut().unwrap().replaying = false;
        result
    }
    /// 7FE243 在选择完槽四之后改写请求，不重抽其余候选。
    pub(super) fn dragon_state(&self, state: State, now: i32) -> State {
        if let Some(d) = &self.dragon
            && !d.replaying
            && lakius(self.info.monster_index)
            && matches!(state,State::Attack(i) if self.data.skills[i].index==4)
            && (self.control.target.is_none()
                || now.wrapping_sub(self.created) < d.next_cage
                || self.control.target.is_some_and(|t| {
                    self.objects.instances.iter().any(|o| {
                        o.cage_target().is_some_and(
                            |id| matches!(t,Key::Character(k)|Key::Monster(k) if k==id),
                        )
                    })
                }))
        {
            return State::Attack(self.data.attack_slot(0).unwrap());
        }
        state
    }
    /// 7FE190 在基类装好攻击动作后按槽启动效果，离开对应状态撤销循环音。
    pub(super) fn enter_dragon(&mut self, previous: State, now: i32) -> Result<()> {
        let p = self.data.dragon.as_ref().unwrap();
        let d = self.dragon.as_mut().unwrap();
        if matches!(self.state, State::Attack(_)) {
            d.body_contacts.clear();
        }
        d.sound = false;
        d.backward = false;
        d.biting = false;
        d.wing_command = None;
        d.shot_used = false;
        let id = self.info.monster_index;
        if self.state == State::Down && previous != State::Down && self.hp == 0 {
            // 4CAE18 读取 +1FF8。803191 和 7FDAD9 分别安装翼龙与龙人的死亡声。
            self.native.sounds.push(if matches!(id, 50 | 51) {
                "FLYDRAGON_DIE"
            } else {
                "DRAGONMAN_DIE"
            });
        }
        if matches!(id, 50 | 51) {
            if matches!(self.state, State::Attack(_)) {
                self.native.sounds.push("FLYDRAGON_HIT");
            }
            if id == 50 && matches!(self.state,State::Attack(i) if self.data.skills[i].index==1) {
                Self::attach_layer(&mut self.attached, &p.layers[&8], 100, [0; 2], now)?;
            }
            return Ok(());
        }
        let n = &mut self.native;
        match previous {
            State::Custom(0) => {
                n.sound_groups.push((16, None));
            }
            State::Moving => n.sound_groups.push((19, None)),
            State::Attack(i) => match self.data.skills[i].index {
                1 if lakius(id) => n.sound_groups.push((18, None)),
                3 => n.sound_groups.push((17, None)),
                _ => {}
            },
            _ => {}
        }
        match self.state {
            State::Moving => n.sound_groups.push((19, Some("DRAGONMAN_ILLUSION_LOOP"))),
            State::Custom(0) => n.sound_groups.push((16, Some("DRGM_SHIELD_LOOP"))),
            State::Attack(i) => {
                n.sounds.push("DRAGONMAN_ATK");
                match self.data.skills[i].index {
                    0 => n.sounds.push("DRAGONMAN_ATK_SHORT"),
                    1 if lakius(id) => {
                        n.sound_groups
                            .push((18, Some("DRAGONMAN_STATIC_READY_LOOP")));
                        for k in [4, 5] {
                            Self::attach_layer(
                                &mut self.attached,
                                &p.layers[&k],
                                100,
                                [0; 2],
                                now,
                            )?;
                        }
                    }
                    2 => n.sounds.push("DRAGONMAN_ATK_LONG"),
                    3 => {
                        n.sounds.push("DRAGONMAN_CAST");
                        n.sound_groups.push((17, Some("DRAGONMAN_SPARK_LOOP")));
                        Self::attach_layer(&mut self.attached, &p.layers[&3], 200, [0; 2], now)?;
                    }
                    4 => {
                        n.sounds.push("DRAGONMAN_JAIL");
                        d.next_cage = now.wrapping_sub(self.created).wrapping_add(2000);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }
    /// 翼龙高于五十时控制端取消攻击。蓝翼龙冲刺先按选中目标调整方向。
    pub(super) fn dragon_attack(
        &mut self,
        i: usize,
        target: [i32; 3],
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        now: i32,
    ) -> Result<()> {
        let id = self.info.monster_index;
        if matches!(id, 50 | 51) && self.position()[2] > 50 {
            self.assign_ai_target(None, now, true);
            return self.switch(State::Waiting, now);
        }
        // 7FEF50 查询全场登记表。本体和分身不能对已在另一只牢笼内的目标再施放。
        if lakius(id)
            && self.data.skills[i].index == 4
            && let Some(key) = self.control.target
            && party
                .before
                .iter()
                .chain(party.after.iter())
                .filter(|m| lakius(m.info.monster_index))
                .flat_map(|m| &m.objects.instances)
                .any(|o| {
                    o.cage_target()
                        .is_some_and(|id| matches!(key,Key::Character(k)|Key::Monster(k) if k==id))
                })
        {
            return self.switch(
                State::Attack(self.data.attack_slot(0).context("missing jab")?),
                now,
            );
        }
        if id == 51 && self.data.skills[i].index == 0 {
            self.right = self.position()[0] <= target[0];
        }
        self.switch(State::Attack(i), now)?;
        self.cast_cage(player, party, target, now)
    }

    /// 7FE3C9 在进入槽四时立即发射。状态请求被改成槽零、回放端、同一动作重入更新时均不创建。
    fn cast_cage(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        at: [i32; 3],
        now: i32,
    ) -> Result<()> {
        if !party.controller
            || !lakius(self.info.monster_index)
            || self.dragon.as_ref().unwrap().shot_used
            || !matches!(self.state,State::Attack(i) if self.data.skills[i].index==4)
        {
            return Ok(());
        }
        let p = self.data.dragon.clone().unwrap();
        let shot = p.shot.as_ref().context("missing cage definition")?;
        let pos = self.cage_spawn(at);
        let handle = self.native_moving(player, party, now, shot, pos, self.right, 0)?;
        let o = self
            .objects
            .instances
            .iter_mut()
            .find(|o| o.id == handle)
            .context("missing cage")?;
        o.set_cage_basis(p.basis);
        self.dragon.as_mut().unwrap().shot_used = true;
        Ok(())
    }

    /// 7FCD10、7FDF50 和 800670 共用 +60C 时钟。模式四、五分别选择接近和追击。
    pub(super) fn dragon_mode(
        &mut self,
        target: bool,
        now: i32,
        mut roll: impl FnMut() -> u32,
    ) -> Result<()> {
        self.advance_native_ai_mode_base(target, now)?;
        if self.native_ai_mode.mode == 0 {
            // 800695、7FCD35、7FDF75 的 +6DC 初始化后不在同次分派再次读取新模式。
            return self.initialize_native_ai_mode(now);
        }
        let mode = self.native_ai_mode.mode;
        let id = self.info.monster_index;
        let next = if matches!(id, 50 | 51) {
            match mode {
                4 => 8,
                13 => 17,
                14 | 15 => {
                    if target {
                        4
                    } else {
                        13
                    }
                }
                17 if target => 8,
                8 if !target => 17,
                5 if !target => 13,
                8 if roll() % 100 < 10 => 5,
                5 if roll() % 100 < 10 => 4,
                _ => return Ok(()),
            }
        } else {
            match mode {
                13..=15 if target => 4,
                4 | 5 if !target => 13,
                4 if roll() % 100 < if lakius(id) { 20 } else { 10 } => 5,
                5 if roll() % 100 < 30 => 4,
                // 7FE085 发现状态十七已被打断时，先退出格挡模式。
                22 if lakius(id) && self.state != State::Custom(0) => 13,
                _ => return Ok(()),
            }
        };
        self.change_native_ai_mode(next, now)
    }
    /// 7FECC0 在 7FE970 之前检查 +1C0 的投射物与 +2BC 的角色归属，STUCK 也进入本回调。
    pub(super) fn dragon_alert(
        &mut self,
        projectile: bool,
        source: Option<[u16; 2]>,
        now: i32,
        mut roll: impl FnMut() -> u32,
    ) {
        if let Some([delay, chance]) = self.data.dragon.as_ref().and_then(|p| p.call)
            && ((roll() % 100) as i32) < chance
            && projectile
            && let Some(d) = &mut self.dragon
            && now.wrapping_sub(self.created).wrapping_sub(d.last_call) > delay
            && source.is_some()
        {
            d.alert = source;
        }
    }

    /// 7FE970 在 50A220 内只对这次碰撞开启 +3008，7FCAC0 修正的是 +314 的输入百分比。
    pub(super) fn dragon_guard(
        &mut self,
        attack: &AttackInfo,
        x: i32,
        contact: CollisionBox,
        defense: &mut crate::combat::defense_response::DefenseResponse,
        controller: bool,
        now: i32,
    ) -> Result<()> {
        if !lakius(self.info.monster_index) || self.state != State::Custom(0) {
            return Ok(());
        }
        let pos = self.position();
        if GetAttackType(attack) != 0 || (x != pos[0] && (x > pos[0]) != self.right) {
            if controller {
                self.change_native_ai_mode(13, now)?;
                self.switch(State::Waiting, now)?;
            }
            return Ok(());
        }
        if defense.kind != 3 {
            defense.kind = 2;
            defense.damage_percent = guard_percent(defense.damage_percent, attack.hit_attack_type);
        }
        let effects = self.data.dragon.as_ref().unwrap().guard.as_ref().unwrap();
        let [x, _, z] = contact.center();
        self.objects.effects.push(effects[0].CreateDrawOnlyObject(
            now,
            [x, pos[1], z],
            self.right,
        )?);
        self.objects
            .effects
            .push(effects[1].AddDrawOnlyAniFromParent(now, pos, [0, 1, 0], self.right)?);
        self.native.sounds.push("SWD_GUARDED");
        self.start_horizontal_slide(!self.right, 300, 3000)?;
        Ok(())
    }
}

/// 7FCB30、7FCB51 保留单精度常量，在乘法后向零截断。
fn guard_percent(value: i32, kind: i32) -> i32 {
    (f64::from(value)
        * f64::from(match kind {
            0 => 0.35f32,
            1 => 0.25,
            _ => 1.,
        })) as i32
}

impl Monster {
    /// 7FDBE0 的领主身份、当前生命和两侧落点由发收两端共用。状态零由决策端检查，
    /// 观察席可在同一帧从上个动作直接收到十八，不能要求额外一条待机通知。
    fn division_ready(&self, map: &CNRDMap) -> bool {
        if self.info.monster_index != 71
            || !IsBoss(self.info.monster_type)
            || self.hp <= 0
            || self.hp.saturating_mul(2) >= self.max_hp()
            || self.dragon.as_ref().unwrap().divided
        {
            return false;
        }
        [-80, 80].into_iter().all(|dx| {
            let mut foot = self.footprint();
            foot.position[0] += dx;
            foot.position[2] = 0;
            map.can_place_instance(&foot, self.data.floating_height, &[], &self.passage)
        })
    }
    /// 7FE54C 先记下原位，另建前后两层。出场前保留原位用于同步和放置校验。
    fn start_division(&mut self, side: u8, uid: u16, now: i32) -> Result<()> {
        let origin = self.position();
        self.switch(State::Custom(1), now)?;
        let d = self.dragon.as_mut().unwrap();
        let layers = self.data.dragon.as_ref().unwrap().split.as_ref().unwrap();
        let duration = layers[0].start(now)?.clip.duration_ms();
        d.split = Some(Split {
            side,
            uid,
            origin,
            start: now,
            duration,
            installed: false,
        });
        d.divided = true;
        d.hidden = true;
        for (i, layer) in layers.iter().enumerate() {
            let mut at = origin;
            at[1] += i as i32;
            self.objects
                .effects
                .push(layer.CreateDrawOnlyObject(now, at, self.right)?);
        }
        Ok(())
    }
    /// 7FE873 按同一个方向参数在两端还原本体，保留十九的 05 给对等席。
    fn end_division(&mut self, now: i32, publish: bool) -> Result<()> {
        let s = self.dragon.as_ref().unwrap().split.unwrap();
        let mut pos = s.origin;
        pos[0] += if s.side == 0 { 80 } else { -80 };
        self.set_attack_position(pos);
        self.switch(State::Custom(2), now)?;
        let packet = publish.then(|| self.state_packet());
        let d = self.dragon.as_mut().unwrap();
        d.hidden = false;
        d.pending = packet;
        self.switch(State::Waiting, now)
    }
    /// 状态十八只能创建一次，十九不得单独创建怪物。
    pub(super) fn receive_dragon_state(
        &mut self,
        p: &SetStatePacket,
        map: &CNRDMap,
        now: i32,
    ) -> Result<bool> {
        if !lakius(self.info.monster_index) || self.hp <= 0 {
            return Ok(false);
        }
        let d = self.dragon.as_ref().unwrap();
        match (p.state, p.arguments.as_slice()) {
            (17, []) if !d.hidden => self.switch(State::Custom(0), now)?,
            (18, [side @ 0..=1, uid @ 0..=65534])
                if self.division_ready(map) =>
            {
                self.start_division(*side as u8, *uid as u16, now)?
            }
            (19, []) if self.state == State::Custom(1) && d.split.is_some() => {
                self.end_division(now, false)?
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    /// 7FCBC0 的目标状态门和 7FE067 的背面/随机退出。格挡中的反击可直接使用前三槽。
    fn try_guard(
        &mut self,
        target: Option<([i32; 3], i32, bool)>,
        now: i32,
        mut roll: impl FnMut() -> u32,
    ) -> Result<()> {
        let pos = self.position();
        if self.state == State::Custom(0) {
            if !self.native_ai_mode_due(now) {
                return Ok(());
            }
            let behind = target.is_some_and(|(t, _, _)| (t[0] > pos[0]) != self.right);
            let mode = if target.is_none() {
                13
            } else if behind {
                5
            } else if roll() % 100 < 20 {
                4
            } else {
                return Ok(());
            };
            self.change_native_ai_mode(mode, now)?;
            self.switch(State::Waiting, now)?;
            if mode == 4
                && roll() % 100 < 50
                && target.is_some_and(|(p, _, _)| crate::global::motion::GetDistanceObject(pos, p, false) < 100)
            {
                let i = self
                    .data
                    .attack_slot((roll() % 3) as usize)
                    .context("missing riposte")?;
                self.switch(State::Attack(i), now)?;
            }
        } else if matches!(self.state, State::Waiting | State::Moving)
            && self.native_ai_mode.mode != 22
            && let Some((p, state, character)) = target
            && (matches!(state, 7 | 8) || (character && state == 12))
            && crate::global::motion::GetDistanceObject(pos, p, false) < 100
            && roll() % 100 < if self.low_health_condition() { 50 } else { 20 }
        {
            self.change_native_ai_mode(22, now)?;
            self.switch(State::Custom(0), now)?;
        }
        Ok(())
    }
    /// 7FDE00 在槽四进入时锁定目标坐标，粒子从相对高度五百下落。
    fn cage_spawn(&self, at: [i32; 3]) -> [i32; 3] {
        let [x, _, z] = self.position();
        [
            x + (if self.right { 1 } else { -1 }) * (x - at[0]).abs(),
            at[1],
            z + 500,
        ]
    }
    /// +2CC 创建和 15h 接收共用 PTL。服务器席位和物件身份已由 receive_native_throw 验证。
    pub(super) fn receive_dragon_shot(
        &mut self,
        p: &PassiveObjectPacket<ParticleMovement>,
        map: &CNRDMap,
        now: i32,
    ) -> Result<bool> {
        let Some(shot) = &self.data.dragon.as_ref().unwrap().shot else {
            return Ok(false);
        };
        let d = self.dragon.as_ref().unwrap();
        if d.shot_used
            || shot.definition.index != u32::from(p.index)
            || p.motion.right != self.right
        {
            return Ok(false);
        }
        let [x, y, z] = p.motion.position;
        if !(0..map.columns() as i32 * 16).contains(&x) || !(0..map.rows() as i32 * 12).contains(&y)
        {
            return Ok(false);
        }
        if !matches!(self.state,State::Attack(i) if self.data.skills[i].index==4)
            || self.cage_spawn([x, y, z]) != [x, y, z]
        {
            return Ok(false);
        }
        let yaw = shot.initial_yaw()?;
        if shot.movement([x, y, z], self.right, yaw)? != p.motion {
            return Ok(false);
        }
        let stats = self.attack_values();
        let o = shot.fire(
            &mut self.objects,
            now,
            [x, y, z],
            self.right,
            shot.lifetime().unwrap_or(-1),
            [yaw.into(), shot.pitch()],
        )?;
        o.set_cage_basis(self.data.dragon.as_ref().unwrap().basis);
        o.inherit_monster(&stats);
        o.set_monster_creator(p.owner);
        o.receive_projectile(p.identity);
        self.dragon.as_mut().unwrap().shot_used = true;
        Ok(true)
    }
    /// 7FCE00 按实际帧发声。退行更换主体，保留物理朝向和攻击槽。
    fn dragon_walk(&mut self, now: i32) -> Result<()> {
        let frame = GetAnimationFrameIndex(&self.animation).unwrap_or(0);
        let d = self.dragon.as_mut().unwrap();
        // 7FDAF7 安装 +2698。50B54C 在第一次取得目标时消费并清空。
        if !d.found && self.control.target.is_some() {
            d.found = true;
            self.native.sounds.push("DRAGONMAN_FIND");
        }
        if self.state == State::Moving {
            let backward =
                (self.walking_velocity[0] > 0.) != self.right || self.walking_velocity[0] == 0.;
            if backward != d.backward {
                d.backward = backward;
                self.changed_motion =
                    backward.then(|| self.data.dragon.as_ref().unwrap().layers[&0].clone());
                self.animation = CreateAnimation(
                    self.changed_motion
                        .as_deref()
                        .unwrap_or_else(|| self.data.motion(self.state))
                        .clip
                        .clone(),
                    now)?;
                self.refresh_instance_clip();
                ProcAnimation(&mut self.animation, now)?;
            }
        }
        let d = self.dragon.as_mut().unwrap();
        if let State::Attack(i) = self.state
            && !d.sound
        {
            let tag = match self.data.skills[i].index {
                0 if frame >= 3 => "DRGM_ATK1",
                1 if lakius(self.info.monster_index) && frame == 1 => {
                    self.native.sound_groups.push((18, None));
                    "DRAGONMAN_STATIC"
                }
                2 if frame >= 4 => "DRGM_ATK2",
                _ => return Ok(()),
            };
            d.sound = true;
            self.native.sounds.push(tag);
        }
        Ok(())
    }
    /// 802180 等待 ETC 8 播完，4B0 设置冲刺并在速度归零时停止加速。
    pub(super) fn serimalion_dash(&mut self, map: &CNRDMap, elapsed: i32, dt: i32) -> Result<()> {
        if self.attack_motion.axes.is_some() {
            return self.fly(map, dt);
        }
        if elapsed > 0
            && elapsed
                >= self.data.dragon.as_ref().unwrap().layers[&8]
                    .clip
                    .duration_ms()
        {
            self.start_horizontal_slide(self.right, 1400, 4000)?;
        }
        Ok(())
    }
    /// 8034A0 只在原槽一实际命中活动对象时请求自身状态四。
    pub(super) fn wing_impact(&mut self, now: i32) -> Result<bool> {
        if self.info.monster_index != 50
            || !matches!(self.state,State::Attack(i) if self.data.skills[i].index==1)
        {
            return Ok(false);
        }
        self.enter_reaction(State::Damage, FallKind::Power.impact(200, 200), now)?;
        Ok(true)
    }
    /// 8017D0 直接安装 ETC 0 和第二份攻击资料，不改变状态八的攻击下标。
    pub(super) fn wing_bite_slot(&self) -> Option<usize> {
        self.dragon
            .as_ref()
            .filter(|d| d.biting)
            .and_then(|_| self.data.attack_slot(1))
    }
    /// 801EC0 读取等待动作的第三帧。蓝翼龙冲刺走 MOB 的 dash attack。

    fn wing_update(&mut self) -> Result<()> {
        let d = self.dragon.as_mut().unwrap();
        // 802686 → 4A7C50。单独的 12h 不安装动画，也不能将 +3114 置一。
        if d.wing_command.take() == Some(0x12) {
            let layer = &self.data.dragon.as_ref().unwrap().layers[&4];
            self.attached
                .retain(|(a, _)| !Arc::ptr_eq(&a.clock.clip, &layer.clip));
        }
        if self.state == State::Moving && self.walking_velocity[0] != 0. {
            self.right = self.walking_velocity[0] > 0.;
        }
        let flap = matches!(self.state, State::Waiting | State::Moving)
            && GetAnimationFrameIndex(&self.animation) == Some(3);
        if flap && !d.flap {
            self.native.sounds.push("FLYDRAGON_FLAP");
        }
        d.flap = flap;

        Ok(())
    }
    /// 7FCE00、7FD150。施放、AI 请求和回放的声音/附层分别由各自时钟负责。
    pub(super) fn advance_dragon(
        &mut self,
        player: &mut PlayerCharacter,
        party: &mut PartyFrame<'_>,
        apcs: &[Apc],
        map: &CNRDMap,
        now: i32,
        dt: i32,
    ) -> Result<()> {
        let id = self.info.monster_index;
        if let Some(s) = self.dragon.as_ref().unwrap().split {
            if party.controller
                && self.state == State::Custom(1)
                && now.wrapping_sub(s.start) >= s.duration
            {
                self.end_division(now, true)?;
            }
            return Ok(());
        }
        if self.dragon_hidden() {
            return Ok(());
        }
        if matches!(id, 50 | 51) {
            self.wing_update()?;
        } else {
            self.dragon_walk(now)?;
        }
        if !lakius(id) && !self.dragon.as_ref().unwrap().biting {
            return Ok(());
        }
        let target = self.guard_target(player, party, apcs);
        if self.state == State::Custom(0) && self.attack_motion.axes.is_some() {
            self.fly(map, dt)?;
        }
        if party.controller && lakius(id) {
            if id==50007 && self.native_ai_mode_due(now) {
                let targets=self.status_targets(player,party,apcs);
                self.sius_thunder(targets,||player.runtime.damage.random_value());
            }
            if self.native_ai_mode_due(now)
                && matches!(self.state, State::Moving | State::Waiting)
                && self.division_ready(map)
            {
                let used = party
                    .before
                    .iter()
                    .chain(party.after.iter())
                    .map(|m| m.identity()[1])
                    .collect();
                let uid = summon::allocate(player, &used)?;
                player.objects.summon_ids.insert(uid);
                self.start_division((player.runtime.damage.random_value() % 2) as u8, uid, now)?;
                return Ok(());
            }
            self.try_guard(target, now, || player.runtime.damage.random_value())?;
        }
        if let Some((at, _, _)) = target {
            self.cast_cage(player, party, at, now)?;
        }
        if self.dragon.as_ref().unwrap().biting && IsEnd(&self.animation) {
            self.dragon.as_mut().unwrap().biting = false;
            self.changed_motion = None;
            self.animation = CreateAnimation(self.data.idle.clip.clone(), now)?;
            ProcAnimation(&mut self.animation, now)?;
        }
        Ok(())
    }
}

impl Battle {
    /// 7FE745 以原等级构造普通 71，沿用场景编号 100 与状态中的 UID，不创建第二条 MAP 出生记录。
    pub(super) fn install_dragon_copies(&mut self) -> Result<()> {
        let mut copies = Vec::new();
        for m in &mut self.monsters {
            let Some(s) = m
                .dragon
                .as_ref()
                .and_then(|d| d.split)
                .filter(|s| !s.installed)
            else {
                continue;
            };
            let mut copy = m.spawn_copy([100, s.uid], s.origin, m.team(), s.start)?;
            copy.hp = m.hp;
            let d = copy.dragon.as_mut().unwrap();
            d.divided = true;
            d.hidden = true;
            m.dragon.as_mut().unwrap().split.as_mut().unwrap().installed = true;
            self.target_registry.register(Key::Monster(copy.identity()));
            copies.push(copy);
        }
        self.monsters.extend(copies);
        Ok(())
    }

    /// 7FE8CD 恢复另一侧的分身。龙人受击广播 1D/14，两个 WORD 按对象号、网络号的顺序发送。
    pub(super) fn finish_dragons(&mut self, now: i32) -> Result<()> {
        if !self.monsters.iter().any(|m| m.dragon.is_some()) {
            return Ok(());
        }
        self.install_dragon_copies()?;
        for i in 0..self.monsters.len() {
            let m = &mut self.monsters[i];
            let Some(d) = &mut m.dragon else { continue };
            if !d.hidden
                && let Some(s) = d.split.take()
            {
                let mut pos = s.origin;
                pos[0] += if s.side == 0 { -80 } else { 80 };
                if let Some(copy) = self
                    .monsters
                    .iter_mut()
                    .find(|c| c.identity() == [100, s.uid])
                {
                    copy.set_attack_position(pos);
                    copy.dragon.as_mut().unwrap().hidden = false;
                }
            }
            let m = &mut self.monsters[i];
            let Some(target) = m.dragon.as_mut().unwrap().alert.take() else {
                continue;
            };
            let mut count = 0;
            for other in &mut self.monsters {
                if other.info.monster_index != 51 || other.acknowledged || other.hp <= 0 {
                    continue;
                }
                let msg = MonsterMessagePacket {
                    object: other.identity(),
                    controller: self.roster.local,
                    command: 20,
                    arguments: vec![target[1].into(), target[0].into()],
                };
                // 501ACD 同样约束本机回放。发出通知后即计入呼叫间隔，收件者另验控制者。
                if other.master() == Some(msg.controller) {
                    other.dragon.as_mut().unwrap().wing_command = None;
                    other.assign_ai_target(Some(Key::Character(target)), now, true);
                    other.change_native_ai_mode(2, now)?;
                }
                if self.roster.members.iter().flatten().count() > 1 {
                    self.summons.created.push(msg.message()?);
                }
                count += 1;
            }
            if count > 0 {
                let m = &mut self.monsters[i];
                m.dragon.as_mut().unwrap().last_call = now.wrapping_sub(m.created);
                // 7FEE81 在每次实际发出 1Dh/14h 后请求 [on etc] 第零项。
                for _ in 0..count {
                    m.request_speech(24, Some(0), false);
                }
            }
        }
        Ok(())
    }

    /// 8027C0 按身份找活动目标；其他派生类不能消费翼龙的消息。
    pub(super) fn dragon_message(
        &mut self,
        p: &MonsterMessagePacket,
        player: &PlayerCharacter,
        others: &[&PlayerCharacter],
        now: i32,
    ) -> Result<bool> {
        let Some(i) = self
            .monsters
            .iter()
            .position(|m| m.identity() == p.object && m.hp > 0 && !m.acknowledged)
        else {
            return Ok(false);
        };
        if self.monsters[i].master() != Some(p.controller) {
            return Ok(false);
        }
        match (p.command, p.arguments.as_slice()) {
            (0x12, []) if self.monsters[i].info.monster_index == 51 => {
                self.monsters[i].dragon.as_mut().unwrap().wing_command = Some(p.command);
            }
            (20, [uid, network]) if self.monsters[i].info.monster_index == 51 => {
                let (Ok(network), Ok(uid)) = (u16::try_from(*network), u16::try_from(*uid)) else {
                    return Ok(false);
                };
                let target = [network, uid];
                if !self.monsters.iter().any(|m| {
                    m.info.monster_index == 70
                        && m.active()
                        && !m.acknowledged
                        && m.master() == Some(p.controller)
                }) {
                    return Ok(false);
                }
                let key = if std::iter::once(player)
                    .chain(others.iter().copied())
                    .chain(
                        self.apcs
                            .iter()
                            .filter(|a| !a.acknowledged && !a.unsummoning())
                            .map(|a| &a.player),
                    )
                    .any(|a| a.runtime.network_identity == Some(target) && !a.runtime.hp.dead)
                {
                    Key::Character(target)
                } else if self
                    .monsters
                    .iter()
                    .any(|m| m.identity() == target && m.hp > 0 && m.active())
                {
                    Key::Monster(target)
                } else {
                    return Ok(false);
                };
                let m = &mut self.monsters[i];
                m.dragon.as_mut().unwrap().wing_command = None;
                m.assign_ai_target(Some(key), now, false);
                m.change_native_ai_mode(2, now)?;
            }
            (15, []) if self.monsters[i].info.monster_index == 50 => {
                let m = &mut self.monsters[i];
                if !matches!(m.state, State::Moving | State::Waiting) {
                    return Ok(false);
                }
                m.changed_motion = Some(m.data.dragon.as_ref().unwrap().layers[&0].clone());
                m.animation = CreateAnimation(m.attack_body().clip.clone(), now)?;
                ProcAnimation(&mut m.animation, now)?;
                m.dragon.as_mut().unwrap().biting = true;
                m.consumed = false;
                m.installed_attack = m.data.attack_slot(1);
                m.native.sounds.push("FLYDRAGON_BITE");
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

impl Battle {
    /// 623830 的活动目标包括角色、APC 和敌对召唤物。只有各自的控制席写回位置。
    fn move_cage_target(
        &mut self,
        player: &mut PlayerCharacter,
        map: &CNRDMap,
        id: [u16; 2],
        pos: [i32; 3],
    ) {
        if player.runtime.network_identity == Some(id) {
            if !player.runtime.hp.dead && IsMyControlObject(&player.runtime) {
                player.runtime.teleport(map, pos);
            }
        } else if let Some(a) = self.apcs.iter_mut().find(|a| a.identity() == id) {
            if !a.player.runtime.hp.dead && IsMyControlObject(&a.player.runtime) {
                a.player.runtime.teleport(map, pos);
            }
        } else if let Some(m) = self.monsters.iter_mut().find(|m| {
            m.identity() == id
                && m.master() == Some(self.roster.local)
                && m.hp > 0
                && !m.acknowledged
        }) {
            m.set_attack_position(pos);
        }
    }

    /// 623647 注销后目标仍需恢复，即使物件世界已在本帧移除了对象。
    pub(super) fn resolve_cages(
        &mut self,
        player: &mut PlayerCharacter,
        others: &[&PlayerCharacter],
        map: &CNRDMap,
        now: i32,
    ) -> Result<()> {
        let mut pending = Vec::new();
        let mut previous = std::mem::take(&mut self.cage_origins);
        for i in 0..self.monsters.len() {
            if !lakius(self.monsters[i].info.monster_index) {
                continue;
            }
            let (before, rest) = self.monsters.split_at_mut(i);
            let (m, after) = rest.split_first_mut().unwrap();
            for o in &mut m.objects.instances {
                if o.definition.index != 267 || o.dead {
                    continue;
                }
                o.advance_cage_back(now)?;
                let Some(id) = o.cage_target() else {
                    if GetZPos(o) == 0 && o.isMyControlObject() {
                        o.destroy()?;
                    }
                    continue;
                };
                let current = std::iter::once(&*player)
                    .chain(others.iter().copied())
                    .chain(
                        self.apcs
                            .iter()
                            .filter(|a| !a.acknowledged && !a.unsummoning())
                            .map(|a| &a.player),
                    )
                    .find(|p| p.runtime.network_identity == Some(id) && !p.runtime.hp.dead)
                    .map(|p| p.runtime.position())
                    .or_else(|| {
                        before
                            .iter()
                            .chain(after.iter())
                            .find(|m| m.identity() == id && m.hp > 0 && !m.acknowledged)
                            .map(Monster::position)
                    });
                let Some(current) = current else {
                    if o.isMyControlObject() {
                        o.destroy()?;
                    }
                    continue;
                };
                let Some(object) = o.peer_id else { continue };
                let old = previous
                    .iter()
                    .position(|entry| entry.object == object && entry.target == id);
                if let Some(pos) = o.cage_position(current, old.is_none())
                    && pos != current
                {
                    pending.push((id, pos));
                }
                let saved = old
                    .map(|n| previous.swap_remove(n))
                    .unwrap_or_else(|| CageOrigin {
                        object,
                        target: id,
                        position: o.cage_origin().unwrap(),
                    });
                self.cage_origins.push(saved);
            }
        }
        for CageOrigin {
            target,
            position: [x, y, _],
            ..
        } in previous
        {
            self.move_cage_target(player, map, target, [x, y, 0]);
        }
        for (id, pos) in pending {
            self.move_cage_target(player, map, id, pos);
        }
        Ok(())
    }
}
