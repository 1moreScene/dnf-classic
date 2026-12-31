//! 698E9F → 72C400 和 69450F → 72EE90。两台装置均借用魔法师的创建入口。
use crate::global::animation::{GetCurrentFrameIndex, SetCustomRotate};
use crate::global::motion::GetOppositeDirection;
use crate::global::object::{GetState, IsMyControlObject};
use crate::global::skill::GetIntData;
use crate::global::state::AddSetStatePacketActiveObject;
use super::*;
use crate::jobs::{mage::spells::Spells, player::PlayerCharacter};
use dnf_protocol::peer::{ParticleMovement, PassiveObjectPacket, passive_network};

/// 698EC0 在工厂朝向一侧偏移十，694519 在旋转装置上方 135 发射。
fn origin(index: u32, [x, y, z]: [i32; 3], right: bool) -> [i32; 3] {
    if index == 23063 {
        [x + if right { 10 } else { -10 }, y + 5, z]
    } else {
        [x, y, z + 135]
    }
}

/// 72EEB9 至 72EF90 只修改三个轴首项、追加动画编号和朝向，保留原 PTL 的其余字段。
fn frost_spin(
    doc: &mut dnf_pvf::particle::ParticleDocument,
    mut random: impl FnMut() -> u32,
) -> (i32, bool) {
    let mut draw = |n: u32| (random() % n) as i32;
    doc.axes[0].first[0] += draw(160);
    let sign = if draw(2) == 0 { -1 } else { 1 };
    doc.axes[1].first[0] += sign * draw(40);
    doc.axes[2].first[0] += draw(100);
    let variant = draw(3);
    // 72EFAF 写 PTL +58h 的向左标志，位值与定点创建的方向枚举相反。
    (variant, draw(2) == 0)
}

impl Devices {
    /// 69EC55 到 735A10。拳击第 2 帧用制作前的原点和反向，只有施术者控制席请求倒地。
    pub(super) fn fusion_recoil(
        &mut self,
        r: &mut CharacterRuntime,
        e: &mut PlayerEffects,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        let now = r.resources.now_ms;
        if self.active == Some(109)
            && self.stage == 1
            && w.instances
                .iter_mut()
                .any(|o| o.definition.index == 23067 && o.take_device_event() == Some(23067))
            && IsMyControlObject(r)
            && !r.hp.dead
            && self.spin_start.is_none()
        {
            for (axis, value) in r.physics.axes.iter_mut().zip(self.origin) {
                axis.position = value as f32;
            }
            let facing = if self.right {
                MovementDirection::Right
            } else {
                MovementDirection::Left
            };
            AddSetStatePacketActiveObject(
                &mut r.queue,
                CharacterState::Damage,
                vec![GetOppositeDirection(facing) as i32, 0, 1, 600, 400],
                3,
                true,
            );
            self.spin_start = Some(now);
            w.outputs.push((
                0,
                self.origin,
                self.right,
                crate::action::Command::Shake([20, 200]),
            ));
            e.zoom(now, 1.05, 50, 0, [-1; 3], [true, true, false]);
        }
        // 7552D0 的附加状态在 5E2E10 等待状态四，+530 非零时解绑，+1FA0 固定倒地空中末帧。
        let Some(start) = self.spin_start else {
            return Ok(());
        };
        let elapsed = now.wrapping_sub(start);
        if GetState(&r.action) != CharacterState::Damage {
            if elapsed >= 500 {
                self.spin_start = None;
            }
        } else if crate::global::state::GetDownState(&r.action) != crate::character::state::DamagePhase::Impact {
            self.spin_start = None;
            SetCustomRotate(&mut r.resources.motions, 0.);
        } else {
            let frame = r.damage.frames.getDownDownFrame();
            if r.resources
                .motions
                .motion_snapshot()
                .is_some_and(|s| GetCurrentFrameIndex(&s) != frame)
            {
                r.resources.motions.seek_frame(frame, now)?;
            }
            let radians = f64::from(elapsed) * f64::from(6.28_f32) / f64::from(self.spin_time);
            SetCustomRotate(&mut r.resources.motions, radians as f32);
        }
        Ok(())
    }

    /// 工厂和冰块装置在各自时钟到点后交给同一施术者创建，观察席不产生请求。
    pub(super) fn fusion_children(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
    ) -> Result<()> {
        if !IsMyControlObject(r) || r.hp.dead {
            return Ok(());
        }
        let mut shots = Vec::new();
        for o in &mut w.instances {
            let index = o.definition.index;
            if o.dead || !matches!(index, 23063 | 23065) || !o.isMyControlObject() {
                continue;
            }
            let Some(kind) = o.take_device_event() else {
                continue;
            };
            // 72C480 先将乘积存回单精度，5E0940 只发送截断结果的低八位。
            let now = r.resources.now_ms;
            let scaled = (self.repeat.rate(now) * 100.) as f32;
            let limit = GetIntData(&r.skills.skills[&109], 0, Some(m));
            let percent = crate::numeric::truncate_i32(f64::from(scaled) / f64::from(limit)) as u8;
            let notice = o.fire_factory(percent, now)?;
            let at = origin(index, o.position(), o.motion.right);
            match kind {
                23064 => self.runners.push((at, o.motion.right, notice)),
                23066 => shots.push(at),
                _ => anyhow::bail!("unexpected FusionCraft factory event {kind}"),
            }
        }
        for position in shots {
            let t = &self.templates[&23066];
            let mut doc = t
                .particle
                .as_deref()
                .context("missing FrostSpin PTL")?
                .clone();
            let (variant, right) = frost_spin(&mut doc, || r.damage.random_value());
            let (parameter, data) = payload::parameters(r, m, 23066, variant)?;
            let motion = moving::movement(&doc, position, right)?;
            let packet = PassiveObjectPacket {
                owner: r.network_identity.unwrap_or([u16::MAX, 0]),
                identity: [u16::MAX, 0],
                secondary: [u16::MAX, 0],
                index: 23066,
                parameter,
                motion,
                data,
            };
            Spells::moving(t, r, w, doc.into(), packet, m, false)?;
        }
        Ok(())
    }

    /// 944F0D 接收端只还原 PTL 的三个允许改写项，比较整个运动块，不重新抽样。
    pub(in crate::jobs) fn receive_moving(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        m: &mut SkillModifierChain,
        p: PassiveObjectPacket<ParticleMovement>,
        seat: u8,
    ) -> Result<bool> {
        if p.index != 23066
            || IsMyControlObject(r)
            || r.network_identity != Some(p.owner)
            || p.secondary != [u16::MAX, 0]
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.owner == p.identity
            || !matches!(p.data.as_slice(), [0..=2])
            || !w.permits_creation(Some(crate::action::Key::Character(p.owner)), 23066)
            || w.instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
            || !w.instances.iter().any(|o| {
                o.definition.index == 23065
                    && !o.dead
                    && origin(23065, o.position(), o.motion.right) == p.motion.position
            })
        {
            return Ok(false);
        }
        let Some(t) = self.templates.get(&23066) else {
            return Ok(false);
        };
        let Ok((damage, _)) = payload::parameters(r, m, 23066, p.data[0].into()) else {
            return Ok(false);
        };
        if p.parameter != damage {
            return Ok(false);
        }
        let mut doc = t
            .particle
            .as_deref()
            .context("missing FrostSpin PTL")?
            .clone();
        for (i, range) in [0..160, -39..40, 0..100].into_iter().enumerate() {
            let first = p.motion.first[i][0];
            if !range.contains(&first.saturating_sub(doc.axes[i].first[0])) {
                return Ok(false);
            }
            doc.axes[i].first[0] = first;
        }
        if moving::movement(&doc, p.motion.position, p.motion.right)? != p.motion {
            return Ok(false);
        }
        Spells::moving(t, r, w, doc.into(), p, m, true)?;
        Ok(true)
    }
}

/// 对照 72EE90 六次随机调用和 4FA610 实参，包含左右、正负 Y 与各增量上界。
#[test]
fn witch_frost_spin_original() -> Result<()> {
    let a = Archive::open(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../dnf-client/Script.pvf"),
        &dnf_pvf::KeyMaterial::default(),
    )?;
    let template = moving::load_motion(&a, "character/mage/particle/frostspin.ptl")?;
    let original: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../../../docs/pvf-script/evidence/witch-exe.json"
    ))?;
    for row in original["frost_spin"].as_array().unwrap() {
        let mut doc = template.as_ref().clone();
        let draws: [u32; 6] = serde_json::from_value(row["draw"].clone())?;
        let mut iter = draws.into_iter();
        let (variant, right) = frost_spin(&mut doc, || iter.next().unwrap());
        assert!(iter.next().is_none());
        let motion = moving::movement(&doc, [450, 230, 135], right)?;
        assert_eq!(serde_json::json!(motion.first.map(|p| p[0])), row["axes"]);
        assert_eq!(motion.raw_block()[88], row["left"].as_u64().unwrap() as u8);
        assert_eq!(variant, row["variant"].as_i64().unwrap() as i32);
    }
    Ok(())
}

impl PlayerCharacter {
    /// 698F09 本轮待投递的 16h 也需要驱动没有其他怪物的决斗场。
    pub(crate) fn pending_lantern_runners(&self) -> bool {
        self.mage
            .as_ref()
            .is_some_and(|mage| !mage.devices.runners.is_empty())
    }

    /// 698F09 在工厂更新结束后送入原房间统一编号器，切换房间时清掉失去来源的事件。
    pub(crate) fn take_lantern_runners(
        &mut self,
    ) -> Vec<([i32; 3], bool, Option<dnf_protocol::nudp::PeerMessage>)> {
        self.mage
            .as_mut()
            .map_or_else(Vec::new, |mage| std::mem::take(&mut mage.devices.runners))
    }

    /// 16h 的方向和出生坐标必须与现存 23063 一致。远端事件可能在本机下一次更新前到达。
    pub(crate) fn has_lantern_factory(&self, pos: [i32; 3], right: bool) -> bool {
        self.objects.instances.iter().any(|o| {
            !o.dead
                && o.definition.index == 23063
                && o.motion.right == right
                && origin(23063, o.position(), right) == pos
        })
    }
}
