/// 独立验证附层消费者时保留原 OBJ，只让测试显式提交状态帧，避免工厂同时推进计时器。
pub(super) fn fixture(pvf: &Archive, index: u32, right: bool) -> Result<PassiveObject> {
    use crate::passive_object::{ObjectDefinition, ObjectWorld, factory::Class};
    let mut d = ObjectDefinition::load(pvf, index)?;
    d.class = Class::Generic;
    let mut world = ObjectWorld::default();
    world.create_at_level(Arc::new(d), [500., 300., 60.], right, 0, 1)?;
    Ok(world.instances.remove(0))
}
