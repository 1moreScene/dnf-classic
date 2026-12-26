//! 账号凭据与频道认证。LOGIN 沿用 Citris，独立注册及拒绝码是本项目的扩展。
use crate::{Client, Reader, put_string};
use anyhow::{Result, ensure};

pub const REGISTER: u16 = u16::MAX;
pub const ACCOUNT_BYTES: usize = 64;
pub const PASSWORD_BYTES: usize = 128;
/// 项目注册策略按 Unicode 标量计数，不改变已有账号登录条件。
pub const MIN_REGISTRATION_CHARS: usize = 8;
pub const INVALID: u8 = 1;
pub const DENIED: u8 = 3;

#[derive(Debug, Clone, Copy)]
pub enum CredentialError {
    EmptyAccount,
    LongAccount,
    InvalidAccount,
    EmptyPassword,
    ShortPassword,
    LongPassword,
    InvalidPassword,
}

/// 表单与协议共用账号校验，避免客户端放行服务端无法接受的名称。
pub fn validate_name(account: &str) -> Result<(), CredentialError> {
    if account.is_empty() {
        return Err(CredentialError::EmptyAccount);
    }
    if account.len() > ACCOUNT_BYTES {
        return Err(CredentialError::LongAccount);
    }
    if account.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(CredentialError::InvalidAccount);
    }
    Ok(())
}

/// 双方都以 UTF-8 字节计数，保留有效密码里的空格，不裁剪输入。
pub fn validate(account: &str, password: &str, register: bool) -> Result<(), CredentialError> {
    validate_name(account)?;
    if password.trim().is_empty() {
        return Err(CredentialError::EmptyPassword);
    }
    if password.len() > PASSWORD_BYTES {
        return Err(CredentialError::LongPassword);
    }
    if password.chars().any(char::is_control) {
        return Err(CredentialError::InvalidPassword);
    }
    if register && password.chars().count() < MIN_REGISTRATION_CHARS {
        return Err(CredentialError::ShortPassword);
    }
    Ok(())
}

/// 与 Handle_LOGIN 一致，仅按 UTF-8 读取凭据，不走角色姓名的 GBK 回退。
pub fn read(body: &[u8], register: bool) -> Result<(&str, &str)> {
    let mut reader = Reader::new(body);
    ensure!(reader.take(2)? == [0, 0], "invalid credential prefix");
    let name_len = reader.u32()? as usize;
    ensure!(name_len <= ACCOUNT_BYTES, "account too long");
    let account = std::str::from_utf8(reader.take(name_len)?)?;
    let password_len = reader.u32()? as usize;
    ensure!(password_len <= PASSWORD_BYTES, "password too long");
    let password = std::str::from_utf8(reader.take(password_len)?)?;
    reader.padding()?;
    ensure!(
        validate(account, password, register).is_ok(),
        "invalid credentials"
    );
    Ok((account, password))
}

/// 保留频道命令的两个前导保留字节，不将确认密码、终止符或本地编码写入请求。
pub(super) fn encode(account: &str, password: &str, register: bool) -> Result<Vec<u8>> {
    ensure!(
        validate(account, password, register).is_ok(),
        "invalid credentials"
    );
    let mut body = vec![0, 0];
    put_string(&mut body, account.as_bytes());
    put_string(&mut body, password.as_bytes());
    Ok(body)
}

impl Client {
    /// 应答仅表示请求已处理，不代表新建了账号，也不会获取登录授权。
    pub fn register(
        target: &crate::tls::ChannelTarget,
        account: &str,
        password: &str,
        pvf: &crate::tls::PvfCheck,
    ) -> Result<()> {
        let body = encode(account, password, true)?;
        let (mut client, _, _) = Self::handshake(target, pvf)?;
        client.send(REGISTER, &body)?;
        ensure!(client.ok(REGISTER)? == [1], "invalid registration response");
        Ok(())
    }
}
