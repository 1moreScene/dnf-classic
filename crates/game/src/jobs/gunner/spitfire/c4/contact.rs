//! 一次身体接触对应一次受体选择。观察席匹配 15h，交付后的实例归 ObjectWorld。
use super::*;
use crate::combat::target_kind::BodyTarget;
use crate::global::object::{GetDirection, IsMyControlObject};
use crate::global::skill::{GetIntData, GetLevelData, GetPower};

impl Remote {
    /// 70AA78 和 944FEC 都在安装参数后按本席受体位置绑定。使用登记时的对象，避免重复搜索。
    fn attach(
        definition: &Arc<ObjectDefinition>,
        w: &mut ObjectWorld,
        creation: Creation,
        key: Key,
        at: [i32; 3],
        now: i32,
        controlling: bool,
    ) -> Result<()> {
        crate::global::projectile::SendCreatePassiveObjectPacket(
            w,
            definition.clone(),
            creation.head,
            creation.data,
            now,
            controlling,
            |object, bytes| {
                object.apply_creator_data(bytes, controlling)?;
                object.attach_c4(key, at)
            },
        )?;
        Ok(())
    }

    /// 按角色身体命中时的目标身份和技能快照核对，观察席只安装一次。
    pub(in crate::jobs::gunner::spitfire) fn receive(
        &mut self,
        w: &mut ObjectWorld,
        p: StationaryObjectPacket<0>,
        data: &[u8],
        now: i32,
    ) -> Result<bool> {
        let Some(inventory) = &mut self.inventory else {
            return Ok(false);
        };
        let Some((e, key, at)) = &inventory.expected else {
            return Ok(false);
        };
        if !matches!(p.direction, ObjectDirection::Left | ObjectDirection::Right) {
            return Ok(false);
        }
        // 方向由控制席随机确定，错误包不能改写上次命中时的待收资料。
        let mut candidate = p.clone();
        candidate.direction = e.head.direction;
        if !e.accepts(&candidate, data) {
            return Ok(false);
        }
        // 944FC0 先写 15h 的绝对位置，944FEC 再以本席受体的三轴位置建立跟随。
        let (key, at) = (*key, *at);
        Self::attach(
            &self.definition,
            w,
            Creation {
                head: p,
                data: data.to_vec(),
            },
            key,
            at,
            now,
            false,
        )?;
        inventory.expected = None;
        Ok(true)
    }
    /// 70A807、70A93D…70AAC4 在攻击方阶段只绑定首个合格受体。
    #[allow(non_snake_case)]
    pub(in crate::jobs::gunner::spitfire) fn onAttack_C4Remote(
        &mut self,
        r: &mut CharacterRuntime,
        m: &mut SkillModifierChain,
        w: &mut ObjectWorld,
        target: impl FnOnce() -> Option<BodyTarget>,
        contact: crate::collision::CollisionBox,
        stuck: bool,
    ) -> Result<()> {
        let Some(inventory) = &mut self.inventory else {
            return Ok(());
        };
        if stuck || self.phase != Throw::InFlight {
            return Ok(());
        }
        let Some(BodyTarget {
            key,
            at,
            height,
            kind,
            armor,
        }) = target()
        else {
            return Ok(());
        };
        let target = match key {
            Key::Character(id) | Key::Monster(id) => id,
            _ => return Ok(()),
        };
        let s = GetSkill(&r.skills, C4).context("missing C4 skill")?;
        let count = w
            .instances
            .iter()
            .filter(|o| o.c4_target() == Some(target))
            .count();
        if count as i32 >= GetIntData(s, StaticColumn::LimitPerTarget as i32, Some(m)) {
            return Ok(());
        }
        let rate = kind.slow_rate_with(armor, |i| {
            GetIntData(s, StaticColumn::FirstSlowRate as i32 + i as i32, Some(m)) as f32 * 0.01
        });
        let mut data = Vec::with_capacity(dnf_protocol::peer::C4_DATA_SIZE);
        for id in [target[1], target[0]] {
            data.extend(id.to_le_bytes());
        }
        let blast = GetLevelData(s, LevelColumn::BlastPercent as i32, s.level, Some(m));
        data.extend((blast as u16).to_le_bytes());
        for column in [LevelColumn::MoveSlow, LevelColumn::AttackSlow] {
            data.extend(
                (crate::numeric::truncate_i32(
                    GetLevelData(s, column as i32, s.level, Some(m)) as f64 * rate as f64,
                ) as u16)
                    .to_le_bytes(),
            );
        }
        const OFFSETS: [[i32; 2]; 4] = [[0, -8], [10, 4], [-3, -2], [1, 3]];
        let [dx, dz] = OFFSETS[count % OFFSETS.len()];
        let pos = [at[0] + dx, at[1] + 1, at[2] + height / 2 - dz];
        let dir = (IsMyControlObject(r) && r.damage.random_value() % 2 != 0).into();
        let p = Creation::new(
            r,
            OBJECT,
            GetPower(s, LevelColumn::FixedDamage as i32, Some(m)),
            pos,
            dir,
            data,
        );
        if IsMyControlObject(r) {
            if w.permits_creation(p.head.owner.map(Key::Character), self.definition.index) {
                Self::attach(&self.definition, w, p, key, at, r.resources.now_ms, true)?;
            }
        } else {
            inventory.expected = Some((p, key, at));
        }
        // 70AB3C…70ABA4：命中图形只在登记时引用受体，独立播放，不跟随炸弹。
        let [x, _, z] = contact.center();
        w.effects.push(self.hit.referenced(
            r.resources.now_ms,
            [x, at[1], z],
            GetDirection(&r.resources) == Direction::Right,
            Some(GraphicReference {
                object: GraphicObject::Network(target),
                before: false,
            }),
        )?);
        self.phase = Throw::Attached;
        Ok(())
    }
}
