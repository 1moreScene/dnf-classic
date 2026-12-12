//! Citris 2009 角色会话协议；客户端与服务端共用有界字节读取及线帧编解码。
use aes::{
    Aes128,
    cipher::{BlockDecrypt, BlockEncrypt, KeyInit, generic_array::GenericArray},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
pub mod peer;
pub mod town;
use std::{
    io::{Read, Write},
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

pub const MAX_FRAME: usize = 4 * 1024 * 1024;
pub const LOGIN: u16 = 1;
pub const USERINFO: u16 = 2;
pub const SELECT: u16 = 4;
pub const CREATE: u16 = 5;
pub const DELETE: u16 = 6;
pub const RETURN: u16 = 7;
pub const MAX_CHARACTERS: usize = 16;
/// 重写项目使用独立端口，避免占用本机 Citris 启动器的 17002。
pub const DEFAULT_SERVER: &str = "127.0.0.1:18002";

#[derive(Debug)]
pub struct Rejected {
    pub opcode: u16,
    pub code: u8,
}
impl std::fmt::Display for Rejected {
    /// 为日志保留原始命令和错误码，不丢失协议诊断。
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            output,
            "server rejected command {}: error {}",
            self.opcode, self.code
        )
    }
}
impl std::error::Error for Rejected {}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Appearance {
    pub slot: u8,
    pub item: u32,
    pub attribute: u8,
    pub look: u32,
    pub enchant: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Character {
    pub slot: u16,
    pub name: String,
    pub job: u8,
    pub growth: u8,
    pub level: u8,
    pub pvp_grade: u8,
    pub appearance: Vec<Appearance>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Frame {
    pub kind: u8,
    pub opcode: u16,
    pub body: Vec<u8>,
}

pub struct Reader<'a> {
    body: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    /// 创建不复制正文的有界字段读取器。
    pub fn new(body: &'a [u8]) -> Self {
        Self { body, at: 0 }
    }
    /// 读取指定长度，溢出或截断时保持失败。
    pub fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(length)
            .context("packet length overflow")?;
        ensure!(end <= self.body.len(), "truncated packet field");
        let result = &self.body[self.at..end];
        self.at = end;
        Ok(result)
    }
    /// 读取无符号单字节字段。
    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    /// 读取小端双字节字段。
    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    /// 读取小端四字节字段。
    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    /// 读取带四字节长度的字符串，分配前核对长度上限。
    pub fn string(&mut self, maximum: usize) -> Result<String> {
        let length = self.u32()? as usize;
        ensure!(length <= maximum, "wire string exceeds limit");
        decode_text(self.take(length)?)
    }
    /// 验证包体恰好消耗完毕。
    pub fn finish(&self) -> Result<()> {
        ensure!(self.at == self.body.len(), "packet trailing bytes");
        Ok(())
    }
    /// 验证命令剩余部分仅为 AES 块对齐的零填充。
    pub fn padding(&self) -> Result<()> {
        ensure!(
            self.body.len() == self.at || self.body.len() == self.at.div_ceil(16) * 16,
            "invalid command padding length"
        );
        ensure!(
            self.body[self.at..].iter().all(|b| *b == 0),
            "nonzero command padding"
        );
        Ok(())
    }
}

/// 读取中文客户端的 UTF-8 或 GBK 正文，不插入替代字符或接受内嵌终止符。
pub fn decode_text(raw: &[u8]) -> Result<String> {
    ensure!(!raw.contains(&0), "NUL in wire string");
    if let Ok(text) = std::str::from_utf8(raw) {
        return Ok(text.into());
    }
    Ok(encoding_rs::GBK
        .decode_without_bom_handling_and_without_replacement(raw)
        .context("invalid client text")?
        .into_owned())
}

/// 按本机中文客户端代码页编码角色名，返回实际协议字节数。
pub fn name_bytes(text: &str) -> Result<Vec<u8>> {
    ensure!(
        !text.is_empty() && !text.chars().any(char::is_control),
        "invalid character name"
    );
    let (raw, _, failed) = encoding_rs::GBK.encode(text);
    ensure!(
        !failed && raw.len() <= 29,
        "character name exceeds 29 GBK bytes or is not representable"
    );
    Ok(raw.into_owned())
}

/// 写入带四字节长度的原始字符串。
pub fn put_string(output: &mut Vec<u8>, raw: &[u8]) {
    output.extend_from_slice(&(raw.len() as u32).to_le_bytes());
    output.extend_from_slice(raw);
}

/// 复现固定客户端第零个 AES-ECB 会话密钥的静态表派生结果。
fn cipher() -> Aes128 {
    Aes128::new(GenericArray::from_slice(&[
        55, 58, 59, 58, 55, 56, 54, 55, 53, 59, 53, 49, 59, 51, 56, 53,
    ]))
}

/// 接收固定长度头和有界正文，避免 TCP 分片改变消息边界。
fn read_raw(reader: &mut impl Read, client: bool) -> Result<(Frame, u16)> {
    let mut header = vec![0; if client { 13 } else { 7 }];
    reader.read_exact(&mut header)?;
    ensure!(header[0] <= 1, "invalid frame kind");
    let size = u32::from_le_bytes(header[3..7].try_into()?) as usize;
    ensure!(
        (header.len()..=MAX_FRAME).contains(&size),
        "frame size outside bounds"
    );
    let mut body = vec![0; size - header.len()];
    reader.read_exact(&mut body)?;
    let sequence = if client {
        u16::from_le_bytes(header[11..13].try_into()?)
    } else {
        0
    };
    if client {
        ensure!(
            header[0] == 1 && header[7..11] == [0; 4] && body.len().is_multiple_of(16),
            "invalid client command"
        );
        for block in body.as_chunks_mut::<16>().0 {
            cipher().decrypt_block(GenericArray::from_mut_slice(block));
        }
    } else {
        for byte in &mut body {
            *byte = byte.rotate_left(6) ^ 0xb5;
        }
        if header[0] == 0 {
            ensure!(
                body.len() >= 4 && body[body.len() - 4..] == [0; 4],
                "notification slack missing"
            );
            body.truncate(body.len() - 4);
        }
    }
    Ok((
        Frame {
            kind: header[0],
            opcode: u16::from_le_bytes(header[1..3].try_into()?),
            body,
        },
        sequence,
    ))
}

/// 接收 AES 加密的十三字节头客户端命令。
pub fn read_command(reader: &mut impl Read) -> Result<(Frame, u16)> {
    read_raw(reader, true)
}
/// 接收七字节头和旋转异或正文的服务端帧。
pub fn read_server(reader: &mut impl Read) -> Result<Frame> {
    Ok(read_raw(reader, false)?.0)
}

/// 写出客户端命令，正文使用零填充 AES-128-ECB。
pub fn write_command(
    writer: &mut impl Write,
    opcode: u16,
    sequence: u16,
    body: &[u8],
) -> Result<()> {
    ensure!(body.len() <= MAX_FRAME - 29, "command too large");
    let mut encrypted = body.to_vec();
    encrypted.resize(body.len().div_ceil(16) * 16, 0);
    for block in encrypted.as_chunks_mut::<16>().0 {
        cipher().encrypt_block(GenericArray::from_mut_slice(block));
    }
    let mut raw = vec![1];
    raw.extend_from_slice(&opcode.to_le_bytes());
    raw.extend_from_slice(&((13 + encrypted.len()) as u32).to_le_bytes());
    raw.extend_from_slice(&[0; 4]);
    raw.extend_from_slice(&sequence.to_le_bytes());
    raw.extend_from_slice(&encrypted);
    writer.write_all(&raw)?;
    Ok(())
}

/// 写出服务端帧，通知固定保留四字节零尾部。
pub fn write_server(writer: &mut impl Write, frame: &Frame) -> Result<()> {
    ensure!(
        frame.kind <= 1 && frame.body.len() < MAX_FRAME - 11,
        "invalid server frame"
    );
    let mut body = frame.body.clone();
    if frame.kind == 0 {
        body.extend_from_slice(&[0; 4]);
    }
    for byte in &mut body {
        *byte = (*byte ^ 0xb5).rotate_right(6);
    }
    let mut raw = vec![frame.kind];
    raw.extend_from_slice(&frame.opcode.to_le_bytes());
    raw.extend_from_slice(&((7 + body.len()) as u32).to_le_bytes());
    raw.extend_from_slice(&body);
    writer.write_all(&raw)?;
    Ok(())
}

/// 编码 Citris2009 前端 USERINFO 子类型 2 的角色列表。
pub fn roster_body(characters: &[Character]) -> Result<Vec<u8>> {
    ensure!(
        characters.len() <= MAX_CHARACTERS,
        "roster exceeds capacity"
    );
    let mut out = vec![2];
    out.extend_from_slice(&(characters.len() as u16).to_le_bytes());
    for c in characters {
        out.extend_from_slice(&c.slot.to_le_bytes());
        put_string(&mut out, &name_bytes(&c.name)?);
        out.extend_from_slice(&[c.job, c.growth, c.level, c.pvp_grade, 0]);
        ensure!(c.appearance.len() <= 23, "too many appearance rows");
        out.push(c.appearance.len() as u8);
        for a in &c.appearance {
            out.push(a.slot);
            out.extend_from_slice(&a.item.to_le_bytes());
            out.push(a.attribute);
            out.extend_from_slice(&a.look.to_le_bytes());
            out.extend_from_slice(&a.enchant.to_le_bytes());
        }
        out.extend_from_slice(&[0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    }
    Ok(out)
}

/// 解析角色列表的实际字段及外观记录，拒绝重复槽位或越界职业。
pub fn parse_roster(body: &[u8]) -> Result<Vec<Character>> {
    let mut r = Reader::new(body);
    ensure!(r.u8()? == 2, "not a character roster");
    let count = r.u16()? as usize;
    ensure!(count <= MAX_CHARACTERS, "roster exceeds capacity");
    let mut result: Vec<Character> = Vec::new();
    for _ in 0..count {
        let slot = r.u16()?;
        ensure!(
            slot < 16 && !result.iter().any(|c| c.slot == slot),
            "invalid roster slot"
        );
        let name = r.string(29)?;
        let job = r.u8()?;
        ensure!(job <= 5, "invalid roster job");
        let growth = r.u8()?;
        let level = r.u8()?;
        let pvp_grade = r.u8()?;
        r.u8()?;
        let appearance_count = r.u8()?;
        ensure!(appearance_count <= 23, "invalid appearance count");
        let mut appearance = Vec::new();
        for _ in 0..appearance_count {
            appearance.push(Appearance {
                slot: r.u8()?,
                item: r.u32()?,
                attribute: r.u8()?,
                look: r.u32()?,
                enchant: r.u32()?,
            });
        }
        r.take(12)?;
        result.push(Character {
            slot,
            name,
            job,
            growth,
            level,
            pvp_grade,
            appearance,
        });
    }
    r.finish()?;
    Ok(result)
}

/// 按参考前端的默认外观表构造鬼剑士初始六条外观记录。
pub fn swordman_appearance() -> Vec<Appearance> {
    [
        (1, 39400),
        (4, 40600),
        (5, 41000),
        (7, 41800),
        (8, 42200),
        (9, 27000),
    ]
    .into_iter()
    .map(|(slot, item)| Appearance {
        slot,
        item,
        attribute: 0,
        look: 0,
        enchant: 0,
    })
    .collect()
}

pub struct Client {
    stream: TcpStream,
    sequence: u16,
}
impl Client {
    /// 连接频道并完成已验证的前端握手、凭据认证和角色列表请求。
    pub fn connect(address: &str, account: &str, password: &str) -> Result<(Self, Vec<Character>)> {
        let socket = address
            .to_socket_addrs()?
            .next()
            .context("server address missing")?;
        let stream = TcpStream::connect_timeout(&socket, Duration::from_secs(5))?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        let mut this = Self {
            stream,
            sequence: 0,
        };
        this.wait(0, 1)?;
        this.wait(0, 0)?;
        this.send(0, &[])?;
        ensure!(
            !account.is_empty() && account.len() <= 64 && password.len() <= 128,
            "credential length outside bounds"
        );
        let mut body = vec![0, 0];
        put_string(&mut body, account.as_bytes());
        put_string(&mut body, password.as_bytes());
        this.send(LOGIN, &body)?;
        this.ok(LOGIN)?;
        let roster = this.roster()?;
        Ok((this, roster))
    }
    /// 单调递增命令序号，所有请求共用同一 TCP 会话。
    pub fn send(&mut self, opcode: u16, body: &[u8]) -> Result<()> {
        write_command(&mut self.stream, opcode, self.sequence, body)?;
        self.sequence = self.sequence.wrapping_add(1);
        Ok(())
    }
    /// 等待指定响应，绝对截止时间限制通知流造成的无限等待。
    fn wait(&mut self, kind: u8, opcode: u16) -> Result<Frame> {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        for _ in 0..1024 {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            ensure!(!remaining.is_zero(), "server response timed out");
            self.stream.set_read_timeout(Some(remaining))?;
            let frame = read_server(&mut self.stream)?;
            if frame.kind == kind && frame.opcode == opcode {
                return Ok(frame);
            }
        }
        bail!("server notification limit exceeded")
    }
    /// 将服务端错误码保留为可展示的失败，不提前改变本地角色列表。
    fn ok(&mut self, opcode: u16) -> Result<Vec<u8>> {
        let f = self.wait(1, opcode)?;
        if f.body.first() != Some(&1) {
            return Err(Rejected {
                opcode,
                code: f.body.get(1).copied().unwrap_or(0),
            }
            .into());
        }
        Ok(f.body)
    }
    /// 主动取得账号的当前角色列表。
    pub fn roster(&mut self) -> Result<Vec<Character>> {
        self.send(USERINFO, &[0, 0, 2])?;
        parse_roster(&self.wait(0, USERINFO)?.body)
    }
    /// 创建成功后等待服务端新列表，失败时不创建本地占位角色。
    pub fn create(&mut self, job: u8, name: &str) -> Result<Vec<Character>> {
        let mut body = vec![job];
        put_string(&mut body, &name_bytes(name)?);
        self.send(CREATE, &body)?;
        self.ok(CREATE)?;
        parse_roster(&self.wait(0, USERINFO)?.body)
    }
    /// 删除必须提交列表序号与完整角色名，成功后等待服务端列表。
    pub fn delete(&mut self, index: u8, name: &str) -> Result<Vec<Character>> {
        let mut body = vec![index];
        put_string(&mut body, &name_bytes(name)?);
        self.send(DELETE, &body)?;
        self.ok(DELETE)?;
        parse_roster(&self.wait(0, USERINFO)?.body)
    }
    /// 取得服务端确认的角色会话，不将选择请求等同为进入城镇成功。
    pub fn select(&mut self, index: u8) -> Result<Vec<u8>> {
        self.send(SELECT, &[index])?;
        self.ok(SELECT)
    }
    /// 发送原生七字节入场位置，等待服务端确认自身区域和首次区域列表。
    pub fn enter_town(&mut self, expected: &town::AreaState) -> Result<town::AreaState> {
        self.move_town(&town::PositionUpdate {
            position: expected.position,
            direction: expected.direction,
            speed: 0,
        })?;
        let state = town::AreaState::parse(&self.wait(0, town::USER_AREA)?.body)?;
        ensure!(&state == expected, "server town entry differs");
        let frame = self.wait(0, town::AREA_USERS)?;
        let mut r = Reader::new(&frame.body);
        ensure!(
            r.u8()? == state.town && r.u8()? == state.area,
            "area users town differs"
        );
        let count = r.u16()?;
        ensure!(
            count == 1,
            "scene-only private area contains unexpected peers"
        );
        ensure!(
            r.u16()? == state.actor_id
                && [r.u16()?, r.u16()?] == state.position
                && r.u8()? == state.direction
                && r.u8()? == 3,
            "area users identity differs"
        );
        r.finish()?;
        Ok(state)
    }
    /// 与首次入场共用 SET_USER_POSITION；参考服务端后续移动不回送自身，不能在这里等待入场通知。
    pub fn move_town(&mut self, update: &town::PositionUpdate) -> Result<()> {
        self.send(town::SET_USER_POSITION, &update.body())
    }
    /// 退出当前角色会话，释放租约并重新取得角色列表。
    pub fn return_to_roster(&mut self) -> Result<Vec<Character>> {
        self.send(RETURN, &[])?;
        self.ok(RETURN)?;
        self.roster()
    }
}
