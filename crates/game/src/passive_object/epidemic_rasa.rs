//! 63E8B0、63F2D0、63F830、63FAF0。预警结束后由 CNEpidemicRasa 管理命中、附身和到期。
use crate::global::animation::IsEnd;
use crate::global::skill::{GetIntData, GetSkill};
use super::*;
use crate::attack::AttackActiveStatus;
use crate::combat::target_kind::TargetKind;
use crate::random::room_random;
use crate::skill::SkillSource;
use dnf_protocol::peer::ObjectMessage;
use dnf_pvf::equipment::ChangeStatus;

pub(super) struct Motions {
    pub(super) marker: Arc<ObjectDefinition>,
    pub(super) warning: AttachedClip,
    clips: Vec<AttachedClip>,
}

impl Motions {
    /// 6CBF00 的预警动作一和 20042 的七个额外动作在角色载入时一起读取。
    pub(super) fn load(a: &Archive, owner: &str, names: &[String]) -> Result<Box<Self>> {
        ensure!(names.len() == 7, "invalid CNEpidemicRasa motions");
        let marker = Arc::new(ObjectDefinition::load(a, warning::MAGIC_TARGET_WARNING)?);
        let name = marker
            .document
            .motions
            .get(1)
            .context("missing Rasa warning")?;
        let warning = AttachedClip::load(a, &marker.owner, name, 0, 0)?;
        let clips = names
            .iter()
            .map(|n| AttachedClip::load(a, owner, n, 0, 1))
            .collect::<Result<_>>()?;
        Ok(Box::new(Self {
            marker,
            warning,
            clips,
        }))
    }
}

#[derive(Clone)]
pub(crate) struct Parameters {
    pub(crate) data: [u8; 12],
    pub(crate) seed: u32,
}

const DRAW: u32 = 0x14a6c9a;

/// 预警、附身和两次异常通知之间更换装备并改变有效等级，确认每个读取时点独立。
#[test]
fn epidemic_rasa_live_skill() -> Result<()> {
    use crate::skill::{SkillDataSource, SkillModification};
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut actor = crate::jobs::player::PlayerCharacter::load_job(&pvf, 0, [0.; 3], 0, 0, 60, 2)?;
    actor.install_skills(&pvf, &[[75,1]])?;
    let skill = &actor.runtime.skills.skills[&75];
    let mut data = [0;12];
    let lifetime = crate::global::skill::GetLevelData(skill, 1, 1, None);
    let interval = crate::global::skill::GetLevelData(skill, 5, 1, None);
    data[..2].copy_from_slice(&(lifetime as u16).to_le_bytes());
    data[2..4].copy_from_slice(&(interval as u16).to_le_bytes());
    let id = actor.objects.create(Arc::new(ObjectDefinition::load(&pvf, 20042)?), [0.;3], true, 0)?;
    actor.objects.start_rasa(id, Box::new(Parameters { data, seed:0 }), 0)?;
    let equip = |index, amount| SkillModification {
        job:0, mode:14, source:SkillDataSource::LevelInfo, skill:75, index, operation:0, amount,
    };
    let modifier = &mut actor.skill_environment.modifier;
    let skills = &mut actor.runtime.skills;
    skills.skills.get_mut(&75).unwrap().level = 2;
    modifier.slots[0].equipment = vec![equip(3, 97), equip(19, 123), equip(5, 99)];
    let child = &mut actor.objects.instances[0];
    let r = child.rasa.as_deref().unwrap();
    assert_eq!((r.expires, r.interval), (lifetime, interval));
    let recipient = [0x111, 2];
    child.bind_rasa(recipient, TargetKind::Normal, [1.;2], 90, 1000, &mut SkillSource { skills, modifier })?;
    let skill = &skills.skills[&75];
    let duration = crate::global::skill::GetLevelData(skill, 19, 2, None) + 123;
    let defense = -(crate::global::skill::GetLevelData(skill, 3, 2, None) + 97) as f32;
    let r = child.rasa.as_deref().unwrap();
    assert_eq!(r.expires, 1000 + duration);
    assert_eq!(r.bound.as_ref().unwrap().effects[1].value, defense);
    child.rasa_state(&[], 1100, None)?;
    for (now, rank, delta) in [(1200, 3, 51), (1300, 1, 20)] {
        skills.skills.get_mut(&75).unwrap().level = rank;
        modifier.slots[0].equipment = vec![equip(9,delta)];
        child.rasa_state(&[2], now, Some(&mut SkillSource { skills, modifier }))?;
        let status = &child.attack.as_ref().unwrap().active_status[0];
        let skill = &skills.skills[&75];
        assert_eq!(status.level, crate::global::skill::GetLevelData(skill, 7,rank,None));
        assert_eq!(status.parameters, [crate::global::skill::GetLevelData(skill, 9,rank,None)+delta]);
        let r = child.rasa.as_deref().unwrap();
        assert_eq!(r.bound.as_ref().unwrap().effects[1].value, defense);
        assert_eq!(r.interval, interval);
    }
    let mut fields = crate::character::equipment_effects::AuraChanges::default();
    fields.character(recipient, &actor.runtime);
    actor.objects.collect_rasa(&mut Vec::new(), &mut fields);
    let rows = fields.status_changes(Some(recipient), 1300).collect::<Vec<_>>();
    assert_eq!(rows.iter().map(|(change, _)| change.kind).collect::<Vec<_>>(), [10, 5, 34]);
    assert_eq!(rows[1].0.value, defense);
    assert!(rows.iter().all(|(_, ms)| *ms == duration - 300));
    assert_eq!(fields.status_changes(Some(recipient), 1000 + duration).count(), 0);
    assert_eq!(fields.status_changes(Some([0x111, 1]), 1300).count(), 0);
    Ok(())
}

/// 检查实物 SKL 三组列号和等级倍率顺序，避免仅覆盖当前房间种子命中的一个分支。
#[test]
fn epidemic_rasa_status_columns() -> Result<()> {
    let pvf = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let mut player = crate::jobs::player::PlayerCharacter::load_job(&pvf, 0, [0.; 3], 0, 0, 60, 2)?;
    player.install_skills(&pvf, &[[75, 1]])?;
    let mut params = SkillSource {
        skills: &player.runtime.skills,
        modifier: &mut player.skill_environment.modifier,
    };
    for (status, extra) in [(2, vec![350]), (5, vec![80, 3]), (11, vec![350])] {
        let a = params.status(status)?;
        assert_eq!(
            (a.status, a.probability, a.level, a.duration, a.parameters),
            (status, 100., 36, 10000, extra)
        );
    }
    assert!(params.status(18).is_err());
    for (kind, effect) in [
        (TargetKind::Normal, -3000.),
        (TargetKind::Champion, -2400.),
        (TargetKind::Hell, -1500.),
        (TargetKind::Special, -1800.),
        (TargetKind::Boss, -1500.),
    ] {
        assert_eq!(params.changes(kind, [1.; 2])[1].value, effect);
    }
    assert_eq!(
        params
            .changes(TargetKind::Normal, [1., 7.])
            .map(|c| c.value),
        [-40., -428., -25.]
    );
    Ok(())
}

impl Parameters {
    /// 63F176 每次从同一个房间种子编号取方向。
    pub(crate) fn right(&self) -> bool {
        room_random(self.seed, DRAW, 2) != 0
    }
}

impl SkillSource<'_> {
    /// 63E9F0 对特殊怪物、领主等分别取对应比例，其余目标直接取原值。
    fn changes(&mut self, kind: TargetKind, [source, target]: [f32; 2]) -> [ChangeStatus; 3] {
        // 63EA41、63EA75、63EAB3 和 63EAF5 的 562570 所有者参数为零。
        let rate_at = |column| {
            GetSkill(self.skills, 75)
                .map_or(0, |s| GetIntData(s, column, None))
        };
        let rate = match kind {
            TargetKind::Champion => rate_at(2),
            TargetKind::Special => rate_at(3),
            TargetKind::Hell => rate_at(4),
            TargetKind::Boss => rate_at(5),
            TargetKind::Normal | TargetKind::HumanArmor => 100,
        };
        std::array::from_fn(|i| {
            let mut n = self.level(75, i as i32 + 2).wrapping_mul(rate) / 100;
            if i == 1 {
                // 63FD4E..63FD6A 只对物理防御应用 44ABC0 返回的类别一倍率。
                let scaled = (f64::from(n) * f64::from(source)) as f32;
                n = crate::numeric::truncate_i32(f64::from(scaled) / f64::from(target));
            }
            crate::global::status::CreateChangeStatus([10, 5, 34][i], false, -n as f32)
        })
    }
    /// 63F3F6..63F751 的各组以概率、等级、持续时间开头。失明有两个附加参数。
    fn status(&mut self, status: i32) -> Result<AttackActiveStatus> {
        let (first, count) = match status {
            2 => (6, 1),
            5 => (10, 2),
            11 => (15, 1),
            _ => anyhow::bail!("invalid Rasa status"),
        };
        Ok(AttackActiveStatus {
            status,
            probability: self.level(75, first) as f32 * 0.1,
            level: self.level(75, first + 1),
            duration: self.level(75, first + 2),
            parameters: (0..count).map(|i| self.level(75, first + 3 + i)).collect(),
        })
    }
}

pub(super) struct Child {
    params: Box<Parameters>,
    expires: i32,
    next: i32,
    interval: i32,
    phase: u8,
    bound: Option<Binding>,
}

struct Binding {
    target: Identity,
    slot: usize,
    effects: [ChangeStatus; 3],
    offset: [i32; 2],
    goal: [i32; 2],
    step: i32,
}

impl ObjectWorld {
    /// 63E8B0 开始计时。预警等待时间不占用对象寿命。
    pub(super) fn start_rasa(&mut self, id: u32, params: Box<Parameters>, now: i32) -> Result<()> {
        let o = self
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing Rasa")?;
        let [a, b, c, d, ..] = params.data;
        let lifetime = i32::from(u16::from_le_bytes([a, b]));
        let interval = i32::from(u16::from_le_bytes([c, d]));
        ensure!(
            lifetime > 0 && interval > 0 && o.attack.is_some(),
            "invalid Rasa data"
        );
        let factory::Class::CNEpidemicRasa(src) = &o.definition.class else {
            anyhow::bail!("invalid Rasa class")
        };
        o.attached.push(src.clips[0].start(now, 0.)?);
        o.rasa = Some(Box::new(Child {
            params,
            expires: now.wrapping_add(lifetime),
            next: now.wrapping_add(interval),
            interval,
            phase: 0,
            bound: None,
        }));
        Ok(())
    }
    /// 63EF20、63FB20 统计房间内已经附在同一目标的对象，预警与尚未命中的罗刹不计数。
    pub(crate) fn rasa_occupancy(&self) -> std::collections::HashMap<Identity, [bool; 3]> {
        let mut slots = self
            .shared_triggers
            .as_ref()
            .and_then(|t| t.rasa.get())
            .map(|table| table.lock().unwrap().clone())
            .unwrap_or_default();
        for o in &self.instances {
            if !o.dead
                && let Some((target, n)) = o.rasa_binding()
            {
                slots.entry(target).or_default()[n] = true;
            }
        }
        slots
    }
    /// 双端测试按身份读取与选择器共用的一次扫描结果。
    #[cfg(test)]
    pub(crate) fn rasa_slots(&self, id: Identity) -> [bool; 3] {
        self.rasa_occupancy().get(&id).copied().unwrap_or_default()
    }
    /// 63FE33 附身后的三个变化跟随目标，不依赖阵的距离和存续时间。
    pub(crate) fn collect_rasa(
        &self,
        changes: &mut Vec<(Identity, ChangeStatus)>,
        fields: &mut crate::character::equipment_effects::AuraChanges,
    ) {
        for o in &self.instances {
            if !o.dead
                && let Some(r) = &o.rasa
                && let Some(b) = &r.bound
            {
                // 63FDDC 经 +58 取 this+4，63FDF4 再加 3Ch，先写期限再经 +50 挂接。
                for change in &b.effects {
                    fields.register(b.target, change, Some(r.expires));
                    changes.push((b.target, change.clone()));
                }
            }
        }
    }
}

impl PassiveObject {
    /// 6C11D0 的火球始终提交地面标记；63E83F..63E854 的罗刹仅在待机未附身时提交。
    pub fn shows_flying_monster_mark(&self) -> bool {
        !self.dead
            && (matches!(self.definition.class, factory::Class::CNCosmoFiendFireBall(_)) || self
                .rasa
                .as_ref()
                .is_some_and(|r| r.phase == 1 && r.bound.is_none()))
    }

    /// 63FB85、63FB8D 同时读出绑定目标和已占用的位置。
    pub(crate) fn rasa_binding(&self) -> Option<(Identity, usize)> {
        let b = self.rasa.as_ref()?.bound.as_ref()?;
        Some((b.target, b.slot))
    }
    /// 63F8A4、63FF07、63F339 使用相邻的主动作、附层动作替换上一组。
    fn rasa_motion(&mut self, n: usize, now: i32) -> Result<()> {
        let factory::Class::CNEpidemicRasa(src) = &self.definition.class else {
            anyhow::bail!("invalid Rasa motion")
        };
        let body = &src.clips[n];
        let layer = src.clips[n + 1].start(now, 0.)?;
        self.install_motion(body.path.clone(), Some(body.clip.clone()), now)?;
        self.attached.push(layer);
        Ok(())
    }
    /// 63FAF0 只在第一次成功命中活动对象时占位。后续异常直击不重启寿命。
    pub(crate) fn bind_rasa(
        &mut self,
        id: Identity,
        kind: TargetKind,
        scales: [f32; 2],
        height: i32,
        now: i32,
        source: &mut SkillSource<'_>,
    ) -> Result<()> {
        let Some(r) = self.rasa.as_mut().filter(|r| r.bound.is_none()) else {
            return Ok(());
        };
        let table = self.state.flags.room.rasa.get_or_init(Default::default);
        let slot = {
            let mut map = table.lock().unwrap();
            let slots = map.entry(id).or_default();
            if slots.iter().all(|&v| v) {
                return Ok(());
            }
            let mut draw = DRAW;
            let n = loop {
                let n = room_random(r.params.seed, draw, 3) as usize;
                if !slots[n] {
                    break n;
                }
                draw = draw.wrapping_add(1);
            };
            slots[n] = true;
            n
        };
        r.phase = 2;
        r.expires = now.wrapping_add(source.level(75, 19));
        self.motion.right = slot != 1;
        // 63FEAD 取 stay 第 0 帧，AD6285 用 ANI 的 X 加 IMG 裁剪起点和宽度。
        // Citris-60 s-01 第 12 帧的原始记录与独立核对见 epidemic-rasa.md。
        let reach = (-47 + 31 + 32) / 2;
        let dx = if self.motion.right { -reach } else { reach };
        r.bound = Some(Binding {
            target: id,
            slot,
            effects: source.changes(kind, scales),
            offset: [0; 2],
            goal: [dx, (height / 4) * slot as i32 - 48],
            step: now,
        });
        self.attack_enabled = false;
        self.rasa_motion(3, now)
    }
    /// 63F79F..63F7F7 按目标当前位置和高度构造接触，禁止使用附身动画的坐标向周围溅射。
    pub fn rasa_contact(
        &self,
        id: Identity,
        [x, y, z]: [i32; 3],
        height: i32,
    ) -> Option<crate::collision::CollisionBox> {
        if self.remote || self.dead || !self.attack_enabled || self.rasa_binding()?.0 != id {
            return None;
        }
        Some(crate::collision::CollisionBox::from_bounds([
            x,
            y,
            z + height / 2,
            0,
            0,
            0,
        ]))
    }
    /// 63F2D0 空向量进入附身循环，单项向量只改当前对象的 ATK 第一个异常槽。
    pub(crate) fn rasa_state(
        &mut self,
        args: &[i32],
        now: i32,
        source: Option<&mut SkillSource<'_>>,
    ) -> Result<()> {
        let r = self.rasa.as_mut().context("missing Rasa state")?;
        match args {
            [] if r.phase == 2 => {
                r.phase = 3;
                self.rasa_motion(5, now)?;
            }
            [status] if r.phase == 3 => {
                self.attack
                    .as_mut()
                    .context("missing Rasa ATK")?
                    .active_status[0] = source.context("missing Rasa caster")?.status(*status)?;
                self.history.reset_for_attack();
                self.attack_enabled = true;
            }
            _ => anyhow::bail!("invalid Rasa state"),
        }
        self.received_state = Some(2);
        Ok(())
    }
    /// 63F918、63F9C5 控制端先发布状态，命中时双方读到相同的 ATK。
    fn request_rasa_state(
        &mut self,
        args: &[i32],
        now: i32,
        source: Option<&mut SkillSource<'_>>,
    ) -> Result<()> {
        self.rasa_state(args, now, source)?;
        if let Some([network_id, object_id]) = self.peer_id {
            self.messages.push(
                ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state: 2,
                    arguments: args.to_vec(),
                })
                .message()?,
            );
        }
        Ok(())
    }
    /// 63F830..63FAD3，附身前依赖阵，附身后依赖受击者。仅控制端请求状态和周期攻击。
    pub(super) fn advance_rasa_child(
        &mut self,
        now: i32,
        alive: bool,
        field_alive: bool,
        source: Option<&mut SkillSource<'_>>,
    ) -> Result<()> {
        let Some(r) = self.rasa.as_mut() else {
            return Ok(());
        };
        if !alive || r.bound.is_none() && !field_alive || now.wrapping_sub(r.expires) >= 0 {
            return self.destroy();
        }
        let finished = self.animation.as_ref().is_some_and(|a| IsEnd(a));
        if let Some(b) = &mut r.bound {
            let Some(c) = self.scene.iter().find(|c| {
                c.alive && c.network == Some(b.target) && !matches!(c.kind, Kind::Passive(_))
            }) else {
                return self.destroy();
            };
            if r.phase == 3 && now.wrapping_sub(b.step) >= 0 {
                for (v, g) in b.offset.iter_mut().zip(b.goal) {
                    *v += (g - *v).signum();
                }
                b.step = now.wrapping_add(10);
            }
            let [x, y, z] = c.position;
            self.motion.position =
                [x + b.offset[0], y + b.slot as i32 + 1, z + b.offset[1]].map(|v| v as f32);
            if !self.remote {
                self.attack_enabled = false;
            }
        }
        match r.phase {
            0 if finished => {
                r.phase = 1;
                self.rasa_motion(1, now)?;
            }
            2 if !self.remote && finished => self.request_rasa_state(&[], now, source)?,
            3 if !self.remote && now.wrapping_sub(r.next) >= 0 => {
                r.next = r.next.wrapping_add(r.interval);
                let status = [2, 5, 11][room_random(r.params.seed, DRAW, 3) as usize];
                self.request_rasa_state(&[status], now, source)?;
            }
            _ => {}
        }
        Ok(())
    }
}
