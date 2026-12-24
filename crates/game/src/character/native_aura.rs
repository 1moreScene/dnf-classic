//! 5E5770 的 CNAuraChangeStatusMaster。范围、队伍和属性仍交给公共扫描与 CNChangeStatus 消费者。
use super::equipment_effects::{AuraActor, CNRDAuraModule};
use dnf_pvf::equipment::{ChangeStatus, ItemAura};

/// 5E5090 按附加来源去重；不同主人各有一份 CNChangeStatus，不能按能力编号合并来源。
pub struct CNAuraChangeStatusMaster {
    module: CNRDAuraModule,
    changes: Vec<ChangeStatus>,
}

impl CNAuraChangeStatusMaster {
    /// 5E5770 保存原半径和完整属性组；5E4E90(0,0) 指定不同队伍的活动对象。
    pub fn enemies(radius: i32, changes: Vec<ChangeStatus>) -> Self {
        Self {
            module: CNRDAuraModule::new(
                ItemAura {
                    radius,
                    change: changes.first().cloned().unwrap_or(ChangeStatus {
                        kind: 0,
                        value: 0.,
                        percent: false,
                    }),
                },
                None,
                None,
            ),
            changes,
        }
    }

    /// 578430 每五百毫秒复查范围；577FF0 在主人消失时撤销全部成员，不发送额外的命中或生命包。
    pub fn advance(
        &mut self,
        now: i32,
        owner: AuraActor,
        actors: &[AuraActor],
        out: &mut Vec<([u16; 2], ChangeStatus)>,
    ) {
        if owner.excluded {
            self.module.members.clear();
            return;
        }
        self.module.scan_relation(now, owner, actors, 500, true);
        out.extend(self.module.members.iter().flat_map(|&id| {
            self.changes.iter().cloned().map(move |change| (id, change))
        }));
    }
}
