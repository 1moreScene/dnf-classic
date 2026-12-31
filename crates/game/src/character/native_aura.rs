//! 5E5770 的 CNAuraChangeStatusMaster。范围、队伍和属性仍交给公共扫描与 CNChangeStatus 消费者。
use dnf_pvf::equipment::change_status as stat;
use super::equipment_effects::{AuraActor, CNRDAuraModule};
use dnf_pvf::equipment::{ChangeStatus, ItemAura};

/// 5E5090 按附加来源去重；不同主人各有一份 CNChangeStatus，不能按能力编号合并来源。
pub struct CNAuraChangeStatusMaster {
    module: CNRDAuraModule,
    changes: Vec<ChangeStatus>,
    owner_only: bool,
}

impl CNAuraChangeStatusMaster {
    /// 5E5770 保存原半径和完整属性组；5E4E90(0,0) 指定不同队伍的活动对象。
    pub fn enemies(radius: i32, changes: Vec<ChangeStatus>) -> Self {
        Self::new(radius, changes)
    }

    /// 5E5770 的通用构造器。类别、队伍和来源筛选由各自的虚表处理。
    pub(crate) fn new(radius: i32, changes: Vec<ChangeStatus>) -> Self {
        Self {
            module: CNRDAuraModule::new(
                ItemAura {
                    radius,
                    change: changes.first().cloned().unwrap_or(crate::global::status::CreateChangeStatus(
                        stat::STRENGTH,
                        false,
                        0.,
                    )),
                },
                None,
                None,
            ),
            changes,
            owner_only:false,
        }
    }

    /// 5E4A70 的 +4C4 为零时仅接受本体。半径、死亡门和扫描时钟沿用公共模块。
    pub fn owner(radius:i32, changes:Vec<ChangeStatus>)->Self {
        Self{owner_only:true,..Self::enemies(radius,changes)}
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
        if self.owner_only {
            self.module.scan_relation(now, owner, std::slice::from_ref(&owner), 500, false);
        } else {
            self.module.scan_relation(now, owner, actors, 500, true);
        }
        self.collect(out);
    }

    /// 5E4C10 按目标的类别筛选；目标特效由原进入事件触发，不对持续中的成员重复发射。
    pub(crate) fn advance_selected(&mut self, now:i32, source:[i32;3], actors:impl Iterator<Item=AuraActor>, entered:impl FnMut(AuraActor)) {
        self.module.scan_selected(now,source,actors,500,entered);
    }

    /// 550997 过门只清除旧世界的目标编号，不重建来源的技能参数或持续时间。
    pub(crate) fn reset_members(&mut self) {
        self.module.reset_members();
    }

    /// 5E5399 和 863509 共享整组内容比较，已进入范围的目标不另挂同一组。
    pub(crate) fn supplies(&self,target:[u16;2],changes:&[ChangeStatus])->bool {
        self.module.members.contains(&target) && self.changes==changes
    }

    /// 5E5260 将同一份属性组交给每位受体的 CNChangeStatus。
    pub(crate) fn collect(&self,out:&mut Vec<([u16;2],ChangeStatus)>) {
        out.extend(self.module.members.iter().flat_map(|&id| {
            self.changes.iter().cloned().map(move |change| (id, change))
        }));
    }
}
