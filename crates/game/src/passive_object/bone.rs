//! 607B70、607BF0、607CF0 的三段骨头。创建标记之后上升骨可立即退场。
use crate::global::animation::ProcAnimation;
use super::*;
use dnf_protocol::peer::{ObjectDirection, StationaryObjectPacket, WarningData};

pub(super) struct Rising {
    animation: EffectClip,
    warning: MonsterWarning,
    falling: Arc<ObjectDefinition>,
}

impl Rising {
    /// 6C93AC 绑定原动画，6C91FE 和 6C9216 指定模式一、速度八十和下落类。
    pub(super) fn load(pvf: &Archive, d: &PassiveObjectDocument) -> Result<Arc<Self>> {
        ensure!(
            d.int_data.len() >= 2 && d.int_data[..2].iter().all(|&n| n > 0),
            "missing CNRisingBone range"
        );
        Ok(Arc::new(Self {
            animation: EffectClip::load(pvf, "monster/bantu/bmlanimation/bonethrow/skel-at.ani")?,
            warning: MonsterWarning::load(pvf, &[0, 0, 80, 1].map(crate::action::Number::Fixed))?,
            falling: Arc::new(ObjectDefinition::load(pvf, 30418)?),
        }))
    }
    /// 6C9228 传当前方向，保留创建者网络号，实际下落物和标记在同一点。
    fn request(&self, me: Candidate, position: [i32; 3]) -> crate::action::Create {
        crate::action::Create {
            parent: me.network,
            controller: me.network,
            master: Some(me.key),
            target_team: false,
            index: self.falling.index,
            level: 0,
            position,
            coordinates: None,
            particle: String::new(),
            base_position: false,
            warning: Some(self.warning.params),
            warning_parameters: None,
            creator_right: me.right,
            no_effect: false,
            choices: Vec::new(),
            object_z: false,
            map_position: true,
            my_direction: false,
            direction: Some(ObjectDirection::from(me.right)),
        }
    }
}

impl PassiveObject {
    /// 607B86、607C38、607D07 清 +538/539。6C9260 只对下落骨设置负的 Z 轴速度。
    pub(super) fn start_bone(&mut self) {
        match self.definition.class {
            factory::Class::CNFallingBone(_) => self.motion.velocity[2] = -2000.,
            factory::Class::CNRisingBone(_) | factory::Class::CNBoneOnLand => {}
            _ => return,
        }
        self.bounded = false;
        self.vanish_on_collision = false;
    }

    /// 6C94AB 读取直接创建者的动画帧，6C9350 只在进入第二帧时设置一次垂直速度。
    pub(crate) fn bone_launch(&mut self, frame: Option<usize>, now: i32) -> Result<()> {
        if let factory::Class::CNRisingBone(r) = &self.definition.class
            && !self.class_emitted
            && frame == Some(1)
        {
            self.class_emitted = true;
            self.motion.velocity[2] = 2000.;
            self.scene_effects.push(r.animation.CreateDrawOnlyObject(
                now,
                self.position(),
                self.motion.right,
            )?);
        }
        Ok(())
    }

    /// 6C9140…6C91EE 横纵偏移分别减一，合法位置立即结束重试。超限仍使用最后一次坐标。
    fn bone_position(
        &mut self,
        now: i32,
        map: Option<&crate::world::CNRDMap>,
        bodies: &[MovementBody],
    ) -> [i32; 3] {
        let [x, y, _] = self.position();
        let n = &self.definition.document.int_data;

        let mut retry = self.level;
        loop {
            let mut draw = |max: i32| {
                crate::random::next_time_random(None, &mut self.random, &mut || now as u32) as i32
                    % max
            };
            let pos = [
                x + draw(n[0]) - n[0] / 2 - 1,
                y + draw(n[1]) - n[1] / 2 - 1,
                500 + draw(1000),
            ];
            if self.can_move_to([pos[0], pos[1], 0], map, bodies, &mut None) || retry <= 0 {
                return pos;
            }
            retry -= 1;
        }
    }
}

impl ObjectWorld {
    /// 6C90E8 到达 500 后先经 4FAA40 产生预警，再交 +170 注销原骨。接收端等待原 15、17。
    pub(super) fn advance_bones(
        &mut self,
        now: i32,
        map: Option<&crate::world::CNRDMap>,
    ) -> Result<()> {
        let mut requests = Vec::new();
        for o in &mut self.instances {
            let factory::Class::CNRisingBone(r) = &o.definition.class else {
                continue;
            };
            if o.dead {
                continue;
            }
            let position = o.position();
            if let Some(fx) = o.scene_effects.first_mut() {
                fx.position = position;
                ProcAnimation(&mut fx.animation, now)?;
            }
            if position[2] < 500 || !o.native_controls() {
                continue;
            }
            let r = r.clone();
            let me = o.candidate();
            for _ in 0..o.level {
                requests.push((me, r.clone(), o.bone_position(now, map, &self.bodies)));
            }
            o.destroy()?;
        }
        for (me, r, pos) in requests {
            let owner = me.network.context("missing CNRisingBone identity")?;
            let id = self.allocate_summon(owner[0], now)?;
            let packet = r.warning.install(
                self,
                me,
                id,
                r.falling.clone(),
                None,
                r.request(me, pos),
                now,
                None,
            )?;
            if let Some(packet) = packet {
                self.messages.push(packet);
            }
        }
        Ok(())
    }

    /// 只从已登记且未超出实例发射次数的原骨接收 15；落点范围、降落高度及预警头全部匹配。
    pub(crate) fn receive_bone_warning(
        &mut self,
        p: &StationaryObjectPacket<24>,
        now: i32,
    ) -> Result<Option<bool>> {
        let Some(i) = self.instances.iter().position(|o| {
            o.peer_id == p.owner
                && p.owner.is_some()
                && matches!(o.definition.class, factory::Class::CNRisingBone(_))
        }) else {
            return Ok(None);
        };
        let o = &self.instances[i];
        if o.dead || !o.remote || p.identity[0] != o.local_identity()[0] || o.stage.hits >= o.level
        {
            return Ok(Some(false));
        }
        let Ok(header) = WarningData::header(&p.data) else {
            return Ok(Some(false));
        };
        let pos = header.position.map(i32::from);
        let origin = o.position();
        if !(500..1500).contains(&pos[2])
            || (0..2).any(|axis| {
                let width = o.definition.document.int_data[axis];
                !(0..width).contains(&(pos[axis] - origin[axis] + 1 + width / 2))
            })
        {
            return Ok(Some(false));
        }
        let factory::Class::CNRisingBone(r) = &o.definition.class else {
            unreachable!()
        };
        let r = r.clone();
        let me = o.candidate();
        let accepted = r
            .warning
            .install(
                self,
                me,
                p.identity,
                r.falling.clone(),
                None,
                r.request(me, pos),
                now,
                Some(&p.message()),
            )?
            .is_some();
        if accepted {
            self.instances[i].stage.hits += 1;
        }
        Ok(Some(accepted))
    }
}
