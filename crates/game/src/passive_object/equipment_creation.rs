//! 4FA8F0 的发射时刻允许穿戴和技能等级变化。频道穿戴与房间 15h 独立交付。
//! 动作内保存同次穿戴的完整参数。正常收招只转交已收到的原始创建，未使用的出手资格立即失效。
use crate::global::object::IsMyControlObject;
use super::ObjectWorld;
use crate::character::runtime::CharacterRuntime;
use dnf_protocol::peer::{
    ParticleMovement, PassiveObjectPacket, StationaryObjectPacket, passive_network,
};

/// 944CEC 的来源、物件身份和由创建者传入的参数。两种位置均由控制席量化。
pub(crate) trait CreationPacket: PartialEq {
    /// 返回原始归属和网络身份。无归属无权使用角色的出手记录。
    fn identities(&self) -> (Option<[u16; 2]>, [u16; 2]);
    /// 按原包类型完整比较技能和运动。定点物件的变长附加区在外层先检查。
    fn matches(&self, expected: &Self) -> bool;

    /// 原创建者与房间身份必须在登记和重验时同时有效。
    fn available(&self, r: &CharacterRuntime, w: &ObjectWorld, seat: u8) -> bool {
        let (owner, id) = self.identities();
        !IsMyControlObject(r)
            && !r.hp.dead
            && owner.is_some()
            && r.network_identity == owner
            && id[0] == passive_network(seat)
            && id[1] != u16::MAX
            && !w.instances.iter().any(|o| o.network_identity() == Some(id))
    }

    /// 定点剑气只依赖本次技能等级，投掷原件另有整组穿戴字段。
    fn waiting_for_item(&self, _sample: &Self) -> bool {
        false
    }
}

impl CreationPacket for PassiveObjectPacket<ParticleMovement> {
    /// 移动物件以 15h 的第一来源为施法者。
    fn identities(&self) -> (Option<[u16; 2]>, [u16; 2]) {
        (Some(self.owner), self.identity)
    }
    /// PTL、第二来源和整个附加区参与比较。
    fn matches(&self, expected: &Self) -> bool {
        self.matches_creation(expected)
    }

    /// 巨旋风前三个 WORD 属于飞行参数，其后才是原件和强化信息。
    fn waiting_for_item(&self, sample: &Self) -> bool {
        self.data.get(6..) != sample.data.get(6..)
    }
}
impl CreationPacket for StationaryObjectPacket<0> {
    /// 定点物件须保留可选来源的原义。
    fn identities(&self) -> (Option<[u16; 2]>, [u16; 2]) {
        (self.owner, self.identity)
    }
    /// 不以接收端当前坐标替代创建端的原始落点。
    fn matches(&self, expected: &Self) -> bool {
        self.matches_creation(expected)
    }
}

/// 收招前已收到、正等频道穿戴的 15h。只重验这一份正文，不再接受新编号、重发或新动作的蓄气。
pub(crate) struct Released<P> {
    pub(crate) packet: P,
    pub(crate) at: i32,
    worn: P,
    seat: u8,
}

impl<P: CreationPacket> Released<P> {
    /// 以原创建者和场景号复核，17h、换房、角色失效或同号物件占用都不得补建。
    pub(crate) fn valid(&self, r: &CharacterRuntime, w: &ObjectWorld) -> bool {
        self.packet.available(r, w, self.seat)
    }

    /// 与动作内的确认使用相同规则，已确认原件却不符合整包的旧通知必须释放编号。
    pub(crate) fn retry(&mut self, sample: P) -> bool {
        if self.worn.matches(&sample) {
            return true;
        }
        let wait = self.packet.waiting_for_item(&sample);
        self.worn = sample;
        wait
    }
}

/// 一次出手同时至多保留一个待核实的身份。元数据和报文共同保存，供原件外观等消费者使用。
pub(crate) struct EquipmentCreation<P, M = ()> {
    worn: (P, M),
    samples: Vec<(P, M)>,
    pending: Option<(P, u8, i32)>,
}

impl<P: CreationPacket, M: Copy> EquipmentCreation<P, M> {
    /// 05h 进入实际发射动作时，首组参数可能就是观察者尚未过发射帧前的旧装备。
    pub(crate) fn new(first: (P, M)) -> Self {
        Self {
            worn: first,
            samples: vec![],
            pending: None,
        }
    }

    /// 只在装备安装完成或动作到达发射帧后登记。重复通知和纯位置变化不增加记录。
    pub(crate) fn remember(&mut self, sample: (P, M)) {
        if self.worn.0.identities().0 == sample.0.identities().0
            && !self.samples.iter().any(|(p, _)| p.matches(&sample.0))
        {
            self.samples.push(sample);
        }
    }

    /// 出手归属不能跨越角色身份变更或控制席交接。失效的记录不能在身份恢复后继续使用。
    pub(crate) fn belongs_to(&self, r: &CharacterRuntime) -> bool {
        !IsMyControlObject(r)
            && !r.hp.dead
            && r.network_identity.is_some()
            && r.network_identity == self.worn.0.identities().0
    }

    /// 首次收包和穿戴重验使用同一控制权、房间角色、网络域和物件占用检查。
    pub(crate) fn authorized(
        &self,
        r: &CharacterRuntime,
        w: &ObjectWorld,
        p: &P,
        seat: u8,
    ) -> bool {
        self.belongs_to(r)
            && p.available(r, w, seat)
            && self
                .pending_identity()
                .is_none_or(|saved| saved == p.identities().1)
    }

    /// 当前实际值和同一出手的已确认值分别整包比较，命中后带回同一时刻的外观参数。
    pub(crate) fn resolve(&self, p: &P, current: &(P, M)) -> Option<M> {
        std::iter::once(current)
            .chain(self.samples.iter().rev())
            .find_map(|(saved, meta)| p.matches(saved).then_some(*meta))
    }

    /// 先到的消息仅暂占原身份。重复报文不重置时刻，其他编号不能挤掉原来的待确认消息。
    pub(crate) fn wait(&mut self, p: P, seat: u8, now: i32) {
        if self.pending.as_ref().is_none_or(|(old, old_seat, _)| {
            seat == *old_seat && p.identities() == old.identities() && p != *old
        }) {
            self.pending = Some((p, seat, now));
        }
    }

    /// 房间的重复编号检查也包括尚未生成的物件。
    pub(crate) fn pending_identity(&self) -> Option<[u16; 2]> {
        Some(self.pending.as_ref()?.0.identities().1)
    }

    /// 只有已经预留身份的通知才能离开角色动作，历史样本随原出手结束而释放。
    pub(crate) fn release(self) -> Option<Released<P>> {
        let (packet, seat, at) = self.pending?;
        Some(Released {
            packet,
            seat,
            at,
            worn: self.worn.0,
        })
    }

    /// 穿戴确认时只重验此前收到的原包。失效的身份和未经证实的参数不会直接进入工厂。
    pub(crate) fn take_pending(&mut self) -> Option<(P, u8, i32)> {
        self.pending.take()
    }

    /// 频道确认后再检查当前房间和整组参数。无关的穿戴通知不撤销等待其他原件的物件。
    pub(crate) fn confirm(
        &mut self,
        r: &CharacterRuntime,
        w: &ObjectWorld,
        sample: (P, M),
    ) -> Option<(P, M, i32)> {
        let pending = self.take_pending();
        let unchanged = self.worn.0.matches(&sample.0);
        let result = pending.and_then(|(p, seat, now)| {
            if !self.authorized(r, w, &p, seat) {
                return None;
            }
            if p.matches(&sample.0) {
                return Some((p, sample.1, now));
            }
            if unchanged || p.waiting_for_item(&sample.0) {
                self.wait(p, seat, now);
            }
            None
        });
        // 松手时的技能值不代表发射值。只有确认本次确实换过装备，才能回看换装前的整组参数。
        if !unchanged && self.worn.0.identities().0 == sample.0.identities().0 {
            let previous = std::mem::replace(&mut self.worn, sample);
            self.remember(previous);
        }
        result
    }
}
