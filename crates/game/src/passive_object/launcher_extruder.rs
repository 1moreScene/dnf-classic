//! 600230 → D7D114。CNExtruder 的出生、蓄力、牵引、发射与爆炸共用一个身份。
use crate::global::animation::SetAnimationCurrentTimeByFrame;
use crate::global::attack::SetCurrentAttackPower;
use crate::global::skill::GetSkill;
use super::*;
use crate::{
    character::{
        grab::Suspension,
        pull::{PullActor, PullField},
    },
    particle_scene::{GraphicSource, MotionEmitter},
    random::interpolate_range,
};
use dnf_protocol::peer::{ObjectMessage, SkillEffectPacket};
use crate::character::grab::{HoldFoot,MovingHold};
use factory::Class;
use std::collections::BTreeMap;

pub(super) struct Definition {
    clips: Arc<[AttachedClip]>,
    attack: AttackInfo,
    motion: ParticleDocument,
    velocity: i32,
    plume: Arc<GraphicSource>,
    start: [EffectClip; 2],
    stone: [EffectClip; 2],
}
impl Definition {
    /// 666245、666400、666EB5 分别读取 SD 的爆炸速度、弹道和随球发射的石粒。
    pub(super) fn load(a: &Archive, owner: &str, d: &PassiveObjectDocument) -> Result<Arc<Self>> {
        let attack = relative(owner, d.attacks.first().context("missing ExtruderExp ATK")?)?;
        let sd = dnf_pvf::sd::Document::parse(&a.read("data/skill/gunner.sd")?)?;
        macro_rules! ani {
            ($p:literal) => {
                EffectClip::load(
                    a,
                    concat!(
                        "passiveobject/character/gunner/animation/extruder/",
                        $p,
                        ".ani"
                    ),
                )?
            };
        }
        Ok(Arc::new(Self {
            clips: super::launcher_laser::motions(a, owner, d, 19)?,
            attack: ResourceCheck::default()
                .attack(a, &attack)?
                .context("missing ExtruderExp")?,
            motion: ParticleDocument::parse_for_playback(
                &a.read(&relative(owner, "Particle/Extruder.ptl")?)?,
            )?,
            velocity: sd.int("etd exp velocity")?,
            plume: crate::global::particle::CreateParticleCreater(a, &relative(owner, "Particle/ExtruderStone.ptl")?)?,
            start: [ani!("startcharge"), ani!("startfullcharge")],
            stone: [ani!("stone1"), ani!("stone2")],
        }))
    }
}

pub(super) struct State {
    size: [f32; 2],
    field: PullField,
    targets: BTreeMap<Identity, MovingHold>,
    started: i32,
    quality: usize,
    local_owner: bool,
    launched: bool,
    full: bool,
    life: i32,
    next_x: i32,
    ready: bool,
    damage: i32,
    scale: [f32; 2],
    aim: f32,
    pending: Vec<(u8, Vec<i32>)>,
}

impl State {
    /// 665FB0 逐 WORD 读取尺寸和范围。这里记录的是半径而非 SKL 的直径。
    pub(super) fn read(r: &mut dnf_protocol::Reader<'_>) -> Result<Box<Self>> {
        let size = [r.u16()?, r.u16()?].map(|v| f32::from(v) * 0.01);
        let [radius, height, vx, vy] = [r.u16()?, r.u16()?, r.u16()?, r.u16()?].map(i32::from);
        Ok(Box::new(Self {
            size,
            field: crate::global::motion::AttractToMe(radius, [vx, vy], height),
            targets: BTreeMap::new(),
            started: 0,
            quality: 0,
            local_owner: false,
            launched: false,
            full: false,
            life: 0,
            next_x: 0,
            ready: false,
            damage: 0,
            scale: [1.; 2],
            aim: 0.,
            pending: Vec::new(),
        }))
    }

    /// 667640…6678CE 的缩放只改变可见尺寸，球和爆炸的判交框另由 ADDAC0 改一次。
    fn size(&self, phase: u8, t: i32, limit: i32) -> f32 {
        let turn = (t / 50) as usize;
        match phase {
            PassiveObject::EXTRUDER_CHARGE if t < 50 => interpolate_range(0.3, self.size[0], t, 50) as f32,
            PassiveObject::EXTRUDER_CHARGE if t < limit => {
                interpolate_range(self.size[0], self.size[1], t, limit) as f32
                    * [1., 1.05, 0.95, 1.05][turn % 4]
            }
            PassiveObject::EXTRUDER_CHARGE if t - limit <= 100 => 1.2,
            PassiveObject::EXTRUDER_CHARGE => self.size[1] * [0.9, 1.][((t - limit) / 50) as usize % 2],
            PassiveObject::EXTRUDER_FLY => self.scale[0] * [1., 0.9][turn % 2],
            _ => {
                interpolate_range(self.scale[0], self.scale[0] * 0.3, t, 330) as f32
                    * [1., 0.9, 1.1, 0.9][(t/40) as usize % 4]
            }
        }
    }
}

impl PassiveObject {
    /// 600230 发射后保持同一球体和牵引目标列表，爆炸后才释放。
    const EXTRUDER_CHARGE: u8 = crate::passive_object::state::FIRST_CUSTOM;
    pub(crate) const EXTRUDER_FLY: u8 = 3;
    const EXTRUDER_EXPLODE: u8 = 4;


    /// 666DCA…666E7D 在实例安装后覆写 ANI 的所有帧和当前缓存。
    fn extruder_layer(&mut self, d: &Definition, i: usize, order: i32, now: i32) -> Result<()> {
        self.launcher_layer(&d.clips[i], order, 0, now)?;
        let clock = &mut self.attached.last_mut().unwrap().clock;
        match i {
            1 => clock.set_flip_type(5),
            2 | 3 => clock.set_flip_type(4),
            12 | 13 => clock.set_flip_type(3),
            17 | 18 => clock.set_flip_type(1),
            6..=9 => {
                SetAnimationCurrentTimeByFrame(clock, (self.random.next_value() % 8) as i32, now)?;
            }
            _ => {}
        }
        Ok(())
    }
    /// 666609 的充能段没有攻击资格。启动循环声随 666191 解除。
    pub(crate) fn start_extruder(
        &mut self,
        now: i32,
        quality: usize,
        local_owner: bool,
    ) -> Result<()> {
        let Class::CNExtruder(d) = &self.definition.class else {
            anyhow::bail!("not CNExtruder")
        };
        let d = d.clone();
        ensure!(self.level > 0 && quality <= 2, "invalid Extruder creation");
        let s = self
            .additional
            .extruder
            .as_mut()
            .context("missing Extruder parameters")?;
        s.started = now;
        s.quality = quality;
        s.local_owner = local_owner;
        self.attack_enabled = false;
        self.vanish_on_collision = false;
        self.received_state = Some(PassiveObject::EXTRUDER_CHARGE);
        self.launcher_motion(&d.clips[0], now)?;
        self.animation.as_mut().unwrap().set_flip_type(5);
        for i in 1..=4 {
            self.extruder_layer(&d, i, i as i32, now)?;
        }
        if quality > 0 {
            for i in 6..=9 {
                self.extruder_layer(&d, i, 5, now)?;
            }
        }
        if quality == 2 {
            self.extruder_layer(&d, 5, 6, now)?;
        }
        self.play_motion_sound(10000, "EXTRUDER_BLACK_LOOP");
        Ok(())
    }

    /// 6664C4 和 667047 都可能先观察到满蓄，同一球只启用一次牵引。
    fn full_extruder(&mut self, d: &Definition, now: i32) -> Result<()> {
        let s = self.additional.extruder.as_mut().unwrap();
        if s.full {
            return Ok(());
        }
        s.full = true;
        AttachedAnimation::removeLayerAnimation(&mut self.attached, 5);
        if s.quality == 2 {
            self.extruder_layer(d, 10, 7, now)?;
            self.extruder_layer(d, 11, 8, now)?;
        }
        Ok(())
    }

    /// 7124F3…7126DB 的发射带七个值和可选的第八项命中修正。666100 按前一阶段切换。
    /// 非压缩量子炮和通用受击状态一交回公共分派。其余状态越段或重发时不改变物件。
    pub(crate) fn accepts_extruder_state(&self, state: u8, args: &[i32]) -> Option<bool> {
        if state == crate::passive_object::state::DAMAGE || self.additional.extruder.is_none() {
            return None;
        }
        Some(!self.dead && match (self.received_state, state, args) {
            (Some(PassiveObject::EXTRUDER_CHARGE), PassiveObject::EXTRUDER_FLY, &[size, exp, life, damage, speed, _, full, ref tail @ ..]) => {
                size > 0 && exp > 0 && life > 0 && damage >= 0 && speed >= 0
                    && (0..=1).contains(&full) && tail.len() <= 1
            }
            (Some(PassiveObject::EXTRUDER_FLY), PassiveObject::EXTRUDER_EXPLODE, []) => true,
            _ => false,
        })
    }

    /// 666100 复用原 PTL 运动块，阶段四从当前位置重置横向速度和变化时间。
    pub(crate) fn extruder_state(&mut self, state: u8, args: &[i32], now: i32) -> Result<()> {
        let Class::CNExtruder(d) = &self.definition.class else {
            anyhow::bail!("not CNExtruder")
        };
        let d = d.clone();
        ensure!(self.accepts_extruder_state(state, args) == Some(true), "invalid CNExtruder transition");
        let pos = self.position();
        // 66623C…6662AB 只更新速度和变化方式，沿用发射时 +4C 的方向角。
        let mut doc = self.particle.as_deref().unwrap_or(&d.motion).clone();
        let right = self.motion.right;
        let s = self
            .additional
            .extruder
            .as_mut()
            .context("missing CNExtruder")?;
        match (self.received_state, state, args) {
            (Some(PassiveObject::EXTRUDER_CHARGE), PassiveObject::EXTRUDER_FLY, &[size, exp, life, damage, speed, angle, full, ref tail @ ..]) =>
            {
                s.started = now;
                s.life = life;
                s.next_x = pos[0];
                s.damage = damage;
                s.scale = [size, exp].map(|v| v as f32 * 0.01);
                if let Some(v) = tail.first() {
                    s.aim = *v as f32 * 0.1;
                }
                doc.axes[0].first[0] = speed;
                doc.rotation[0] = angle;
                self.attack_enabled = true;
                self.history.reset_for_attack();
                self.stop_motion_sound();
                self.attached
                    .retain(|l| l.layer < 5 || l.layer > 6 && full == 1);
                Arc::make_mut(&mut self.animation.as_mut().unwrap().clip)
                    .scale_boxes(size as f32 * 0.01);
                if full == 1 {
                    self.full_extruder(&d, now)?;
                    crate::global::particle::AddParticleObject(MotionEmitter::new(
                        &d.plume,
                        stone_point(pos, right),
                        1.,
                        now,
                    ), &mut self.motion_emitters);
                } else {
                    self.additional.extruder.as_mut().unwrap().full = false;
                }
            }
            (Some(PassiveObject::EXTRUDER_FLY), PassiveObject::EXTRUDER_EXPLODE, []) => {
                s.started = now;
                self.attack_enabled = false;
                self.motion_emitters.clear();
                let mut attack = d.attack.clone();
                SetCurrentAttackPower(&mut attack, s.damage as f32);
                attack.stuck += s.aim;
                self.attack = Some(attack);
                self.history.reset_for_attack();
                doc.axes[0].first = [d.velocity, 0];
                doc.changing_term = 330;
                doc.changing_type = "[keep last value]".into();
                self.extruder_layer(&d, 12, 7, now)?;
                self.extruder_layer(&d, 13, 8, now)?;
            }
            _ => anyhow::bail!("invalid CNExtruder transition"),
        }
        self.received_state = Some(state);
        let block = moving::movement(&doc, pos, right)?;
        self.motion = moving::initial_motion(&block, now);
        self.particle = Some(Arc::new(doc));
        if !self.remote {
            if let Some([network_id, object_id]) = self.network_identity() {
                self.messages.push(ObjectMessage::State(SetStatePacket {
                    network_id, object_id, state, arguments: args.to_vec(),
                }).message()?);
            } else if self.stationary_creation.is_some() {
                self.additional.extruder.as_mut().unwrap().pending.push((state,args.to_vec()));
            }
        }
        Ok(())
    }

    /// 72475B 的提前松手与创建可在同一帧。等 15 绑定最终身份，再提交已排队的物件 05。
    pub(crate) fn publish_extruder(&mut self, out: &mut Vec<dnf_protocol::nudp::PeerMessage>)->Result<()> {
        if let (Some(s),Some([network_id,object_id]))=(&mut self.additional.extruder,self.peer_id) {
            for (state,arguments) in s.pending.drain(..) {
                out.push(ObjectMessage::State(SetStatePacket{network_id,object_id,state,arguments}).message()?);
            }
        }
        Ok(())
    }

    /// 665F00 与 6674DA 由同一控制席在碰墙或飞行到期时发布状态四。
    pub(super) fn stop_extruder(&mut self, now: i32) -> Result<()> {
        if self.received_state == Some(PassiveObject::EXTRUDER_FLY) && self.native_controls() {
            self.extruder_state(PassiveObject::EXTRUDER_EXPLODE, &[], now)?;
        }
        Ok(())
    }

    /// 66798A 用 ETC14 替换球，ETC15…18 只挂显示。已抓取目标交给指定命中链。
    fn explode_extruder(&mut self, d: &Definition, now: i32, source: Option<&crate::skill::SkillSource<'_>>) -> Result<()> {
        let s = self.additional.extruder.as_mut().unwrap();
        s.ready = true;
        let (quality, scale, local_owner) = (s.quality, s.scale[1], s.local_owner);
        self.launcher_motion(&d.clips[14], now)?;
        Arc::make_mut(&mut self.animation.as_mut().unwrap().clip).scale_boxes(scale);
        self.additional.scale = Some(scale);
        for (i, order) in [(15, -1), (16, 1), (17, 2), (18, 3)] {
            if quality > 0 || i == 15 {
                self.extruder_layer(d, i, order, now)?;
                self.attached.last_mut().unwrap().scale = scale;
            }
        }
        self.attack_enabled = true;
        // 667A7C…667ABE 爆炸瞬间向根角色重新查询 71 的震屏数据。
        if !local_owner {
            return Ok(());
        }
        self.flash_check_view = false;
        self.pending_flash = Some(crate::character::action_effects::FlashScreen {
            origin: self.position(), start: now, spans: [0, 0, 100],
            rgba: [255, 255, 255, 70], effect: 2, layer: dnf_pvf::town::Layer::Cover,
        });
        if let Some(shake) = source
            .and_then(|src| GetSkill(src.skills, crate::jobs::gunner::EXTRUDER))
            .and_then(|s| s.shake_screen(-1))
        {
            self.outputs.push((
                self.id,
                self.position(),
                self.motion.right,
                Command::Shake(shake),
            ));
        }
        Ok(())
    }

    /// 666F00 先按状态计时，再更新被牵引者、碎石、主体及附层。满蓄的图形不创建命中对象。
    pub(super) fn advance_extruder(
        &mut self,
        now: i32,
        finished: bool,
        effects: &mut Vec<WorldAnimation>,
        map:Option<&crate::world::CNRDMap>,
        source: Option<&crate::skill::SkillSource<'_>>,
    ) -> Result<()> {
        let Class::CNExtruder(d) = &self.definition.class else {
            return Ok(());
        };
        let d = d.clone();
        let pos = self.position();
        let right = self.motion.right;
        let s = self.additional.extruder.as_mut().unwrap();
        let t = now.wrapping_sub(s.started).max(0);
        let phase = self.received_state.context("missing CNExtruder state")?;
        if s.ready {
            if finished && self.native_controls() {
                self.destroy()?;
            }
            return Ok(());
        }
        let scale = s.size(phase, t, self.level);
        self.animation.as_mut().unwrap().setImageRate([scale; 2]);
        for layer in self.attached.iter_mut().filter(|v| v.layer <= 4) {
            layer.clock.setImageRate([scale; 2]);
        }
        s.targets.retain(|id, _| {
            self.scene
                .iter()
                .any(|c| c.network == Some(*id) && c.alive && c.hp != Some(0))
        });
        match phase {
            PassiveObject::EXTRUDER_CHARGE => {
                let full = t >= self.level && !s.full;
                if s.quality > 0 && (!s.launched || full) {
                    let mut a = d.start[usize::from(full)].CreateDrawOnlyObject(now, pos, right)?;
                    a.animation.set_flip_type(3);
                    effects.push(a);
                }
                s.launched = true;
                if full {
                    self.full_extruder(&d, now)?;
                }
            }
            PassiveObject::EXTRUDER_FLY => {
                let mut blocked=false;
                for (id,hold) in &mut s.targets {
                    if self.native_targets.iter().find(|target|target.candidate.network==Some(*id)).is_none_or(|target|target.state == crate::character::state::CharacterState::Down.native_code()){
                        blocked|=hold.advance(map,pos);
                    }
                }
                if s.full {
                    let mut at = stone_point(pos, right);
                    for emitter in &mut self.motion_emitters {
                        crate::global::particle::SetCNRDObjectParticlePos(emitter, at);
                    }
                    if s.quality > 0
                        && if right {
                            pos[0] >= s.next_x
                        } else {
                            pos[0] <= s.next_x
                        }
                    {
                        at[0] += (self.random.next_value() % 6) as i32 - 3;
                        at[1] = pos[1] + (self.random.next_value() % 30) as i32 - 15;
                        at[2] = 0;
                        effects.push(
                            d.stone[(self.random.next_value() % 2) as usize]
                                .CreateDrawOnlyObject(now, at, right)?,
                        );
                        s.next_x += [120, 80, 40][s.quality] * if right { 1 } else { -1 };
                    }
                }
                if blocked || t >= s.life {
                    self.stop_extruder(now)?;
                }
            }
            PassiveObject::EXTRUDER_EXPLODE if t >= 480 => self.explode_extruder(&d, now, source)?,
            _ => {}
        }
        Ok(())
    }

    /// 666A30…666A77 对已在抓取表的受体不再施加区域牵引。
    pub(crate) fn extruder_pull(&self) -> bool {
        matches!(self.received_state, Some(PassiveObject::EXTRUDER_CHARGE | PassiveObject::EXTRUDER_FLY))
            && self.additional.extruder.as_ref().is_some_and(|s| s.full)
    }
    /// 666D8E 以物件坐标替代角色坐标，其余阵营、扫描和余数沿用牵引公共实现。
    pub(crate) fn collect_extruder_pulls(
        &mut self,
        now: i32,
        actors: &[PullActor],
        out: &mut Vec<(Identity, [i32; 2])>,
    ) {
        let Some(Key::Character(owner)) = self.master else {
            return;
        };
        let Some(mut center) = actors
            .iter()
            .find(|a| a.point.identity == owner)
            .map(|a| a.point)
        else {
            return;
        };
        center.position = self.position();
        let s = self.additional.extruder.as_mut().unwrap();
        let begin = out.len();
        s.field.advance(now, center, actors, out);
        for i in (begin..out.len()).rev() {
            if s.targets.contains_key(&out[i].0) {
                out.remove(i);
            }
        }
    }

    /// 666C00 仅允许飞行段控制端的非 STUCK 首次命中。
    pub(crate) fn collecting_extruder(&self, id: Identity, stuck: bool) -> bool {
        !stuck
            && !self.remote
            && !self.dead
            && self.received_state == Some(PassiveObject::EXTRUDER_FLY)
            && self
                .additional
                .extruder
                .as_ref()
                .is_some_and(|s| !s.targets.contains_key(&id))
    }
    /// 667560 同一目标仅登记一次，原点供释放和位置约束共用。
    fn add_extruder_target(&mut self, id: Identity) -> bool {
        if self.dead || self.received_state != Some(PassiveObject::EXTRUDER_FLY) {
            return false;
        }
        let Some(c) = self
            .scene
            .iter()
            .find(|c| c.network == Some(id) && c.alive && c.hp != Some(0))
        else {
            return false;
        };
        if !self
            .hold_targets
            .iter()
            .any(|h| h.key == c.key && h.hittable)
        {
            return false;
        }
        if let Some(Key::Character(owner)) = self.master
            && self.scene.iter().any(|a| {
                a.network == Some(owner) && !a.confused && a.team.is_some() && a.team == c.team
            })
        {
            return false;
        }
        let source=self.position();
        let Some(s) = self.additional.extruder.as_mut() else {
            return false;
        };
        if s.targets.contains_key(&id) {
            return false;
        }
        s.targets.insert(id,MovingHold::new(c.position,source));
        true
    }
    /// 666C00 与 667C20 在球体自己的 1A 通知中用此编号传递牵引目标。
    pub(crate) const EXTRUDER_TARGET: u8 = 0;
    /// X-1压缩量子炮的球体发送目标通知时，两个身份字段占用的附加区字节数。
    pub(crate) const EXTRUDER_TARGET_SIZE: usize = size_of::<[u16; 2]>();

    /// 666C00 以球体作为 1A 的来源，目标两个 WORD 按原顺序写入。
    pub(crate) fn extruder_hit(&mut self, id: Identity) {
        if self.collecting_extruder(id, false)
            && self.add_extruder_target(id)
            && let Some(identity) = self.network_identity()
        {
            let [a, b] = id[0].to_le_bytes();
            let [c, d] = id[1].to_le_bytes();
            self.messages.push(
                SkillEffectPacket {
                    identity,
                    skill: Self::EXTRUDER_TARGET,
                    data: [a, b, c, d],
                }
                .message(),
            );
        }
    }
    /// 667C20 不允许接收端凭命中包另添目标。
    pub fn receive_extruder_target(&mut self, p: SkillEffectPacket<{ Self::EXTRUDER_TARGET_SIZE }>) -> bool {
        let [a, b, c, d] = p.data;
        self.remote
            && self.network_identity() == Some(p.identity)
            && p.skill == Self::EXTRUDER_TARGET
            && self.add_extruder_target([u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])])
    }
    /// 666CCF、666D1C 由爆炸命中或受体注销移除原抓取身份。
    pub(crate) fn release_extruder(&mut self,id:Identity){
        if self.received_state==Some(PassiveObject::EXTRUDER_EXPLODE) && let Some(s)=&mut self.additional.extruder {
            s.targets.remove(&id);
        }
    }
    /// 5D4820…5D49CA 只改横纵平面，进入阶段四停止跟随，666CCF 才移除抓取。
    pub(crate) fn extruder_hold(&self,id:Identity)->Option<Suspension> {
        if self.dead{return None;}
        let Class::CNExtruder(src)=&self.definition.class else{return None};
        let hold = self.additional.extruder.as_ref()?.targets.get(&id)?;
        Some(Suspension {
            origin:hold.origin,
            position:hold.position,
            facing: if self.motion.right {
                MovementDirection::Left
            } else {
                MovementDirection::Right
            },
            impulse: Some([src.attack.push_aside,src.attack.lift_up]),
            shakeable: false,
            protect_target: false,
            attached_at: None,
        })
    }
    /// 667AC6 遍历仍在球内的受体，空表或准备爆炸时不扫描场景。
    pub(super) fn extruder_due(&self) -> bool {
        self.attack_enabled && !self.dead && self.additional.extruder.as_ref()
            .is_some_and(|s| s.ready && !s.targets.is_empty())
    }

    /// 667AE5…667BDA 由受体控制端按原有身份核销一次指定命中。
    pub fn extruder_direct(&self, id: Identity) -> bool {
        !self.dead
            && self
                .additional
                .extruder
                .as_ref()
                .is_some_and(|s| s.ready && s.targets.contains_key(&id))
    }
}

impl ObjectWorld {
    /// 只为已抓到人的运动物件登记脚点，避免空场景每帧复制占地。
    pub(crate) fn needs_hold_feet(&self)->bool{
        self.instances.iter().any(|o|o.needs_spear_feet()||!o.dead&&o.received_state==Some(PassiveObject::EXTRUDER_FLY)&&o.additional.extruder.as_ref().is_some_and(|s|!s.targets.is_empty()))
    }
    /// 每帧读取一次角色、怪物和 APC 共同的场景库存。
    pub(crate) fn bind_hold_feet(&mut self,feet:&[HoldFoot]){
        if feet.is_empty(){return;}
        for o in &mut self.instances {
            o.bind_spear_feet(feet);
            if let Some(s)=o.additional.extruder.as_mut(){
                for (id,hold) in &mut s.targets {
                    if let Some((_,foot,height))=feet.iter().find(|f|f.0==*id){hold.bind(*foot,*height);}
                }
            }
        }
    }
}

/// 667441…66748C 沿发射反方向偏移，PTL 原点在地面之上。
fn stone_point([x, y, _]: [i32; 3], right: bool) -> [i32; 3] {
    [x + if right { -40 } else { 40 }, y + 10, 30]
}
