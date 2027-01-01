//! A424B0、A424D0 排队，A49120 在同一次 HUD 更新中枚举有效契约。
use crate::global::window::GetStateCashShop;
use super::{Assets, Result, Scene, layout};
use crate::{game_ui::GameUi, scene::ControlId};
use dnf_pvf::equipment::{AUCTION_COUPON, EXPERT, LETHE, MONARCH, PRIVATE_STORE};

const IMAGE: &str = "interface/premiumservice.img";

struct Service {
    kind: u8,
    glow: i32,
    text: i32,
    name: i32,
}

// EB9E80 的两列 IMG 帧，名称编号来自 43FC00。
const SERVICES: [Service; 5] = [
    Service {
        kind: PRIVATE_STORE,
        glow: -1,
        text: -1,
        name: 1951,
    },
    Service {
        kind: MONARCH,
        glow: 14,
        text: 13,
        name: 2126,
    },
    Service {
        kind: EXPERT,
        glow: 16,
        text: 15,
        name: 3132,
    },
    Service {
        kind: AUCTION_COUPON,
        glow: -1,
        text: -1,
        name: 13025,
    },
    Service {
        kind: LETHE,
        glow: 22,
        text: 21,
        name: 42104,
    },
];

#[derive(Default)]
pub(super) struct Banner {
    pending: bool,
    start: Option<u64>,
    rows: Vec<&'static Service>,
    controls: Vec<ControlId>,
    alpha: u8,
}

impl Banner {
    /// 新角色从选角应答重建。返回城镇或切换地图沿用当前计时。
    pub(super) fn select(&mut self) {
        *self = Self {
            pending: true,
            ..Self::default()
        };
    }

    /// 430C31 零秒卸下该行，非零时等待本批通知处理完再统一显示。
    pub(super) fn notify(&mut self, kind: u8, active: bool) -> bool {
        if !SERVICES.iter().any(|s| s.kind == kind) {
            return false;
        }
        if active {
            self.pending = true;
        } else {
            self.rows.retain(|s| s.kind != kind);
        }
        true
    }

    /// A4975F → A47BD0 和 43FC00 按天、小时、分钟选择原版系统消息。商城退出后再起播。
    pub(super) fn update(
        &mut self,
        now: u64,
        ui: &mut GameUi,
        assets: &mut Assets,
        scene: &mut Scene,
    ) -> Result<bool> {
        if self.pending && !GetStateCashShop(ui) {
            self.pending = false;
            self.rows.clear();
            let mut announced = false;
            for service in &SERVICES {
                let seconds = ui.data.premium_seconds(service.kind);
                if seconds == 0 {
                    continue;
                }
                let (key, value) = if seconds >= 86400 {
                    (243, seconds / 86400)
                } else if seconds >= 3600 {
                    (244, seconds / 3600)
                } else {
                    (3512, seconds / 60)
                };
                let line = assets
                    .strings
                    .getStr(key)?
                    .replacen("%s", assets.strings.getStr(service.name)?, 1)
                    .replacen("%d", &value.to_string(), 1);
                ui.chatting.system_notice(30, line);
                announced = true;
                // A49874 对个人商店和拍卖行跳过横幅，仍保留 A4975F 的聊天提示。
                if service.glow >= 0 {
                    self.rows.push(service);
                }
            }
            self.alpha = 0;
            self.start = (!self.rows.is_empty()).then_some(now);
            if self.start.is_some() {
                assets.mount("premium-resources.json")?;
            }
            return Ok(announced);
        }
        let Some(start) = self.start else {
            return Ok(false);
        };
        // A49149 的末段插值用从启动起的总时间和 4000 毫秒。
        let elapsed = now.saturating_sub(start);
        let alpha = match elapsed {
            0..1000 => elapsed * 255 / 1000,
            1000..3000 => 255,
            3000..4000 => (4000 - elapsed) * 255 / 4000,
            _ => {
                self.rows.clear();
                self.start = None;
                return Ok(true);
            }
        } as u8;
        if self.alpha != alpha {
            self.alpha = alpha;
            for &id in &self.controls {
                scene.set_alpha(id, alpha)?;
            }
        }
        Ok(false)
    }

    /// A49849、A4960D 用光效画布高度排版。先加色绘制底图和光效，再普通混合文字。
    pub(super) fn draw(&mut self, scene: &mut Scene, assets: &mut Assets) -> Result<()> {
        let mut height = 0;
        for row in &self.rows {
            height += assets.sprite(IMAGE, row.glow)?.canvas[1] - 50;
        }
        let mut y = 190 - height / 2;
        for row in &self.rows {
            let glow = assets.sprite(IMAGE, row.glow)?;
            for frame in [0, row.glow, row.text] {
                let text = frame == row.text;
                let center = if text && row.kind == EXPERT { 266 } else { 320 };
                // A492F8 遗忘文字使用光效帧的宽度。
                let width = if text && row.kind == LETHE {
                    glow.width
                } else {
                    assets.sprite(IMAGE, frame)?.width
                };
                let draw = if text {
                    layout::image
                } else {
                    layout::additive_image
                };
                let id = draw(
                    scene,
                    assets,
                    &format!("premium:{}:{frame}", row.kind),
                    IMAGE,
                    frame,
                    [center - width as i32 / 2, y],
                )?;
                scene.set_alpha(id, self.alpha)?;
                self.controls.push(id);
            }
            y += glow.canvas[1] - 50;
        }
        Ok(())
    }

    /// 每次重建均丢弃旧场景的控件编号，包括切换到全屏商城时。
    pub(super) fn clear_controls(&mut self) {
        self.controls.clear();
    }
}
