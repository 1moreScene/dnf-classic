//! 79C8C6 设置跳跃攻击属性，7855BF 登记命中的目标，7877CA 跟踪其首次有效着地。
use crate::global::object::IsMyControlObject;
use super::*;
use crate::passive_object::StationaryCreation;

pub(crate) type Landing=crate::character::landing::Landing<i32>;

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
        if !IsMyControlObject(r) {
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
