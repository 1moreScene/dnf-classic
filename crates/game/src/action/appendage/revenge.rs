//! 86FFB0、872AB0、6C1FD0。受体拥有附加时钟，临时攻击由同一受体的控制端发起。
use dnf_protocol::peer::StatusObjectPacket;

#[derive(Default)]
pub(crate) struct CNCosmoFiendRevengeAppendage {
    started: Option<i32>,
    last: u32,
    outgoing: Option<StatusObjectPacket>,
    expected: Option<StatusObjectPacket>,
}

impl CNCosmoFiendRevengeAppendage {
    /// 75BE6A 查询有效附加期间，待发送的创建包不延长已结束的持续时间。
    pub(super) fn attached(&self) -> bool {
        self.started.is_some()
    }

    /// 首次构造清零 +A0；已存在的同类仅重启持续时间，保留上次触发值。
    pub(crate) fn attach(&mut self, now: i32) {
        self.expire(now);
        if self.started.is_none() {
            self.last = 0;
        }
        self.started = Some(now);
    }

    /// 6C2460 到达原期限立即失效，不能等待下一次攻击再重置。
    pub(super) fn expire(&mut self, now: i32) {
        if self
            .started
            .is_some_and(|at| now.wrapping_sub(at) as u32 >= 15000)
        {
            self.started = None;
        }
    }

    /// 6C1FD0 比较的是 +1A0 的登记编号，不是共用构造器的其它别名。
    pub(crate) fn eligible(&self, now: i32, index: u16, stuck: bool) -> bool {
        !stuck
            && index == 0x41a
            && self.started.is_some_and(|start| {
                let elapsed = now.wrapping_sub(start) as u32;
                elapsed < 15000 && elapsed > self.last.wrapping_add(1000)
            })
    }

    /// 6BE920 的接触框在受体半高，物件本身在原点，无受击反应。
    pub(crate) fn record(
        &mut self,
        now: i32,
        local: bool,
        owner: [u16; 2],
        target: [u16; 2],
        damage: i32,
        [x, y, z]: [i32; 3],
        height: i32,
    ) {
        let p = StatusObjectPacket {
            index: crate::character::active_status::StatusAttack::REVENGE,
            owner: Some(owner),
            identity: [u16::MAX; 2],
            parameter: damage,
            keep_damage_reaction: false,
            position: [0; 3],
            target,
            contact: [
                x as i16,
                y as i16,
                z.wrapping_add(height / 2) as i16,
                0,
                0,
                0,
            ],
        };
        if local {
            self.last = now.wrapping_sub(self.started.unwrap()) as u32;
            self.outgoing = Some(p);
        } else {
            self.expected = Some(p);
        }
    }

    /// 观察端只验收已收到的成功 13 对应的目标、归属、伤害与接触数据，不从网络创建附加。
    pub(crate) fn accept(&mut self, p: &StatusObjectPacket) -> bool {
        let Some(expected) = &self.expected else {
            return false;
        };
        let mut received = p.clone();
        received.identity = expected.identity;
        if &received != expected {
            return false;
        }
        self.expected = None;
        true
    }
}

impl super::Appendages {
    /// 每次 946C70 产生的消息只出队一次，调用方再从所在席位分配物件 UID。
    pub fn take_revenge(&mut self) -> Option<StatusObjectPacket> {
        self.revenge.outgoing.take()
    }
}
