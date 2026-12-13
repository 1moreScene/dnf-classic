//! MP 原八字节正文的无网络验证入口，允许逐项观察严格解码失败。
use anyhow::Result;
use dnf_protocol::peer::{MpPacket, SET_MP};
use serde::Deserialize;
use serde_json::json;
use std::io::{self, Read};

#[derive(Deserialize)]
#[serde(untagged)]
enum Query {
    Packet { packet: MpPacket },
    Body { body: Vec<u8> },
}
/// 批量编码或严格解码；非法正文返回错误而不伪造 MP 通知。
fn main() -> Result<()> {
    let mut raw = String::new();
    io::stdin().read_to_string(&mut raw)?;
    let queries: Vec<Query> = serde_json::from_str(&raw)?;
    let result:Vec<_>=queries.into_iter().map(|query| match query {
        Query::Packet{packet}=>{
            let body=packet.encode_body();json!({"type":SET_MP,"packet":MpPacket::decode_body(&body).expect("encoded MP body"),"body":body})
        },
        Query::Body{body}=>match MpPacket::decode_body(&body) {
            Ok(packet)=>json!({"packet":packet}),Err(error)=>json!({"error":error.to_string()}),
        },
    }).collect();
    println!("{}", serde_json::to_string(&result)?);
    Ok(())
}
