//! 600A10、661DE0、662120。CNC4Remote 的每个实例只追踪命中时登记的一个对象。
use super::*;
use crate::{
    character::equipment_effects::{AuraActor, AuraChanges},
    collision::CollisionBox,
};
use dnf_protocol::peer::{ObjectMessage, SetStatePacket};
use dnf_pvf::equipment::ChangeStatus;

pub(in crate::passive_object) struct Remote {
    clips: Vec<AttachedClip>,
}

impl Remote {
    /// 661F70、662120 ETC 表依次为另一种贴附、贴附效果、四层预警和两层爆炸。
    pub(in crate::passive_object) fn load(
        a: &Archive,
        owner: &str,
        d: &PassiveObjectDocument,
    ) -> Result<Box<Self>> {
        let clips = (0..8)
            .map(|i| {
                AttachedClip::load(
                    a,
                    owner,
                    d.motions.get(i).context("missing C4 motion")?,
                    0,
                    1,
                )
            })
            .collect::<Result<_>>()?;
        Ok(Box::new(Self { clips }))
    }
}

pub(in crate::passive_object) struct Attachment {
    target: Identity,
    modifiers: [ChangeStatus; 2],
    scale: f32,
    offset: Option<crate::physics::RelativePosition>,
    release: Option<i32>,
    connected: bool,
    exploded: bool,
    key: Option<Key>,
}

impl Attachment {
    /// 661E05…661F10 目标双标识、爆炸百分比、移动和攻击速度的绝对减值。
    pub(in crate::passive_object) fn read(r: &mut dnf_protocol::Reader<'_>) -> Result<Box<Self>> {
        let low = r.u16()?;
        let target = [r.u16()?, low];
        let scale = f32::from(r.u16()?) * 0.01;
        let modifiers = [
            ChangeStatus {
                kind: 11,
                percent: false,
                value: -f32::from(r.u16()?),
            },
            ChangeStatus {
                kind: 10,
                percent: false,
                value: -f32::from(r.u16()?),
            },
        ];
        Ok(Box::new(Self {
            target,
            scale,
            modifiers,
            offset: None,
            release: None,
            connected: false,
            exploded: false,
            key: None,
        }))
    }
}

impl PassiveObject {
    /// 661FD3、66202B 贴附动作独立随机，节点一只播放一次。
    pub(in crate::passive_object) fn start_c4(&mut self) -> Result<()> {
        let definition = self.definition.clone();
        let Class::CNC4Remote(d) = &definition.class else {
            return Ok(());
        };
        let now = self.motion.spawn.at;
        if self.random.next_value() % 2 != 0 {
            let clip = &d.clips[0];
            self.install_motion(clip.path.clone(), Some(clip.clip.clone()), now)?;
        }
        self.received_state = Some(2);
        self.attack_enabled = false;
        self.native_hit_pause = Some(false);
        self.attack.as_mut().context("missing C4Remote ATK")?.damage = self.level as f32;
        self.attached.push(d.clips[1].start(now, 0.)?);
        self.play_motion_sound(10000, "C4_LOOP");
        Ok(())
    }

    /// 70AA78 创建时的相对坐标必须保留，下一帧受体移动不能改变初始偏移。
    pub(crate) fn attach_c4(&mut self, key: Key, target: [i32; 3]) -> Result<()> {
        let p = self.position();
        let charge = self
            .additional
            .c4
            .as_mut()
            .context("C4 data not installed")?;
        charge.offset = Some(crate::physics::RelativePosition::bind(p, target));
        charge.key = Some(key);
        charge.connected = true;
        Ok(())
    }

    /// 70AA53 → 4FA49B 第二归属为受体，与附加区组合标识顺序不同。
    pub(crate) fn c4_secondary(&self) -> Option<Identity> {
        Some(self.additional.c4.as_ref()?.target)
    }

    /// 7038D0 清理过的对象不再占用单体上限。
    pub(crate) fn c4_target(&self) -> Option<Identity> {
        (!self.dead && self.received_state == Some(2))
            .then_some(self.additional.c4.as_ref()?.target)
    }

    /// 661EAD 直接投影两个原属性编号，跟随对象释放时同时撤销。
    pub(crate) fn c4_changes(
        &self,
        actors: &[AuraActor],
        out: &mut Vec<(Identity, ChangeStatus)>,
        changes: &mut AuraChanges,
    ) {
        let Some(c) = &self.additional.c4 else { return };
        if self.dead
            || !c.connected
            || !actors.iter().any(|a| a.identity == c.target && !a.excluded)
        {
            return;
        }
        for v in &c.modifiers {
            out.push((c.target, v.clone()));
            changes.register(c.target, v, None);
        }
    }

    /// 718536 控制端把每一枚的整数延迟放入既有 05，接收席不自行重排对象。
    pub(crate) fn detonate_c4(&mut self, delay: i32, now: i32) -> Result<()> {
        if !self.native_controls() || self.c4_target().is_none() {
            return Ok(());
        }
        if let Some([network_id, object_id]) = self.peer_id {
            self.messages.push(
                ObjectMessage::State(SetStatePacket {
                    network_id,
                    object_id,
                    state: 3,
                    arguments: vec![delay],
                })
                .message()?,
            );
        }
        self.c4_state(3, &[delay], now)
    }

    /// 661F9D 状态三记绝对截止时刻并解除对受体的减速。
    pub(in crate::passive_object) fn c4_state(
        &mut self,
        state: u8,
        args: &[i32],
        now: i32,
    ) -> Result<()> {
        ensure!(
            state == 3 && self.c4_target().is_some() && matches!(args,[delay] if *delay>=0),
            "invalid C4 transition"
        );
        self.received_state = Some(3);
        let c = self.additional.c4.as_mut().unwrap();
        c.release = Some(now.wrapping_add(args[0]));
        c.connected = false;
        // 05 只授权附着目标的 13，其他目标仍由普通范围判定。
        let target = c.target;
        self.bind_tracked_receiver(target);
        // 零延迟的 05、13 可能处于同一批次。接收者要在下一条消息前切换主判定。
        if self.remote && args[0] == 0 {
            self.advance_c4(now, false)?;
        }
        Ok(())
    }

    /// 66217F 持有者死亡、超时或切换房间时的失效不能误走主动引爆。
    pub(crate) fn discard_c4(&mut self) -> Result<()> {
        if self.native_controls() && self.c4_target().is_some() {
            self.destroy()?;
        }
        Ok(())
    }

    /// 662120、662342、66246B 预警后更换唯一的主判定，同时把原附着目标提交给 4FAF50。
    pub(in crate::passive_object) fn advance_c4(
        &mut self,
        now: i32,
        finished: bool,
    ) -> Result<bool> {
        let Some(c) = self.additional.c4.as_ref() else {
            return Ok(false);
        };
        let definition = self.definition.clone();
        let Class::CNC4Remote(res) = &definition.class else {
            unreachable!()
        };
        let control = self.native_controls();
        if self.received_state == Some(2) {
            if let Some(target) = self
                .scene
                .iter()
                .find(|o| o.network == Some(c.target) || Some(o.key) == c.key)
            {
                if !target.alive || target.hp.is_some_and(|hp| hp <= 0) {
                    if control {
                        self.detonate_c4(0, now)?;
                    }
                } else if let Some(delta) = &c.offset {
                    self.motion.position = delta.resolve(target.position);
                }
            } else if !self.scene.is_empty() && control {
                self.detonate_c4(0, now)?;
            }
            return Ok(true);
        }
        if c.exploded {
            if finished && control {
                self.destroy()?;
            }
            return Ok(true);
        }
        if now.wrapping_sub(c.release.unwrap()) < 0 {
            if !self.attached.iter().any(|a| a.path == res.clips[2].path) {
                self.attached.clear();
                for clip in &res.clips[2..6] {
                    self.attached.push(clip.start(now, 0.)?);
                }
            }
            return Ok(true);
        }
        let scale = c.scale;
        let key = c.key;
        self.additional.c4.as_mut().unwrap().exploded = true;
        let mut clip = res.clips[6].clone();
        clip.scale_boxes(scale);
        self.install_motion(clip.path, Some(clip.clip), now)?;
        self.additional.scale = Some(scale);
        let mut overlay = res.clips[7].start(now, 0.)?;
        overlay.scale = scale;
        self.attached.push(overlay);
        self.attack_enabled = true;
        self.history.reset_for_attack();
        // 决斗场的普通角色判交由受击方驱动，原附着目标只等 4FAF50，避免同时反发范围命中。
        if self.remote
            && let Some(Key::Character(id)) = key
        {
            self.history
                .objects
                .insert(crate::combat::hit_history::HitHistory::party_target(id));
        }
        if control && let Some(key) = key {
            self.motion.position[2] += (self.random.next_value() % 30) as f32 - 15.;
            self.motion.position[0] += (self.random.next_value() % 30) as f32 - 15.;
            let contact = CollisionBox {
                origin: self.position().map(|v| v as f32),
                size: [0.; 3],
            };
            self.native_hits.push(NativeHit {
                target: key,
                contact,
                flags: [1, 1],
            });
        }
        Ok(true)
    }
}
