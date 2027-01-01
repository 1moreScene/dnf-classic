//! 42368A 对公会通知按编号分派。命令应答交给 guild::result，二者可能同号。
use super::GameUi;
use crate::{assets::Assets, characters::Modal};
use anyhow::{Result, ensure};
use dnf_protocol::{Frame, Reader, guild::*};

impl GameUi {
    /// 431499 的入会或选角资料只播送一次公告。选角阶段的 70 已并入 PlayerData。
    pub(crate) fn guild_announcement(&mut self, assets: &Assets) -> Result<()> {
        if let Some(guild) = &self.data.guild {
            let message = assets.strings.getStr(6726)?.replace("%s", &guild.message);
            self.chatting
                .system_notice_color(24, message, Some(0xff9bc8e6u32.to_le_bytes()));
        }
        Ok(())
    }

    /// 431914、431A5F。已打开的模态窗和编辑框先收完输入，再弹出后到的邀请与通知。
    pub(crate) fn show_guild_notice(&mut self, modal: &mut Option<Modal>) -> Result<bool> {
        if modal.is_some() || self.guild_window.pending || self.guild_window.invite.is_some() {
            return Ok(false);
        }
        if let Some(message) = self.guild_notices.pop_front() {
            *modal = Some(Modal::Notice { message });
            return Ok(true);
        }
        if !self.guild_window.open
            && self.data.guild.is_none()
            && self.data.guild_invitation.is_some()
        {
            self.open_guild()?;
            self.guild_window.invite = self.data.guild_invitation.take();
            return Ok(true);
        }
        Ok(false)
    }

    /// 430D71..431B17。角色姓名取通知本身，只有目标本人收到的 152 使用本机姓名。
    pub(crate) fn guild_notice(
        &mut self,
        assets: &Assets,
        f: &Frame,
        local: &str,
        previous: bool,
    ) -> Result<bool> {
        let mut r = Reader::new(&f.body);
        let text = |id| assets.strings.getStr(id);
        let mut category = 24;
        let mut modal = false;
        let message = match f.opcode {
            GUILD_PRESENCE => {
                let online = r.u8()?;
                let channel = r.u8()?;
                let name = r.gbk_string(31)?;
                r.finish()?;
                text(if online == 0 { 670 } else { 671 })?
                    .replace("%s", &name)
                    .replace("%d", &channel.to_string())
            }
            GUILD_SECEDE => {
                r.u32()?;
                r.u32()?;
                let action = r.u8()?;
                let guild = r.gbk_string(64)?;
                let name = r.gbk_string(30)?;
                r.finish()?;
                ensure!(matches!(action, 1 | 2), "invalid guild secession");
                text(if action == 1 { 6724 } else { 6725 })?
                    .replacen("%s", &name, 1)
                    .replacen("%s", &guild, 1)
            }
            GUILD_DISMISS => {
                self.guild_window.open = false;
                text(679)?.to_owned()
            }
            GUILD_MEMBER_GRADE => {
                if self.data.guild_grade.is_none() {
                    self.guild_window.open = false;
                } else if self.guild_window.open && previous {
                    self.refresh_guild_window();
                }
                return Ok(true);
            }
            GUILD_MEMBER_GRADE_CHANGED => {
                let id = match f.body.as_slice() {
                    [0] => 6581,
                    [4] => 6582,
                    [3] => 6583,
                    [2] => 6584,
                    _ => return Ok(false),
                };
                category = 31;
                text(id)?.replace("%s", local)
            }
            GUILD_INFO | GUILD_MESSAGE => {
                if self.guild_window.open && self.guild_window.invite.is_none() {
                    self.refresh_guild_window();
                }
                // 70 同步技能或经验也会重发整份资料，登录、入会和 153 才播公告。
                if f.opcode == GUILD_INFO && previous {
                    return Ok(true);
                }
                self.guild_announcement(assets)?;
                return Ok(true);
            }
            GUILD_MEMBER_MEMO => {
                // 43790D..437974 依次读成员名和备注，查现有条目后才覆盖。
                let name = r.gbk_string(64)?;
                let memo = r.gbk_string(64)?;
                r.finish()?;
                self.guild_window.update_memo(&name, &memo);
                return Ok(true);
            }
            GUILD_CREATED => {
                r.u32()?;
                let name = r.gbk_string(64)?;
                r.finish()?;
                text(1251)?.replace("%s", &name)
            }
            GUILD_INVITATION_RESULT => {
                modal = true;
                let code = r.u8()?;
                if code == 1 {
                    return Ok(false);
                }
                if code == 0 {
                    let name = r.gbk_string(30)?;
                    r.finish()?;
                    text(6571)?.replace("%s", &name)
                } else {
                    // 431A41..431AAB 的稀疏分派表。
                    let id = match code {
                        39 => 6579,
                        104 => 6587,
                        120 => 7538,
                        121 => 7543,
                        134 => 13011,
                        135 => 13008,
                        192 => 60218,
                        _ => 838,
                    };
                    text(id)?.to_owned()
                }
            }
            GUILD_MASTER_CHANGED => {
                let name = r.gbk_string(30)?;
                r.finish()?;
                modal = true;
                text(6703)?.replace("%s", &name)
            }
            GUILD_MASTER_GRANTED => {
                r.finish()?;
                modal = true;
                text(6598)?.to_owned()
            }
            _ => return Ok(false),
        };
        if modal {
            self.guild_notices.push_back(message);
        } else {
            self.chatting
                .system_notice_color(category, message, Some(0xff9bc8e6u32.to_le_bytes()));
        }
        Ok(true)
    }
}
