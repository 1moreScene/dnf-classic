//! 游戏服务的独立管理 API。账号和变更交给频道 Store，物品说明使用客户端绘制器。
pub mod model;
mod preview;
use anyhow::{Context, Result, ensure};
use model::{Account, Award, Character, Page, Preview, Search};
use serde_json::json;
use std::{
    net::{SocketAddr, TcpListener},
    path::PathBuf,
    sync::{Arc, mpsc},
};
use tiny_http::{Header, Method, Request, Response, StatusCode};

pub trait Backend: Send + Sync + 'static {
    /// 从频道当前数据库取得账号页，不读取口令字段。
    fn accounts(&self, search: &Search) -> Result<Page<Account>>;
    /// 从频道当前数据库及租约取得角色页。
    fn characters(&self, search: &Search) -> Result<Page<Character>>;
    /// 在持有角色租约的线程或离线事务中执行发放。
    fn award(&self, award: Award) -> Result<String>;
    /// 物品详情使用选中角色的职业、等级和实际穿戴。
    fn viewer(
        &self,
        id: i64,
    ) -> Result<(dnf_protocol::Character, Vec<dnf_protocol::inventory::Item>)>;
}

/// 只接受显式回环地址，启动失败直接返回，不自动换端口或降级为公开服务。
pub fn start(address: SocketAddr, root: PathBuf, backend: Arc<dyn Backend>) -> Result<String> {
    ensure!(address.ip().is_loopback(), "管理 API 只允许监听回环地址");
    let listener = TcpListener::bind(address)?;
    let address = listener.local_addr()?;
    let server =
        tiny_http::Server::from_listener(listener, None).map_err(|e| anyhow::anyhow!("{e}"))?;
    let token = rand::random::<[u8; 32]>()
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect::<String>();
    let origin = format!("http://{address}");
    let url = format!("{origin}/#token={token}");
    let (ready, started) = mpsc::sync_channel(1);
    std::thread::Builder::new().name("gm-http".into()).spawn(move || {
        let mut catalog = match preview::Catalog::open(&root) {
            Ok(catalog) => { let _ = ready.send(Ok(())); catalog }
            Err(error) => { let _ = ready.send(Err(error)); return; }
        };
        for mut request in server.incoming_requests() {
            let result = handle(&mut request, &origin, &token, &*backend, &mut catalog);
            let (status, content_type, body) = match result {
                Ok(response) => response,
                Err(error) => (400, "application/json", json!({"error":format!("{error:#}")}).to_string().into_bytes()),
            };
            let mut response = Response::from_data(body).with_status_code(StatusCode(status));
            for (key, value) in [
                ("Content-Type", content_type), ("Cache-Control", "no-store"),
                ("X-Content-Type-Options", "nosniff"), ("Referrer-Policy", "no-referrer"),
                ("Content-Security-Policy", "default-src 'self'; img-src 'self' blob:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"),
            ] {
                response.add_header(Header::from_bytes(key, value).expect("固定 HTTP 头合法"));
            }
            let _ = request.respond(response);
        }
    })?;
    started.recv().context("管理 API 初始化线程已关闭")??;
    Ok(url)
}

/// 读取固定头字段，重复字段必须被拒绝，避免代理或浏览器对认证值解释不一致。
fn header<'a>(request: &'a Request, name: &'static str) -> Result<Option<&'a str>> {
    let mut fields = request.headers().iter().filter(|h| h.field.equiv(name));
    let value = fields.next().map(|h| h.value.as_str());
    ensure!(fields.next().is_none(), "重复 HTTP 请求头");
    Ok(value)
}

/// 管理 API 只接受经过认证的 JSON POST，不托管管理工具的页面或脚本。
fn handle(
    request: &mut Request,
    origin: &str,
    token: &str,
    backend: &dyn Backend,
    catalog: &mut preview::Catalog,
) -> Result<(u16, &'static str, Vec<u8>)> {
    let host = origin.strip_prefix("http://").context("invalid origin")?;
    if header(request, "Host")? != Some(host) {
        return Ok((403, "application/json", br#"{"error":"Host"}"#.to_vec()));
    }
    if let Some(value) = header(request, "Origin")? {
        ensure!(value == origin, "Origin");
    }
    if request.url().starts_with("/api/") {
        if header(request, "X-GM-Token")? != Some(token) {
            return Ok((
                401,
                "application/json",
                br#"{"error":"Unauthorized"}"#.to_vec(),
            ));
        }
        ensure!(request.method() == &Method::Post, "Method");
        ensure!(
            header(request, "Content-Type")?
                .is_some_and(|h| h.split(';').next() == Some("application/json")),
            "Content-Type"
        );
        ensure!(
            request.body_length().is_some_and(|n| n <= 16384),
            "请求正文过长或缺少长度"
        );
        let mut body = Vec::new();
        request.as_reader().take(16385).read_to_end(&mut body)?;
        ensure!(body.len() <= 16384, "请求正文过长");
        let response = match request.url() {
            "/api/accounts" => {
                serde_json::to_value(backend.accounts(&serde_json::from_slice::<Search>(&body)?)?)?
            }
            "/api/characters" => serde_json::to_value(
                backend.characters(&serde_json::from_slice::<Search>(&body)?)?,
            )?,
            "/api/items" => catalog.search(&serde_json::from_slice::<Search>(&body)?)?,
            "/api/award" => json!({"result":backend.award(serde_json::from_slice(&body)?)?}),
            "/api/item-info" | "/api/icon" => {
                let preview: Preview = serde_json::from_slice(&body)?;
                let bytes = if request.url() == "/api/icon" {
                    catalog.icon(preview.id)?
                } else {
                    let viewer = preview
                        .character_id
                        .map(|id| backend.viewer(id))
                        .transpose()?;
                    catalog.preview(&preview, viewer)?
                };
                return Ok((200, "image/png", bytes));
            }
            "/api/status" => {
                json!({"level_limit":dnf_game::character::experience::CHARACTER_LEVEL_LIMIT})
            }
            _ => {
                return Ok((
                    404,
                    "application/json",
                    br#"{"error":"Not Found"}"#.to_vec(),
                ));
            }
        };
        return Ok((200, "application/json", serde_json::to_vec(&response)?));
    }
    Ok((
        404,
        "application/json",
        br#"{"error":"Not Found"}"#.to_vec(),
    ))
}

use std::io::Read;
