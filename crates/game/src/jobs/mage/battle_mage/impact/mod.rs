//! 73C894、73CF1C、73D083。15h 的构造参数为已换算固定攻击力，附加区分别保存排除身份或尺寸。
use crate::jobs::constants::mage as skill_id;
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetLevelData, GetPower, GetSkill};
use super::*;
use crate::passive_object::{ObjectDefinition, ObjectSpawn, StationaryCreation};
use dnf_protocol::peer::{StationaryObjectPacket, passive_network};
use std::{collections::BTreeMap, sync::Arc};

pub(in crate::jobs::mage) const POKE_THROW_SUB: u16 = 23028;
pub(in crate::jobs::mage) const DRAGON_SPEAR_EXPLOSION: u16 = 23031;
pub(in crate::jobs::mage) const DRAGON_SPEAR_FINAL: u16 = 23032;

#[derive(Default)]
pub(in crate::jobs) struct Impacts {
    definitions: BTreeMap<u16, Arc<ObjectDefinition>>,
    poke: Option<[u16; 2]>,
    explosions: i32,
    final_blast: bool,
}
impl Impacts {
    /// 只装入已学技能直接创建的模板。
    pub(super) fn load(&mut self, a: &Archive, r: &CharacterRuntime) -> Result<()> {
        for (id, index) in [(skill_id::POKE_THROW, POKE_THROW_SUB), (skill_id::DRAGON_SPEAR, DRAGON_SPEAR_EXPLOSION), (skill_id::DRAGON_SPEAR, DRAGON_SPEAR_FINAL)] {
            if learned(r, id) && !self.definitions.contains_key(&index) {
                self.definitions
                    .insert(index, ObjectDefinition::load(a, u32::from(index))?.into());
            }
        }
        Ok(())
    }
    /// 接收席根据已确认的状态参数记录本轮允许的目标和次数。
    pub(super) fn expect(&mut self, target: Option<[u16; 2]>, count: i32) {
        self.poke = target;
        self.explosions = count;
        self.final_blast = count > 0;
    }
    /// 换房废弃旧身份与未到达的创建。
    pub(super) fn clear(&mut self) {
        self.expect(None, 0);
    }

    /// 附加区来自两次 4F2E70 或一次 4F2E70，不使用本地对象索引代替网络编号。
    fn values(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        index: u16,
    ) -> Result<(i32, Vec<u8>)> {
        let (id, column) = match index {
            POKE_THROW_SUB => (skill_id::POKE_THROW, 1),
            DRAGON_SPEAR_EXPLOSION => (skill_id::DRAGON_SPEAR, 1),
            DRAGON_SPEAR_FINAL => (skill_id::DRAGON_SPEAR, 4),
            _ => anyhow::bail!("invalid impact"),
        };
        let s = GetSkill(&r.skills, id)
            .filter(|s| s.level > 0)
            .context("missing impact owner skill")?;
        let damage = GetPower(s, column, Some(m));
        let data = if index == POKE_THROW_SUB {
            self.poke
                .context("missing PokeThrow target")?
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect()
        } else {
            (GetLevelData(s, if index == DRAGON_SPEAR_EXPLOSION { 3 } else { 5 }, s.level, Some(m)) as u16)
                .to_le_bytes()
                .to_vec()
        };
        Ok((damage, data))
    }
    /// 保留控制席传来的绝对落点。创建者、物件编号、朝向、参数、附加区和次数必须同时匹配。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: &StationaryObjectPacket<N>,
        seat: u8,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || p.owner.is_none()
            || p.owner != r.network_identity
            || p.identity[0] != passive_network(seat)
            || p.identity[1] == u16::MAX
            || p.owner == Some(p.identity)
            || p.direction != (GetDirection(&r.resources) == MovementDirection::Right).into()
            || w.instances
                .iter()
                .any(|o| o.network_identity() == Some(p.identity))
            || !w.permits_creation(p.owner.map(crate::action::Key::Character), p.index.into())
            || !match p.index {
                POKE_THROW_SUB => self.poke.is_some(),
                DRAGON_SPEAR_EXPLOSION => self.explosions > 0,
                DRAGON_SPEAR_FINAL => self.final_blast && self.explosions == 0,
                _ => false,
            }
        {
            return Ok(false);
        }
        let Ok((power, data)) = self.values(r, m, p.index) else {
            return Ok(false);
        };
        if power != p.parameter || p.data.as_slice() != data {
            return Ok(false);
        }
        self.create(
            r,
            m,
            w,
            p.index,
            p.position.map(i32::from),
            Some(p.identity),
        )?;
        Ok(true)
    }
    /// 5FB890 在主体设置排除对象，5FBCC0 对主体及已有附层统一缩放，双方共用同一工厂。
    pub(super) fn create(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        index: u16,
        pos: [i32; 3],
        peer: Option<[u16; 2]>,
    ) -> Result<()> {
        let master = r.network_identity.map(crate::action::Key::Character);
        if !w.permits_creation(master, u32::from(index)) {
            return Ok(());
        }
        let (level, data) = self.values(r, m, index)?;
        let right = GetDirection(&r.resources) == MovementDirection::Right;
        let definition = self
            .definitions
            .get(&index)
            .context("missing impact template")?
            .clone();
        let id = w.stationary_with_binding(
            ObjectSpawn {
                definition,
                level,
                master,
            },
            pos,
            right,
            r.resources.now_ms,
            peer.map(|[n, u]| (n, Some(u))),
        )?;
        let o = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing impact instance")?;
        if index == POKE_THROW_SUB {
            o.exclude_target(self.poke.take().context("PokeThrow target missing")?);
        } else {
            o.scale_motion(f32::from(u16::from_le_bytes([data[0], data[1]])) * 0.01)?;
            if index == DRAGON_SPEAR_EXPLOSION {
                self.explosions -= 1;
            } else {
                self.final_blast = false;
            }
        }
        if peer.is_none()
            && let Some(owner) = r.network_identity
        {
            o.stationary_creation = Some(Box::new(StationaryCreation::Additional(
                StationaryObjectPacket {
                    identity: [u16::MAX; 2],
                    owner: Some(owner),
                    index,
                    parameter: level,
                    position: pos.map(|v| v as i16),
                    direction: right.into(),
                    data: [],
                },
                data,
            )));
        }
        Ok(())
    }
}
