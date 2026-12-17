//! 79C8C6 设置跳跃攻击属性，7855BF 登记命中的目标，7877CA 跟踪其首次有效着地。
use super::*;
use crate::passive_object::StationaryCreation;

/// 只保留这次跳跃攻击命中的对象，禁止按范围搜索附近的其他倒地目标。
#[derive(Default)]
pub(crate) struct Landing {
    pub(super) power: Option<i32>,
    started: Option<i32>,
    targets: BTreeMap<[u16; 2], bool>,
}

impl Landing {
    /// 7855BF 真实命中才开始计时。已经在空中的目标必须先离开原有着地阶段。
    pub(crate) fn contact(&mut self, target: [u16; 2], landed: bool, height: i32, now: i32) {
        if self.power.is_some() {
            self.targets.insert(target, !landed || height <= 0);
            self.started.get_or_insert(now);
        }
    }
    /// 781C40 的超时和就绪位由目标的状态驱动。整次跳跃攻击最多生成一枚。
    fn check(&mut self, target: [u16; 2], landed: bool, now: i32) -> Option<i32> {
        if now.wrapping_sub(self.started?) >= 2000 {
            *self = Self::default();
            return None;
        }
        let ready = self.targets.get_mut(&target)?;
        if !landed {
            *ready = true;
            return None;
        }
        if !*ready {
            return None;
        }
        std::mem::take(self).power
    }
}

impl Techniques {
    /// 781CD3 使用目标的坐标和网络身份，方向保持 4，不按发起者位置二次偏移。
    pub(crate) fn landing(
        &mut self,
        r: &CharacterRuntime,
        world: &mut ObjectWorld,
        target: [u16; 2],
        position: [i32; 3],
        landed: bool,
        now: i32,
    ) -> Result<()> {
        let Some(parameter) = self.landing.check(target, landed, now) else {
            return Ok(());
        };
        if !r.controlling {
            return Ok(());
        }
        let definition = self
            .objects
            .get(&20059)
            .context("missing blunt impact")?
            .clone();
        let direction = ObjectDirection::Neutral;
        let id = world.create_at_level(
            definition,
            [position[0] as f32, position[1] as f32, 0.],
            direction.initial_right(),
            now,
            parameter,
        )?;
        let o = world
            .instances
            .iter_mut()
            .find(|o| o.id == id)
            .context("missing blunt impact instance")?;
        let [a, b] = target[0].to_le_bytes();
        let [c, d] = target[1].to_le_bytes();
        let data = [a, b, c, d];
        o.apply_creation_data(&data)?;
        if let Some(owner) = r.network_identity {
            o.stationary_creation = Some(Box::new(StationaryCreation::Target(
                StationaryObjectPacket {
                    identity: o.local_identity(),
                    owner: Some(owner),
                    index: 20059,
                    parameter,
                    direction,
                    position: [position[0] as i16, position[1] as i16, 0],
                    data,
                },
            )));
        }
        Ok(())
    }
}
