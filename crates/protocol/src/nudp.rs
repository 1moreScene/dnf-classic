//! 固定 Citris 版本 NUDPCore：可靠队列、非可靠队列及确认块；游戏正文与频道帧分离。
mod dispatch;
pub use dispatch::LocalMessages;
use crate::Reader;
use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

pub const PEER_COUNT: usize = 8;
pub const RESEND_MS: u32 = 600;
pub const FLUSH_MS: u32 = 60;
pub const MAX_PACKET: usize = 0x800;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerMessage {
    pub kind: u8,
    pub opcode: u16,
    pub body: Vec<u8>,
}
impl PeerMessage {
    /// 原 93FD00：七字节头的第三字段是正文 CRC32，正文使用 92B770 复制全局零种子后得到 0x7304 的密钥变换。
    pub fn encode(&self) -> Vec<u8> {
        let mut result = vec![self.kind];
        result.extend(self.opcode.to_le_bytes());
        result.extend(crc32(&self.body).to_le_bytes());
        result.extend(self.body.iter().map(|byte| (byte ^ 4).rotate_right(3)));
        result
    }
    /// 原 942550 先解码正文再验证 CRC；坏包不得进入 HP/MP 消费者。
    pub fn decode(raw: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(raw);
        let kind = reader.u8()?;
        let opcode = reader.u16()?;
        let crc = reader.u32()?;
        let body: Vec<_> = raw[7..]
            .iter()
            .map(|byte| byte.rotate_left(3) ^ 4)
            .collect();
        ensure!(crc32(&body) == crc, "peer message CRC differs");
        Ok(Self { kind, opcode, body })
    }
}

/// 原 B3C7F0→B3E3F0 的校验；多项式由原 CFD550/CFD570 两个常量相加，不能使用标准 zlib CRC32。
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0x4db89129 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Block {
    Ack {
        sender: u8,
        next: u32,
        count: u8,
        bits: Vec<u8>,
    },
    Data {
        reliable: bool,
        sequence: u32,
        sender: u8,
        tag: u8,
        payload: Vec<u8>,
    },
}
impl Block {
    /// 原 BE1E70/BE2280/BE1B80 的九字节数据头，ACK 采用 BE5530 的位图布局。
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut result = Vec::new();
        match self {
            Self::Ack {
                sender,
                next,
                count,
                bits,
            } => {
                ensure!(
                    *sender < PEER_COUNT as u8,
                    "ACK fields outside native bounds"
                );
                ensure!(
                    bits.len() == usize::from(*count) / 8 + 1,
                    "ACK bitmap length differs"
                );
                result.extend([0, *sender]);
                result.extend(next.to_le_bytes());
                result.push(*count);
                result.extend(bits);
            }
            Self::Data {
                reliable,
                sequence,
                sender,
                tag,
                payload,
            } => {
                ensure!(
                    *sender < PEER_COUNT as u8 && payload.len() <= MAX_PACKET,
                    "data fields outside native bounds"
                );
                result.push(if *reliable { 1 } else { 2 });
                result.extend(sequence.to_le_bytes());
                result.extend(u16::try_from(payload.len())?.to_le_bytes());
                result.extend([*sender, *tag]);
                result.extend(payload);
            }
        }
        Ok(result)
    }
    /// 完整预检每个块后再提交队列，拒绝截断头、越界长度和未知块型。
    pub fn decode_all(raw: &[u8]) -> Result<Vec<Self>> {
        let mut reader = Reader::new(raw);
        let mut consumed = 0;
        let mut result = Vec::new();
        while consumed < raw.len() {
            let block = match reader.u8()? {
                0 => {
                    let sender = reader.u8()?;
                    let next = reader.u32()?;
                    let count = reader.u8()?;
                    ensure!(
                        sender < PEER_COUNT as u8,
                        "ACK fields outside native bounds"
                    );
                    let bits = reader.take(usize::from(count) / 8 + 1)?.to_vec();
                    consumed += 8 + usize::from(count) / 8;
                    Self::Ack {
                        sender,
                        next,
                        count,
                        bits,
                    }
                }
                kind @ (1 | 2) => {
                    let sequence = reader.u32()?;
                    let length = usize::from(reader.u16()?);
                    let sender = reader.u8()?;
                    let tag = reader.u8()?;
                    ensure!(
                        sender < PEER_COUNT as u8 && length <= MAX_PACKET,
                        "data fields outside native bounds"
                    );
                    let payload = reader.take(length)?.to_vec();
                    consumed += 9 + length;
                    Self::Data {
                        reliable: kind == 1,
                        sequence,
                        sender,
                        tag,
                        payload,
                    }
                }
                _ => bail!("unrecognized NUDP block type"),
            };
            result.push(block);
        }
        reader.finish()?;
        Ok(result)
    }
}

/// 每个对端独立持有序号、待确认发送和乱序接收；删除对端同时释放全部队列。
#[derive(Clone, Default)]
pub struct NudpPeer {
    send_reliable: u32,
    send_unreliable: u32,
    receive_reliable: u32,
    receive_unreliable: u32,
    outgoing: BTreeMap<u32, Pending>,
    incoming: BTreeMap<u32, (Vec<u8>, u8)>,
    batch: Vec<u8>,
    received_any: bool,
    aggregation_limit: Option<usize>,
}
#[derive(Clone)]
struct Pending {
    payload: Vec<u8>,
    tag: u8,
    sent_ms: u32,
}
#[derive(Default)]
pub struct NUDPCore {
    pub local_slot: u8,
    peers: BTreeMap<u8, NudpPeer>,
    singles: VecDeque<(u8, Vec<u8>)>,
    aggregates: VecDeque<(u8, Vec<u8>)>,
    flushed_ms: u32,
}
impl NUDPCore {
    /// 槽位来自原场景成员顺序，不能用频道 actor_id 或账号低字节替代。
    pub fn new(local_slot: u8) -> Result<Self> {
        ensure!(
            local_slot < PEER_COUNT as u8,
            "local NUDP slot outside native bounds"
        );
        Ok(Self {
            local_slot,
            ..Self::default()
        })
    }
    /// 同槽位重新登记会重建原连接队列，旧序号不得泄漏到新对象生命周期。
    pub fn register(&mut self, slot: u8) -> Result<()> {
        ensure!(
            slot < PEER_COUNT as u8 && slot != self.local_slot,
            "invalid NUDP peer slot"
        );
        self.remove(slot);
        self.peers.insert(slot, NudpPeer::default());
        Ok(())
    }
    /// 原 9415A1→BDEE70 按本机与对端 MTU 的较小值限制聚合，BDF510 再封顶 1024。
    pub fn set_mtu(&mut self, slot: u8, mtu: u32) -> Result<()> {
        ensure!(mtu != 0, "zero peer MTU");
        let peer = self
            .peers
            .get_mut(&slot)
            .ok_or_else(|| anyhow::anyhow!("NUDP peer not registered"))?;
        peer.aggregation_limit = Some(mtu.min(1024) as usize);
        Ok(())
    }
    /// 原移除连接销毁全部可靠及非可靠队列。
    pub fn remove(&mut self, slot: u8) {
        self.peers.remove(&slot);
        self.singles.retain(|(sender, _)| *sender != slot);
        self.aggregates.retain(|(sender, _)| *sender != slot);
    }
    /// 可靠消息先加入原二字节长度的聚合缓冲；非可靠消息单独发出并使用独立序号。
    pub fn send(
        &mut self,
        slot: u8,
        message: &[u8],
        reliable: bool,
        now_ms: u32,
    ) -> Result<Vec<Vec<u8>>> {
        let peer = self
            .peers
            .get_mut(&slot)
            .ok_or_else(|| anyhow::anyhow!("NUDP peer not registered"))?;
        let limit = peer.aggregation_limit.unwrap_or(1024);
        ensure!(!message.is_empty(), "empty NUDP application message");
        ensure!(
            message.len() <= if reliable { limit } else { MAX_PACKET },
            "peer message exceeds native aggregation capacity"
        );
        if !reliable {
            let sequence = peer.send_unreliable;
            peer.send_unreliable = sequence.wrapping_add(1);
            return Ok(vec![
                Block::Data {
                    reliable: false,
                    sequence,
                    sender: self.local_slot,
                    tag: 0,
                    payload: message.to_vec(),
                }
                .encode()?,
            ]);
        }
        let mut result = Vec::new();
        if peer.batch.len() + message.len() > limit {
            result.push(peer.flush(self.local_slot, now_ms)?);
        }
        peer.batch
            .extend(u16::try_from(message.len())?.to_le_bytes());
        peer.batch.extend(message);
        Ok(result)
    }
    /// 原 BE2980：可靠乱序缓存按序交付，非可靠旧包丢弃；重复可靠包仍产生确认。
    pub fn receive(&mut self, expected_slot: u8, raw: &[u8]) -> Result<Vec<u8>> {
        let blocks = Block::decode_all(raw)?;
        ensure!(
            blocks.iter().all(|block| match block {
                Block::Ack { sender, .. } | Block::Data { sender, .. } => *sender == expected_slot,
            }),
            "NUDP source slot differs"
        );
        for block in &blocks {
            if let Block::Data {
                reliable: true,
                payload,
                ..
            } = block
            {
                let mut reader = Reader::new(payload);
                let mut used = 0;
                while used < payload.len() {
                    let length = usize::from(reader.u16()?);
                    ensure!(length != 0, "empty reliable application message");
                    reader.take(length)?;
                    used += 2 + length;
                }
                reader.finish()?;
            }
        }
        let peer = self
            .peers
            .get_mut(&expected_slot)
            .ok_or_else(|| anyhow::anyhow!("NUDP source not registered"))?;
        let mut acknowledge = false;
        for block in blocks {
            match block {
                Block::Ack {
                    next, count, bits, ..
                } => {
                    // 原 BE5530：next 之前全部确认，后面逐位确认，位顺序从最高位开始。
                    peer.outgoing.retain(|sequence, _| {
                        *sequence >= next && {
                            let offset = sequence.wrapping_sub(next);
                            offset >= u32::from(count)
                                || bits[offset as usize / 8] & (0x80 >> (offset % 8)) == 0
                        }
                    });
                }
                Block::Data {
                    reliable: true,
                    sequence,
                    tag,
                    payload,
                    ..
                } => {
                    acknowledge = true;
                    if !payload.is_empty() && sequence >= peer.receive_reliable {
                        peer.received_any = true;
                        peer.incoming.entry(sequence).or_insert((payload, tag));
                        while let Some((payload, _)) = peer.incoming.remove(&peer.receive_reliable)
                        {
                            peer.receive_reliable = peer.receive_reliable.wrapping_add(1);
                            let mut reader = Reader::new(&payload);
                            let mut consumed = 0;
                            let mut messages = Vec::new();
                            while consumed < payload.len() {
                                let length = usize::from(reader.u16()?);
                                ensure!(length != 0, "empty reliable application message");
                                messages.push(reader.take(length)?.to_vec());
                                consumed += 2 + length;
                            }
                            reader.finish()?;
                            self.aggregates
                                .extend(messages.into_iter().map(|body| (expected_slot, body)));
                        }
                    }
                }
                Block::Data {
                    reliable: false,
                    sequence,
                    payload,
                    ..
                } => {
                    if !payload.is_empty() && sequence >= peer.receive_unreliable {
                        peer.receive_unreliable = sequence.wrapping_add(1);
                        self.singles.push_back((expected_slot, payload));
                    }
                }
            }
        }
        if acknowledge && peer.received_any {
            peer.ack(self.local_slot)
        } else {
            Ok(Vec::new())
        }
    }
    /// 原 BDF010→BE24D0：严格超过六百毫秒重发最早未确认项，严格超过六十毫秒提交聚合。
    pub fn update(&mut self, now_ms: u32) -> Result<Vec<(u8, Vec<u8>)>> {
        let mut result = Vec::new();
        let flush = now_ms.wrapping_sub(self.flushed_ms) > FLUSH_MS;
        for (slot, peer) in &mut self.peers {
            if let Some((&sequence, pending)) = peer.outgoing.first_key_value()
                && pending.sent_ms.wrapping_add(RESEND_MS) < now_ms
            {
                let mut packet = if peer.received_any {
                    peer.ack(self.local_slot)?
                } else {
                    Vec::new()
                };
                packet.extend(
                    Block::Data {
                        reliable: true,
                        sequence,
                        sender: self.local_slot,
                        tag: pending.tag,
                        payload: pending.payload.clone(),
                    }
                    .encode()?,
                );
                peer.outgoing
                    .get_mut(&sequence)
                    .expect("pending packet")
                    .sent_ms = now_ms;
                result.push((*slot, packet));
            }
            if flush && !peer.batch.is_empty() {
                result.push((*slot, peer.flush(self.local_slot, now_ms)?));
            }
        }
        if flush {
            self.flushed_ms = now_ms;
        }
        Ok(result)
    }
    /// 场景消费者只领取一次原应用消息；窗口绘制没有接收和回送副作用。
    pub fn drain(&mut self) -> impl Iterator<Item = (u8, Vec<u8>)> + '_ {
        self.drain_phases().map(|(_, slot, bytes)| (slot, bytes))
    }
    /// 后台收件可比一帧快。保留单包与聚合段的来源，直到主线程取完本轮数据。
    pub(crate) fn drain_phases(&mut self) -> impl Iterator<Item = (bool, u8, Vec<u8>)> + '_ {
        // BDF0E5…BDF2C4 先取完 BE19A0 的单包，再交付 BE1A90 聚合包内各段。
        // BE19A0、BE1A90 每次从槽 0 重新查找。稳定排序保留同槽内的数据报及聚合段次序。
        for phase in [&mut self.singles,&mut self.aggregates] {
            if !phase.iter().map(|(slot,_)| *slot).is_sorted() {
                phase.make_contiguous().sort_by_key(|(slot,_)| *slot);
            }
        }
        self.singles.drain(..).map(|(slot, p)| (false, slot, p))
            .chain(self.aggregates.drain(..).map(|(slot, p)| (true, slot, p)))
    }
    /// 自动化报告真实未确认队列，不能以成功调用 send 作为对端已接收。
    pub fn pending(&self) -> usize {
        self.peers
            .values()
            .map(|peer| peer.outgoing.len() + usize::from(!peer.batch.is_empty()))
            .sum()
    }
}
impl NudpPeer {
    /// 原 BE55D0 的 next 与最多二百四十五位乱序收据；整八位边界仍保留一个尾字节。
    fn ack(&self, sender: u8) -> Result<Vec<u8>> {
        let end = self
            .incoming
            .last_key_value()
            .map_or(self.receive_reliable, |(sequence, _)| {
                sequence.saturating_add(1)
            });
        let count = end.saturating_sub(self.receive_reliable).min(245) as u8;
        let mut bits = vec![0; usize::from(count) / 8 + 1];
        for offset in 0..u32::from(count) {
            if self
                .incoming
                .contains_key(&self.receive_reliable.wrapping_add(offset))
            {
                bits[offset as usize / 8] |= 0x80 >> (offset % 8);
            }
        }
        Block::Ack {
            sender,
            next: self.receive_reliable,
            count,
            bits,
        }
        .encode()
    }
    /// 聚合正文进入可靠发送队列；新包可捎带最早未确认包，使用同一原序号。
    fn flush(&mut self, sender: u8, now_ms: u32) -> Result<Vec<u8>> {
        let sequence = self.send_reliable;
        self.send_reliable = sequence.wrapping_add(1);
        let payload = std::mem::take(&mut self.batch);
        let mut packet = if self.received_any {
            self.ack(sender)?
        } else {
            Vec::new()
        };
        packet.extend(
            Block::Data {
                reliable: true,
                sequence,
                sender,
                tag: 0,
                payload: payload.clone(),
            }
            .encode()?,
        );
        if let Some((&old_sequence, old)) = self.outgoing.first_key_value()
            && packet.len() + old.payload.len() < 1024
        {
            packet.extend(
                Block::Data {
                    reliable: true,
                    sequence: old_sequence,
                    sender,
                    tag: old.tag,
                    payload: old.payload.clone(),
                }
                .encode()?,
            );
            self.outgoing
                .get_mut(&old_sequence)
                .expect("piggyback pending")
                .sent_ms = now_ms;
        }
        self.outgoing.insert(
            sequence,
            Pending {
                payload,
                tag: 0,
                sent_ms: now_ms,
            },
        );
        Ok(packet)
    }
}

/// 按当前模拟延迟交付，缩短延迟或归零时旧消息仍然先出队。只保存游戏帧时刻和本地消息。
#[derive(Debug)]
pub struct IncomingDelay<T>(VecDeque<(u32, T)>);

impl<T> Default for IncomingDelay<T> {
    /// 无延迟时不为队列分配内存。
    fn default() -> Self {
        Self(VecDeque::new())
    }
}

impl<T> IncomingDelay<T> {
    /// 登记已通过来源或接触检查的消息，不改变消息正文。
    pub fn push(&mut self, now: u32, message: T) {
        self.0.push_back((now, message));
    }

    /// 即使本帧没有新命中也要交付到期消息。时钟按 NUDP 的 u32 环绕。
    pub fn pop_due(&mut self, now: u32, delay: u32) -> Option<T> {
        let &(at, _) = self.0.front()?;
        if now.wrapping_sub(at) < delay {
            return None;
        }
        self.0.pop_front().map(|(_, message)| message)
    }

    /// 本端待交付的消息数，用于回放检查。
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// 没有待交付消息时，零延迟通过普通接收入口直接处理。
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
