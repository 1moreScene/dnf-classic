//! 73714D 标记实际命中的受体，743C77 在横扫动作离开时逐一提交爆炸。
use crate::global::object::{GetDirection, GetState, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetPower};
use super::*;
use crate::{
    action::{Candidate, Key, Kind, Subject},
    collision::CollisionBox,
    passive_object::{CNTemporaryHitData, ObjectSpawn, StationaryCreation},
};
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};
use std::collections::BTreeMap;

const EXPLOSION: u16 = 23024;
type Target = [u16; 2];

/// 737168…73718E 沿当前场景的活动对象和敌对关系筛选，物件不能充当横扫受体。
fn target_candidate(world: &ObjectWorld, r: &CharacterRuntime, id: Target) -> Option<Candidate> {
    let objects = world.action_scene();
    if let Some(&me) = objects
        .iter()
        .find(|o| o.network.is_some() && o.network == r.network_identity)
    {
        let subject = Subject {
            me,
            objects,
            master: me.master,
            frame: -1,
            hit: None,
            attacker: None,
            removed: None,
        };
        return subject.enemies().find(|o| o.network == Some(id)).copied();
    }
    objects
        .iter()
        .find(|o| o.network == Some(id) && o.alive && !matches!(o.kind, Kind::Passive(_)))
        .copied()
}

#[derive(Default)]
pub(super) struct Swing {
    marked: BTreeMap<Target, ([i32; 3], i32)>,
    pending: BTreeMap<Target, ([i32; 3], i32)>,
}

/// 7336CE…73388E。CNFireExplosion 的 18 状态哨兵、三项浮点零和 6BE920 的十八字节接触。
fn payload(target: Target, [x, y, z]: [i32; 3]) -> [u8; 37] {
    let mut data = [0; 37];
    data[..2].copy_from_slice(&200u16.to_le_bytes());
    data[4] = 18;
    data[17] = 1;
    let hit = CNTemporaryHitData {
        target,
        contact: crate::global::attack::GetBoundRect(x, y, z),
        reaction: true,
    };
    data[18..36].copy_from_slice(&hit.encode());
    data
}

/// 7338F2 的控制席和 15h 接收席均由同一工厂读取攻击、尺寸和临时接触。
fn spawn(
    t: &Resources,
    r: &CharacterRuntime,
    world: &mut ObjectWorld,
    p: StationaryObjectPacket<37>,
) -> Result<()> {
    let binding = (!IsMyControlObject(r)).then_some((p.identity[0], Some(p.identity[1])));
    let id = world.stationary_with_binding(
        ObjectSpawn {
            definition: t.explosion.clone(),
            level: p.parameter,
            master: p.owner.map(Key::Character),
        },
        p.position.map(i32::from),
        p.direction.initial_right(),
        r.resources.now_ms,
        binding,
    )?;
    let o = world
        .instances
        .iter_mut()
        .find(|o| o.id == id)
        .context("missing Bellatrix explosion")?;
    o.apply_creator_data(&p.data, IsMyControlObject(r))?;
    if IsMyControlObject(r) && p.owner.is_some() {
        o.stationary_creation = Some(Box::new(StationaryCreation::Additional(
            StationaryObjectPacket {
                owner: p.owner,
                identity: p.identity,
                index: p.index,
                parameter: p.parameter,
                position: p.position,
                direction: p.direction,
                data: [],
            },
            p.data.to_vec(),
        )));
    }
    Ok(())
}

impl Swing {
    /// 新动作只接收本次命中的目标。可靠流中上一动作未消费的标识也不能复用。
    pub(super) fn begin(&mut self) {
        self.marked.clear();
        self.pending.clear();
    }

    /// 743C77 正常收招和遭到打断走同一个出口。
    pub(super) fn end(&mut self) {
        if !self.marked.is_empty() {
            self.pending = std::mem::take(&mut self.marked);
        }
    }

    /// 738960 的状态以受体双标识去重，闪光随受体移动。
    fn mark(
        &mut self,
        t: &Resources,
        r: &mut CharacterRuntime,
        world: &mut ObjectWorld,
        id: Target,
        pos: [i32; 3],
        height: i32,
    ) -> Result<bool> {
        if self.marked.contains_key(&id) {
            return Ok(false);
        }
        let mut spark = t.spark.CreateDrawOnlyObject(
            r.resources.now_ms,
            [pos[0], pos[1] + 1, pos[2] + height / 2],
            GetDirection(&r.resources) == MovementDirection::Right,
        )?;
        spark.follow_offset = Some([0, 1, height / 2]);
        spark.follow_target = Some(id);
        world.effects.push(spark);
        self.marked.insert(id, (pos, height));
        r.resources.play("TEANA_LIGHT_HIT");
        Ok(true)
    }

    /// 7334F0 以收招时受体的位置计算爆炸中心，7362FB 已离场的受体不再提交。
    pub(super) fn flush(
        &mut self,
        t: &Resources,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        world: &mut ObjectWorld,
    ) -> Result<()> {
        if !IsMyControlObject(r) || self.pending.is_empty() {
            return Ok(());
        }
        for (target, (fallback, h)) in std::mem::take(&mut self.pending) {
            let scene = world.action_scene();
            let [x, y, z] = match scene.iter().find(|o| o.network == Some(target)) {
                Some(o) if o.alive => o.position,
                None if scene.is_empty() => fallback,
                _ => continue,
            };
            let position = [x, y + 1, z + h / 2];
            if !world.permits_creation(r.network_identity.map(Key::Character), u32::from(EXPLOSION))
            {
                continue;
            }
            spawn(
                t,
                r,
                world,
                StationaryObjectPacket {
                    owner: r.network_identity,
                    identity: [u16::MAX; 2],
                    index: EXPLOSION,
                    parameter: GetPower(&r.skills.skills[&TEANA], 15, Some(m)),
                    direction: (GetDirection(&r.resources) == MovementDirection::Right).into(),
                    position: position.map(|v| v as i16),
                    data: payload(target, position),
                },
            )?;
        }
        Ok(())
    }
}

impl Teana {
    /// 737275 使用实际判交区域中心，命中特效与横扫受体的附着图形分开。
    pub(in crate::jobs) fn contact(
        &self,
        r: &CharacterRuntime,
        bounds: CollisionBox,
        pos: [i32; 3],
        world: &mut ObjectWorld,
    ) -> Result<()> {
        if active(r)
            && let Some(t) = &self.loaded
        {
            let [x, _, z] = bounds.center();
            world.effects.push(t.hit.CreateDrawOnlyObject(
                r.resources.now_ms,
                [x, pos[1], z],
                GetDirection(&r.resources) == MovementDirection::Right,
            )?);
        }
        Ok(())
    }

    /// 739F2D…73A0A7 两条状态共用阶级。切换阶级先撤旧值，零阶不读等级列。
    fn combo(&mut self, r: &mut CharacterRuntime, m: &mut SkillModifierChain, stage: u8) {
        if stage > self.groove {
            self.groove_start = Some(r.resources.now_ms);
        }
        self.groove = stage;
        r.common_skills.linked_changes.remove(&GROOVE);
        if stage > 0 {
            let skill = &r.skills.skills[&GROOVE];
            let column = i32::from(stage - 1) * 2;
            let changes = [(0, column), (27, column + 1)].map(|(kind, col)| crate::global::status::CreateChangeStatus(
                kind,
                false,
                GetLevelData(skill, col, skill.level, Some(m)) as f32,
            ));
            r.common_skills
                .linked_changes
                .insert(GROOVE, changes.into());
        }
    }

    /// 72E067 顺序查六个阈值，遇到第一个不满足的立即停止，只发送有变化的阶级。
    pub(super) fn update_combo(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        count: i32,
    ) -> Result<()> {
        let mut stage = 0;
        if learned(r, GROOVE) {
            let skill = &r.skills.skills[&GROOVE];
            for col in 0..6 {
                if count < GetIntData(skill, col, Some(m)) {
                    break;
                }
                stage += 1;
            }
        }
        if stage != self.groove {
            self.combo(r, m, stage);
            if let Some(identity) = r.network_identity {
                self.messages.push(
                    SkillEffectPacket {
                        identity,
                        skill: GROOVE as u8,
                        data: [stage],
                    }
                    .message(),
                );
            }
        }
        Ok(())
    }
}

impl PlayerCharacter {
    /// 73714D…7371D8 普通命中的回调才送出横扫标记，STUCK 不走这里。
    pub(crate) fn teana_hit(&mut self, id: Target, pos: [i32; 3], height: i32) -> Result<()> {
        let r = &mut self.runtime;
        if !active(r)
            || !IsMyControlObject(r)
            || GetState(&r.action).job::<MageState>() != Some(MageState::BellatrixSwing)
            || r.network_identity == Some(id)
            || !self.objects.action_scene().is_empty()
                && target_candidate(&self.objects, r, id).is_none()
        {
            return Ok(());
        }
        let Some(mage) = &mut self.mage else {
            return Ok(());
        };
        let b = &mut mage.teana;
        let t = b.loaded.as_ref().context("missing Bellatrix")?;
        if b.swing.mark(t, r, &mut self.objects, id, pos, height)?
            && let Some(identity) = r.network_identity
        {
            let [a, c] = id[0].to_le_bytes();
            let [d, e] = id[1].to_le_bytes();
            b.messages.push(
                SkillEffectPacket {
                    identity,
                    skill: TEANA as u8,
                    data: [a, c, d, e],
                }
                .message(),
            );
        }
        Ok(())
    }

    /// 739F15 的 1A 只指定对象。按当前场景反查受体，禁止跨动作和重复登记。
    pub fn receive_bellatrix_swing(&mut self, p: SkillEffectPacket<4>) -> Result<bool> {
        let r = &mut self.runtime;
        let [a, b, c, d] = p.data;
        let id = [u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])];
        if IsMyControlObject(r)
            || !active(r)
            || r.hp.dead
            || r.network_identity != Some(p.identity)
            || p.skill != TEANA as u8
            || p.identity == id
            || GetState(&r.action).job::<MageState>() != Some(MageState::BellatrixSwing)
        {
            return Ok(false);
        }
        let Some(mage) = &mut self.mage else {
            return Ok(false);
        };
        let t = &mut mage.teana;
        let Some(o) = target_candidate(&self.objects, r, id) else {
            return Ok(false);
        };
        let height = self
            .objects
            .hold_targets
            .iter()
            .find(|h| h.key == o.key)
            .map_or(0, |h| h.height);
        t.swing.mark(
            t.loaded.as_ref().context("missing Bellatrix")?,
            r,
            &mut self.objects,
            id,
            o.position,
            height,
        )
    }

    /// 15h 只能消费该控制席本次登记的一名受体一次。给公共工厂前核对附加数据及攻击参数。
    pub(in crate::jobs) fn receive_bellatrix_explosion(
        &mut self,
        p: StationaryObjectPacket<37>,
        seat: u8,
    ) -> Result<bool> {
        let r = &self.runtime;
        let Some(mage) = &mut self.mage else {
            return Ok(false);
        };
        let t = &mut mage.teana;
        let target = CNTemporaryHitData::decode(&p.data[18..36])?.target;
        if IsMyControlObject(r)
            || r.hp.dead
            || p.owner.is_none()
            || p.owner != r.network_identity
            || !learned(r, TEANA)
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.index != EXPLOSION
            || !p.direction.horizontal()
            || self
                .objects
                .instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
            || !t.swing.pending.contains_key(&target)
            || p.data != payload(target, p.position.map(i32::from))
            || p.parameter
                != GetPower(
                    &r.skills.skills[&TEANA],
                    15,
                    Some(&mut self.skill_environment.modifier),
                )
            || !self
                .objects
                .permits_creation(p.owner.map(Key::Character), u32::from(EXPLOSION))
        {
            return Ok(false);
        }
        spawn(
            t.loaded.as_ref().context("missing Bellatrix")?,
            r,
            &mut self.objects,
            p,
        )?;
        t.swing.pending.remove(&target);
        Ok(true)
    }

    /// 739F2D 斗神意志一字节阶级。副本只接受所属角色发来的有效阶级。
    pub(in crate::jobs) fn receive_combo_mastery(
        &mut self,
        p: SkillEffectPacket<1>,
    ) -> Result<bool> {
        let r = &mut self.runtime;
        let Some(mage) = &mut self.mage else {
            return Ok(false);
        };
        if IsMyControlObject(r)
            || r.hp.dead
            || Some(p.identity) != r.network_identity
            || p.skill != GROOVE as u8
            || !learned(r, GROOVE)
            || p.data[0] > 6
            || mage.teana.groove == p.data[0]
        {
            return Ok(false);
        }
        mage.teana
            .combo(r, &mut self.skill_environment.modifier, p.data[0]);
        Ok(true)
    }

    /// 统一交由角色可靠流发送，副本不会回传同一事件。
    pub(crate) fn take_teana_effects(&mut self) -> Vec<dnf_protocol::nudp::PeerMessage> {
        self.mage
            .as_mut()
            .map_or_else(Vec::new, |m| std::mem::take(&mut m.teana.messages))
    }
}
