//! 62D060、61E3A0、6D31D0 的地图派生对象。附件、创建和状态仍使用公共实例及原网络消息。
use crate::global::animation::{IsEnd, ProcAnimation, Rewind};
use crate::global::attack::SetCurrentAttackPower;
use crate::global::object::{GetXPos, GetZPos};
use super::*;

/// 610710 的明确派生分派，不以 OBJ 文件名或 HP 标签推断动态资格。
pub fn native_map_object(index: u32) -> bool {
    matches!(index, 342 | 344 | 814 | 866 | 881..=883 | 1027 | 1028 | 1032 | 1058..=1060 | 1062 | 1063)
}

pub(super) struct Definition {
    motions: Vec<AttachedClip>,
    marker: Option<EffectClip>,
    falling: Option<Arc<ParticleDocument>>,
    fume: Option<Arc<crate::particle_scene::GraphicSource>>,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) trigger: Option<Box<dropping_rock::Trigger>>,
    pub(super) clone: Option<dnf_protocol::peer::SummonPacket>,
    initialized: bool,
    since: i32,
    pub(super) map_width: i32,
    pub(super) contacted: bool,
    boss: Option<Identity>,
    pub(super) opened: bool,
    next: Option<i32>,
    children: usize,
    target: Option<[i32; 3]>,
}

impl Definition {
    /// 附件按原槽顺序保留，绊线目标标记来自 60D93C 的 UTF-16 路径。
    pub(super) fn load(
        pvf: &Archive,
        index: u32,
        owner: &str,
        doc: &PassiveObjectDocument,
    ) -> Result<Option<Box<Self>>> {
        if !native_map_object(index) {
            return Ok(None);
        }
        let mut motions = doc
            .motions
            .iter()
            .map(|name| AttachedClip::load(pvf, owner, name, 0, 0))
            .collect::<Result<Vec<_>>>()?;
        let marker = if index == 342 {
            Some(EffectClip::load(
                pvf,
                "monster/skeleton/animation_stoneskeleton/effect_damagerfloor.ani",
            )?)
        } else {
            None
        };
        let falling = if index == 344 {
            motions.push(AttachedClip::load(
                pvf,
                owner,
                "Animation/FallingStoneGlow.ani",
                0,
                100,
            )?);
            Some(load_motion(
                pvf,
                &relative(owner, "Particle/FallingStone.ptl")?,
            )?)
        } else {
            None
        };
        // 61FA28 的 DB8920 是发射器路径。OBJ 字符串槽 2 指向另一份不含图像的运动资料。
        let fume = matches!(index, 1058..=1060)
            .then(|| {
                crate::global::particle::CreateParticleCreater(
                    pvf,
                    "passiveobject/mapobject/trap/particle/fume.ptl",
                )
            })
            .transpose()?;
        Ok(Some(Box::new(Self {
            motions,
            marker,
            falling,
            fume,
        })))
    }
}

impl PassiveObject {
    /// 62D540 复制目标的模板、实际等级、队伍、坐标和方向；原 16h 不复制领主摆放类型。
    pub(crate) fn clone_native_target(
        &mut self,
        index: u16,
        level: u8,
        team: u16,
        position: [i32; 3],
        right: bool,
    ) -> Result<()> {
        if self.definition.index != 1063
            || self.stage.native.clone.is_some()
            || self.stage.native.opened
            || self.dead
        {
            return Ok(());
        }
        self.stage.native.clone = Some(dnf_protocol::peer::SummonPacket {
            channel: false,
            source: self.local_identity(),
            inherited: 0,
            team,
            monsters: vec![dnf_protocol::peer::SummonMonster {
                index,
                level,
                identity: [u16::MAX; 2],
                direction: right.into(),
                position: position.map(|v| v as i16),
                action: 0,
                data: vec![],
                parameters: None,
                factory_argument: 0,
                field_2d50: 0,
            }],
        });
        self.attack_enabled = false;
        Ok(())
    }

    /// 创建与接收共用同一份真实命中记录，已发出的幽灵不会再产生第二只复制体。
    pub(in crate::passive_object) fn native_clone_packet(
        &self,
        identity: Identity,
    ) -> Option<dnf_protocol::peer::SummonPacket> {
        let mut packet = self.stage.native.clone.clone()?;
        packet.monsters[0].identity = identity;
        Some(packet)
    }
    /// 62D1A9、62D1BB 在每个角色成功接触回调前取当前 HP 的一半，不能借用受击者武器。
    pub fn prepare_native_contact(&mut self, hp: i32, flags: u32) {
        self.rock_contact(None);
        if matches!(self.definition.index, 866 | 881..=883)
            && flags & 0x111 == 0x111
            && let Some(attack) = &mut self.attack
        {
            SetCurrentAttackPower(attack, hp as f32 * 0.5);
        }
    }

    /// 62D634 对角色命中后回收萤火幽灵，怪物命中在 Battle 中先交付原怪物创建。
    pub(crate) fn finish_native_contact(&mut self, flags: u32) -> Result<()> {
        if self.definition.index == 1027 && !self.definition.map_fallback && !self.remote && flags & 0x111 == 0x111 {
            self.stage.native.contacted = true;
        }
        if self.definition.index == 1063 && !self.remote && flags & 0x111 == 0x111 {
            self.destroy()?;
        }
        Ok(())
    }
    /// 62D060 关闭边界限制、定方向并设置速度；6D31D0 只安装地面绊线，不把它当作压力地雷。
    pub(super) fn start_native_map(&mut self, now: i32) -> Result<()> {
        let Some(def) = self.definition.map_native.as_ref() else {
            return Ok(());
        };
        self.stage.native.since = now;
        if let Some(source) = &def.fume {
            let mut stream =
                crate::particle_scene::MotionEmitter::new(source, self.position(), 1., now);
            stream.enabled = false;
            crate::global::particle::AddParticleObject(stream, &mut self.motion_emitters);
        }
        match self.definition.index {
            // 60C660 → 634C60 首次等待和其后的重播使用相同的抽取区间。
            814 => self.schedule_water_drop(now),
            866 | 881..=883 => {
                self.team = Some(100);
                self.motion.right = false;
                self.motion.velocity[0] = -self.definition.document.int_data[1] as f32;
                self.bounded = false;
            }
            342 => {
                self.attack_enabled = false;
                self.stage.native.next = Some(now);
                let mut line = def.motions[0].start(now, 0.)?;
                line.layer = 100;
                self.attached.push(line);
            }
            1062 => {
                let mut closed = def.motions[0].start(now, 0.)?;
                closed.layer = 100;
                self.attached.push(closed);
            }
            1032 if !self.definition.map_fallback => self.team = Some(100),
            1063 => self.team = Some(200),
            344 => {
                self.particle = def.falling.clone();
                self.attached.push(def.motions[0].start(now, 0.)?);
                self.bounded = false;
            }
            _ => {}
        }
        Ok(())
    }

    /// 634C65、634D2F 各抽一次。只有一滴的主体被重新启动时才重新安排下一次。
    fn schedule_water_drop(&mut self, now: i32) {
        let draw = crate::random::next_time_random(None, &mut self.random, &mut || now as u32);
        self.stage.native.next = Some(now.wrapping_add((draw as i32 % 30 + 5) * 200));
    }

    /// 634CF0 先查主体结束位，再严格比较本实例的时钟。两端各自重播，不发换状态包。
    pub(super) fn update_water_drop(&mut self) -> Result<()> {
        let now = self.last;
        if self.stage.native.next.is_some_and(|end| now.wrapping_sub(end) > 0)
            && let Some(clock) = self.animation.as_mut().filter(|a| IsEnd(a))
        {
            Rewind(clock, now)?;
            self.pending_frames.extend(ProcAnimation(clock, now)?);
            self.schedule_water_drop(now);
        }
        Ok(())
    }

    /// 620010 只看本次更新的当前帧。+1AC 和发射器独立，烟雾不创建额外的攻击对象。
    pub(super) fn update_digestive(&mut self, frame: usize) {
        if !matches!(self.definition.index, 1058..=1060) {
            return;
        }
        if frame < 2 {
            self.history.reset_for_attack();
        }
        let point = self.position();
        let Some(stream) = self.motion_emitters.first_mut() else { return };
        stream.enabled = (7..14).contains(&frame);
        if stream.enabled {
            crate::global::particle::RestartParticle(stream, self.last);
            crate::global::particle::SetCNRDObjectParticlePos(stream, point);
        }
    }

    /// 62D240、62D320 复用地图宽度与原始状态 2。Y、Z 保留本实例的 MAP 摆放值。
    pub(super) fn advance_native_map(
        &mut self,
        now: i32,
        map: Option<&crate::world::CNRDMap>,
    ) -> Result<()> {
        // 6330E0 只有超过三秒才重置命中表，宽度用于 63351C 的方向判断。
        if self.definition.index == 1032 && !self.definition.map_fallback {
            if let Some(map) = map {
                self.stage.native.map_width = map.columns() as i32 * 16;
            }
            if now.wrapping_sub(self.stage.native.since) > 3000 {
                self.stage.native.since = now;
                self.history.reset_for_attack();
            }
        }
        if self.definition.index == 344 {
            // 6CE3F0 在下降到 31 之前创建火花；不等 Z=0 的 PTL 消失分支。
            if !self.remote && GetZPos(self) < 31 && !self.stage.native.opened {
                self.stage.native.opened = true;
                let [x, y, _] = self.position();
                self.map_child(30389, 0, [x, y, 0], String::new(), self.motion.right.into());
                self.class_sound("BRICK_BREAK");
                self.outputs.push((
                    self.id,
                    self.position(),
                    self.motion.right,
                    Command::Shake([4, 500]),
                ));
                self.destroy()?;
            }
            return Ok(());
        }
        if !matches!(self.definition.index, 866 | 881..=883) {
            return Ok(());
        }
        let Some(map) = map else {
            return Ok(());
        };
        self.stage.native.map_width = map.columns() as i32 * 16;
        if !self.stage.native.initialized {
            self.stage.native.initialized = true;
            self.motion.position[0] = (self.stage.native.map_width + 200) as f32;
            self.stage.native.since = now;
        }
        if !self.remote
            && GetXPos(self) < -200
            && now.wrapping_sub(self.stage.native.since) > self.definition.document.int_data[0]
        {
            self.device_state(2, vec![], now)?;
        }
        Ok(())
    }

    /// 62D320 的状态 2 重新放到右边界并开始下一轮攻击，速度和 MAP 的 Y/Z 保持不变。
    pub(super) fn native_map_state(&mut self, state: u8, args: &[i32], now: i32) -> Result<bool> {
        if self.definition.index == 1027 && !self.definition.map_fallback {
            self.gravity_state(state, args)?;
            return Ok(true);
        }
        if !matches!(self.definition.index, 866 | 881..=883) {
            return Ok(false);
        }
        ensure!(
            state == 2 && args.is_empty(),
            "invalid HeadlessKnightGhost state"
        );
        self.motion.position[0] = (self.stage.native.map_width + 200) as f32;
        self.stage.native.since = now;
        self.history.reset_for_attack();
        Ok(true)
    }

    /// 61E9E0 只绑定本房首个类型 3/8 领主；61E410 使用同一对象的死亡状态。
    pub(super) fn advance_boss_gate(
        &mut self,
        bosses: &[(Identity, bool)],
        now: i32,
    ) -> Result<()> {
        if self.definition.index != 1062 || self.stage.native.opened {
            return Ok(());
        }
        if self.stage.native.boss.is_none() {
            self.stage.native.boss = bosses.first().map(|v| v.0);
        }
        let Some(boss) = self.stage.native.boss else {
            return Ok(());
        };
        if now.wrapping_sub(self.stage.native.since) <= 3000 {
            return Ok(());
        }
        self.stage.native.since = now;
        if bosses.iter().find(|v| v.0 == boss).is_some_and(|v| !v.1) {
            return Ok(());
        }
        self.stage.native.opened = true;
        AttachedAnimation::removeLayerAnimation(&mut self.attached, 100);
        let def = self.definition.clone();
        for (clip, layer) in def
            .map_native
            .as_ref()
            .unwrap()
            .motions
            .iter()
            .skip(1)
            .zip([100, 200])
        {
            let mut a = clip.start(now, 0.)?;
            a.layer = layer;
            self.attached.push(a);
        }
        Ok(())
    }

    /// 60D8B0 共用矩形目标查询，6D2F40 按整数槽生成一枚主落石与若干随机落石。
    pub(super) fn advance_tripwire(&mut self, now: i32) -> Result<()> {
        if self.definition.index != 342 || self.remote {
            return Ok(());
        }
        let d = &self.definition.document.int_data;
        if self
            .stage
            .native
            .next
            .is_some_and(|t| now.wrapping_sub(t) < 0)
        {
            return Ok(());
        }
        let Some(target) = self.device_targets(d[3], d[4]).next().map(|c| c.position) else {
            return Ok(());
        };
        let (count, height, span) = (d[0], d[1], d[2]);
        ensure!(count >= 0 && span > 0, "invalid MineBubi parameters");
        self.stage.native.next = Some(now.wrapping_add(4000));
        self.stage.native.children = count as usize + 1;
        self.stage.native.target = Some(target);
        let marker = self
            .definition
            .map_native
            .as_ref()
            .unwrap()
            .marker
            .as_ref()
            .unwrap();
        let animation = marker.CreateDrawOnlyObject(now, [target[0], target[1], 0], self.motion.right)?;
        self.scene_effects.push(animation);
        self.map_child(
            344,
            0,
            [target[0], target[1], height],
            String::new(),
            self.motion.right.into(),
        );
        for _ in 0..count {
            let sx = if self.random.next_value() % 2 == 0 {
                1
            } else {
                -1
            };
            let dx = sx * (self.random.next_value() as i32 % 50);
            let sy = if self.random.next_value() % 2 == 0 {
                1
            } else {
                -1
            };
            let dy = sy * (self.random.next_value() as i32 % 50);
            let z = height + span + self.random.next_value() as i32 % span;
            self.map_child(
                344,
                0,
                [target[0] + dx, target[1] + dy, z],
                String::new(),
                self.motion.right.into(),
            );
        }
        Ok(())
    }

    /// 944CEC 按原宿主和参数检查 6D2F40 的后继；收到的坐标只用于复核，不再次随机。
    pub(super) fn expect_tripwire_child(
        &mut self,
        p: &dnf_protocol::peer::StationaryObjectPacket<0>,
        now: i32,
    ) -> Result<bool> {
        if self.definition.index != 342
            || !self.remote
            || self.peer_id != p.owner
            || p.index != 344
            || p.parameter != 0
            || p.direction != self.motion.right.into()
        {
            return Ok(false);
        }
        let d = &self.definition.document.int_data;
        let pos = p.position.map(i32::from);
        if self.stage.native.children == 0 {
            if self
                .stage
                .native
                .next
                .is_some_and(|t| now.wrapping_sub(t) < 0)
                || pos[2] != d[1]
                || !self
                    .device_targets(d[3], d[4])
                    .any(|t| t.position[..2] == pos[..2])
            {
                return Ok(false);
            }
            self.stage.native.children = d[0] as usize + 1;
            self.stage.native.target = Some(pos);
            self.stage.native.next = Some(now.wrapping_add(4000));
        }
        let target = self.stage.native.target.unwrap();
        let first = self.stage.native.children == d[0] as usize + 1;
        if (first && (pos[..2] != target[..2] || pos[2] != d[1]))
            || (!first
                && (pos[0].abs_diff(target[0]) >= 50
                    || pos[1].abs_diff(target[1]) >= 50
                    || !(d[1] + d[2]..d[1] + 2 * d[2]).contains(&pos[2])))
        {
            return Ok(false);
        }
        if first {
            let marker = self
                .definition
                .map_native
                .as_ref()
                .unwrap()
                .marker
                .as_ref()
                .unwrap();
            self.scene_effects.push(marker.CreateDrawOnlyObject(
                now,
                [pos[0], pos[1], 0],
                self.motion.right,
            )?);
        }
        self.stage.native.children -= 1;
        self.map_child(344, 0, pos, String::new(), p.direction);
        Ok(true)
    }

    /// 6CE441 的火花跟随原落石坐标；副本只接受实际在场且尚未交付子物件的落石。
    pub(super) fn expect_falling_child(
        &mut self,
        p: &dnf_protocol::peer::StationaryObjectPacket<0>,
    ) -> bool {
        if self.definition.index != 344
            || !self.remote
            || p.owner != self.peer_id
            || p.index != 30389
            || p.parameter != 0
            || !p.direction.horizontal()
            || p.position[2] != 0
            || [i32::from(p.position[0]), i32::from(p.position[1])] != self.position()[..2]
            || self.stage.native.opened
        {
            return false;
        }
        self.stage.native.opened = true;
        self.class_sound("BRICK_BREAK");
        self.outputs.push((
            self.id,
            self.position(),
            self.motion.right,
            Command::Shake([4, 500]),
        ));
        self.map_child(
            30389,
            0,
            p.position.map(i32::from),
            String::new(),
            p.direction,
        );
        true
    }
}

impl ObjectWorld {
    /// 4FA3A0 的空创建者保留控制席位，没有角色属性归属；取号和发布仍交给公共 15h。
    pub fn create_unowned(
        &mut self,
        definition: Arc<ObjectDefinition>,
        level: i32,
        position: [i32; 3],
        direction: dnf_protocol::peer::ObjectDirection,
        now: i32,
        network: u16,
        uid: Option<u16>,
        publish: bool,
    ) -> Result<u32> {
        let index = definition.index.try_into()?;
        let id = if publish {
            self.create_at_level(
                definition,
                position.map(|v| v as f32),
                direction.initial_right(),
                now,
                level,
            )?
        } else {
            self.create_stationary(
                definition,
                position,
                direction.initial_right(),
                level,
                now,
                (network, uid),
            )?
        };
        let o = self.instances.last_mut().unwrap();
        o.independent = true;
        o.owner = None;
        o.master = None;
        o.inherited_attack = None;
        // 4AC169 默认一级；4AA360 在空创建者分支不复制人物等级或队伍。
        o.source_level = 1;
        o.team = None;
        if publish {
            o.stationary_creation = Some(Box::new(StationaryCreation::Empty(
                dnf_protocol::peer::StationaryObjectPacket {
                    owner: None,
                    identity: [0; 2],
                    index,
                    parameter: level,
                    position: position.map(|v| v as i16),
                    direction,
                    data: [],
                },
                [u16::MAX, 0],
            )));
        }
        Ok(id)
    }
    /// 房间对象表提供领主身份与实际死亡状态，地图机关不猜测领主模板或全房清场。
    pub fn advance_boss_gates(&mut self, bosses: &[(Identity, bool)], now: i32) -> Result<()> {
        for object in &mut self.instances {
            object.advance_boss_gate(bosses, now)?;
        }
        Ok(())
    }
}
