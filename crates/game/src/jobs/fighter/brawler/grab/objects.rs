//! 6E8105、6E89DC、6EA64E 调用同一静止物件入口，附加数据由构造类解释。
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetAttackBonusRate, GetIntData, GetPower};
use super::*;

impl BrawlerGrab {
    /// 6E7AE0 的 x87 百分比计算只在最后向零截断。小拳对攻击加成再应用异常倍率。
    pub(super) fn crazy_power(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        last: bool,
    ) -> (i32, i32) {
        let ride = &r.skills.skills[&RIDE];
        let crazy = &r.skills.skills[&CRAZY];
        let base = GetAttackBonusRate(ride, 0, Some(m));
        let bonus = GetAttackBonusRate(crazy, 0, Some(m));
        let raw = crate::numeric::truncate_i32(
            f64::from(base) * (1.0 + f64::from(bonus) * f64::from(0.01_f32)) - 100.,
        );
        let extra = GetAttackBonusRate(crazy, 3, Some(m));
        let count = self.run.count;
        if last {
            (
                raw,
                100 + GetAttackBonusRate(crazy, 5, Some(m)) + extra * count,
            )
        } else {
            let scale = GetAttackBonusRate(ride, 2, Some(m));
            (
                enhanced(raw, extra, count),
                scale
                    + (scale as u16 as i32) * GetAttackBonusRate(crazy, 1, Some(m)) / 100
                    + extra * count,
            )
        }
    }

    /// 6E88A6 指定无附加异常，随后三个零分别给两项保留值和 STUCK。受体失效时没有十八字节接触。
    fn payload(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        index: u16,
        pos: [i32; 3],
    ) -> (i32, Vec<u8>) {
        let key = self.run.selected.map(|k| Grab::target_identity(k as i32));
        if index == 21014 {
            let s = &r.skills.skills[&GRIP];
            let scale = GetAttackBonusRate(s, 2, Some(m));
            let bonus = enhanced(
                GetAttackBonusRate(s, 1, Some(m)),
                GetAttackBonusRate(s, 3, Some(m)),
                self.run.count,
            ) - 100;
            let mut bytes = Vec::with_capacity(37);
            bytes.extend((scale as u16).to_le_bytes());
            bytes.extend((bonus as i16).to_le_bytes());
            bytes.push(dnf_pvf::active_status::NONE as u8);
            bytes.extend([0; 12]);
            bytes.push(u8::from(key.is_some()));
            if let Some(target) = key {
                let [x, y, z] = pos;
                let hit = CNTemporaryHitData {
                    target,
                    contact: crate::global::attack::GetBoundRect(x, y, z),
                    reaction: false,
                };
                bytes.extend(hit.encode());
                bytes.push(0);
            }
            return (0, bytes);
        }
        let (amount, scale) = if index == 21024 {
            (GetPower(&r.skills.skills[&RIDE], 1, Some(m)), 100)
        } else {
            let (power, scale) = self.crazy_power(r, m, index == 21025);
            let amount = if index == 21025 {
                power
            } else {
                power * GetIntData(&r.skills.skills[&CRAZY], 2, Some(m)) / 100
            };
            (amount, scale)
        };
        let [net, id] = key.unwrap_or([u16::MAX; 2]);
        (
            amount,
            [net, id, scale as u16]
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect(),
        )
    }

    /// 由 15 或原始创建调用安装同一个 OBJ、附加 ATK 和目标排除项。接收端不再排队直击或发送 15。
    fn spawn(
        &self,
        r: &CharacterRuntime,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        bytes: Vec<u8>,
    ) -> Result<()> {
        let definition = self
            .objects
            .iter()
            .find(|def| def.index == u32::from(p.index))
            .context("missing fighter grab object")?
            .clone();
        let binding = (!IsMyControlObject(r)).then_some((p.identity[0], Some(p.identity[1])));
        let id = w.stationary_with_binding(
            ObjectSpawn {
                definition,
                level: p.parameter,
                master: p.owner.map(crate::action::Key::Character),
            },
            p.position.map(i32::from),
            p.direction.initial_right(),
            r.resources.now_ms,
            binding,
        )?;
        let obj = w
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("fighter grab object disappeared")?;
        obj.apply_creator_data(&bytes, IsMyControlObject(r))?;
        if IsMyControlObject(r) && p.owner.is_some() {
            obj.stationary_creation = Some(Box::new(StationaryCreation::Additional(p, bytes)));
        }
        Ok(())
    }

    /// 擒月炎的接触点与爆炸原点相同，伏虎冲击波与拳头直击有独立偏移。
    pub(super) fn create(
        &self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        index: u16,
    ) -> Result<()> {
        let pos = point(
            r,
            if index == 21014 {
                [59, -1, 94]
            } else {
                [60, 0, 0]
            },
        );
        let (parameter, bytes) = self.payload(r, m, index, pos);
        self.spawn(
            r,
            w,
            StationaryObjectPacket {
                owner: r.network_identity,
                identity: [u16::MAX; 2],
                index,
                parameter,
                direction: (GetDirection(&r.resources) == MovementDirection::Right).into(),
                position: pos.map(|v| v as i16),
                data: [],
            },
            bytes,
        )
    }

    /// 6E79E8 起手与第一记交替拳同侧，随后按 +39B5 取另一侧。
    pub(super) fn punch_object(ordinal: i32, limit: i32) -> u16 {
        if ordinal + 1 == limit {
            21025
        } else if ordinal == 0 || ordinal % 2 == 1 {
            21026
        } else {
            21027
        }
    }

    /// 校验接收席身份、动作、派生、受体、拳序和整份附加参数。到达时刻不依赖远端动画时钟。
    pub(in crate::jobs) fn receive<const N: usize>(
        &mut self,
        r: &CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<N>,
    ) -> Result<bool> {
        if IsMyControlObject(r)
            || r.hp.dead
            || p.owner.is_none()
            || p.owner != r.network_identity
            || !p.direction.horizontal()
            || p.direction.initial_right()
                != (GetDirection(&r.resources) == MovementDirection::Right)
        {
            return Ok(false);
        }
        let ordinal = self.run.received;
        let expected = match self.run.stage {
            Stage::Grip | Stage::Burn | Stage::Exploded if ordinal == 0 => 21014,
            Stage::Finish if ordinal == 0 => 21024,
            Stage::CrazyStart | Stage::CrazyPunch | Stage::CrazyFinish
                if ordinal < self.run.limit =>
            {
                Self::punch_object(ordinal, self.run.limit)
            }
            _ => return Ok(false),
        };
        if expected != p.index {
            return Ok(false);
        }
        let (parameter, bytes) = self.payload(r, m, p.index, p.position.map(i32::from));
        if p.parameter != parameter || p.data.as_slice() != bytes {
            return Ok(false);
        }
        self.spawn(
            r,
            w,
            StationaryObjectPacket {
                owner: p.owner,
                identity: p.identity,
                index: p.index,
                parameter,
                direction: p.direction,
                position: p.position,
                data: [],
            },
            bytes,
        )?;
        self.run.received += 1;
        Ok(true)
    }
}
