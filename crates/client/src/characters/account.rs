//! 登录与显式注册入口。页面只持有账号名，密码仅在当前编辑框与提交线程中使用。
use crate::global::window::SetEnableControl;
use super::{
    Assets, CharacterFlow, Control, EditBox, EditSkin, Font, Modal, Network, P, Page, Response,
    Scene, YELLOW, layout,
};
use crate::edit::{EditBuffer, EditRejection};
use anyhow::{Context, Result};
use dnf_protocol::account::{self, ACCOUNT_BYTES, CredentialError, PASSWORD_BYTES};

/// 仅取已提交正文，预编辑中的候选字由输入法处理。
fn field<'a>(scene: &'a Scene, name: &str) -> Result<&'a EditBuffer> {
    scene
        .state(scene.find(name)?)?
        .editor
        .as_ref()
        .context("account editor missing")
}

/// 切换或重建表单时，不能把被拒绝的账号输入恢复成原来的有效前缀。
fn account_text(editor: &EditBuffer) -> String {
    if editor.rejection.is_some() {
        String::new()
    } else {
        editor.text.clone()
    }
}

/// 表单三个字段都检查提交时的原始错误，确认密码的错误不能被相同前缀掩盖。
fn validate_fields(
    name: &EditBuffer,
    password: &EditBuffer,
    confirm: Option<&EditBuffer>,
) -> Result<(), CredentialError> {
    if let Some(issue) = name.rejection {
        return Err(match issue {
            EditRejection::TooLong => CredentialError::LongAccount,
            EditRejection::InvalidCharacter => CredentialError::InvalidAccount,
        });
    }
    if let Some(issue) = password
        .rejection
        .or_else(|| confirm.and_then(|editor| editor.rejection))
    {
        return Err(match issue {
            EditRejection::TooLong => CredentialError::LongPassword,
            EditRejection::InvalidCharacter => CredentialError::InvalidPassword,
        });
    }
    account::validate(&name.text, &password.text, confirm.is_some())
}

/// 复用原连接失败与凭据错误提示，不区分账号是否存在。
pub(super) fn failure(error: anyhow::Error) -> Response {
    if error.is::<dnf_protocol::tls::PvfMismatch>() {
        return Response::Disconnected(159);
    }
    match error
        .downcast_ref::<dnf_protocol::Rejected>()
        .map(|r| r.code)
    {
        Some(account::DENIED) => Response::AccountError("账号或密码错误"),
        Some(_) => Response::AccountError("账号或密码格式不正确"),
        None => {
            eprintln!("账号请求失败：{error:#}");
            Response::Disconnected(147)
        }
    }
}

impl CharacterFlow {
    /// 复用频道背景、三段编辑框、公共按钮和弹窗。独立注册布局属于项目扩展。
    pub(super) fn account_form(
        &self,
        scene: &mut Scene,
        assets: &mut Assets,
        font: &mut Font,
    ) -> Result<()> {
        assets.mount("account-resources.json")?;
        let register = self.state.page == Page::Register;
        let disabled = self.state.pending;
        let x = 352;
        let height = if register { 176 } else { 150 };
        // iPhone 与鸿蒙横屏把表单放在上半屏，软键盘展开时不移动已命中的输入框和按钮。
        let y = if cfg!(any(target_os = "ios", target_env = "ohos")) {
            (crate::town::mobile::HEIGHT / 2 - height) / 2
        } else {
            250 - height / 2
        };
        let title = if register {
            "注册账号"
        } else {
            "账号登录"
        };
        layout::page_background(
            scene,
            assets,
            "account-background",
            "interface/newwindowui/channelbase.img",
            7,
            [0, 0],
        )?;
        layout::panel(
            scene,
            assets,
            "account-panel",
            [x, y, 254, height],
            layout::COMMON,
            0,
        )?;
        let title_width = font.width(title)?;
        layout::text(
            scene,
            assets,
            font,
            "account-title",
            title,
            [x + (254 - title_width) / 2, y + 16, 100, 14],
            YELLOW,
        )?;
        let fields = [
            ("account", "账号", ACCOUNT_BYTES),
            ("password", "密码", PASSWORD_BYTES),
            ("confirm-password", "确认密码", PASSWORD_BYTES),
        ];
        for (row, (name, label, limit)) in fields.into_iter().enumerate() {
            if row == 2 && !register {
                break;
            }
            let top = y + 46 + row as i32 * 26;
            let label_width = font.width(label)?;
            layout::text(
                scene,
                assets,
                font,
                &format!("{name}-label"),
                label,
                [x + 68 - label_width, top, 60, 14],
                YELLOW,
            )?;
            // UTF-8 字节上限同时覆盖同一文本所需的 UTF-16 单元数。
            let id = scene.add_control(
                Control::new(
                    name,
                    [x + 82, top],
                    P::EditBox(EditBox {
                        background: None,
                        size: [148, 17],
                        max_units: limit as u32,
                        text_width_limit: 148,
                        string_id: 0,
                    }),
                )?,
                assets,
            )?;
            scene.set_edit_mode(id, false, row != 0)?;
            scene.require_exact_utf8(id)?;
            scene.set_edit_skin(
                id,
                Some(EditSkin {
                    path: layout::COMMON.into(),
                    frames: [63, 64, 65],
                }),
                assets,
            )?;
            scene.set_edit_scrollable(id)?;
            scene.set_text(id, if row == 0 { &self.account } else { "" }, font)?;
            SetEnableControl(scene, id, !(disabled))?;
        }
        let buttons = if register {
            [("register", "注册"), ("back-login", "返回")]
        } else {
            [("login", "登录"), ("open-register", "注册账号")]
        };
        for (i, (name, label)) in buttons.into_iter().enumerate() {
            let id = layout::button(
                scene,
                assets,
                font,
                name,
                label,
                [x + 51 + i as i32 * 79, y + height - 44],
                90,
            )?;
            if register && i == 1 {
                scene.set_button_audio(id, "CLICK_BUTTON3", None)?;
            }
            SetEnableControl(scene, id, !(disabled))?;
        }
        if !cfg!(any(target_os = "ios", target_env = "ohos")) && !disabled && self.state.modal.is_none() {
            let name = if account::validate_name(&self.account).is_err() {
                "account"
            } else {
                "password"
            };
            scene.focus(Some(scene.find(name)?))?;
        }
        Ok(())
    }

    /// 切换表单时只保留账号，不将任一页的口令复制到新页面。
    pub(super) fn switch_form(&mut self, scene: &Scene, page: Page) -> Result<()> {
        self.account = account_text(field(scene, "account")?);
        self.state.page = page;
        self.dirty = true;
        Ok(())
    }

    /// 登录只校验已有账号，注册额外核对两次输入，再通过独立命令提交。
    pub(super) fn submit_account(&mut self, scene: &Scene) -> Result<()> {
        if self.state.pending || self.state.modal.is_some() || scene.is_composing() {
            return Ok(());
        }
        let register = self.state.page == Page::Register;
        let name = field(scene, "account")?;
        self.account = account_text(name);
        let password = field(scene, "password")?;
        let confirm = register
            .then(|| field(scene, "confirm-password"))
            .transpose()?;
        let invalid = match validate_fields(name, password, confirm) {
            Err(CredentialError::EmptyAccount) => Some("请输入账号"),
            Err(CredentialError::LongAccount) => Some("账号过长"),
            Err(CredentialError::InvalidAccount) => Some("账号含有无效字符"),
            Err(CredentialError::EmptyPassword) => Some("请输入密码"),
            Err(CredentialError::ShortPassword) => Some("账号或密码格式不正确"),
            Err(CredentialError::LongPassword) => Some("密码过长"),
            Err(CredentialError::InvalidPassword) => Some("密码含有无效字符"),
            Ok(()) if confirm.is_some_and(|field| field.text != password.text) => {
                Some("两次输入的密码不一致")
            }
            Ok(()) => None,
        };
        if let Some(message) = invalid {
            self.state.modal = Some(Modal::Notice {
                message: message.into(),
            });
        } else {
            self.channels.open_after_roster = !register;
            self.channels.from_login = !register;
            self.network = Some(Network::start(
                self.connection.clone().context("server address missing")?,
                self.account.clone(),
                password.text.clone(),
                register,
                self.equipment_types.clone(),
            ));
            self.state.pending = true;
        }
        self.dirty = true;
        Ok(())
    }

    /// 回到选角或登录时一起卸载本角色的场景和输入所有者，防止断线前的房间窗口拦截登录。
    pub(super) fn clear_character_session(&mut self) {
        self.state.character_session = None;
        self.town = None;
        self.party = Default::default();
        self.pvp = Default::default();
        self.war = Default::default();
        self.repeat_keys.clear();
        self.pad.layout(None);
        self.pad.discard();
        self.worldmap = None;
        self.eplp_action = None;
        self.retry = None;
        self.practice = None;
        self.training_load.cancel();
        self.dungeon = None;
        self.comic = None;
        self.creature_feed_check = None;
        self.game_ui = Default::default();
        self.active = None;
    }

    /// 注销、断线都丢弃旧连接及其角色快照，阻止上一账号的响应改变新页面。
    pub(super) fn logout(&mut self) {
        self.network = None;
        self.state.channel = None;
        self.state.channels.clear();
        self.state.selected_channel = None;
        self.channels.reset();
        self.state.connected = false;
        self.state.pending = false;
        self.clear_character_session();
        // 决斗场跨频道跳转会经过选角，只有会话结束才放弃目标和原频道。
        self.pvp_channel = None;
        self.pvp_origin = None;
        self.state.characters.clear();
        self.state.selected = None;
        self.state.scroll = 0;
        self.state.description_scroll = 0;
        self.state.page = Page::Login;
        self.state.modal = None;
        self.dirty = true;
    }
}
