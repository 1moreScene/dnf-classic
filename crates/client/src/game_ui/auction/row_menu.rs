//! A3E130 对普通行菜单和 25..27 号目标选择共用同一条出价、购买、撤销路径。
use super::*;
use crate::{control_windows::CNRDPopupMenu, cursor::CursorAction};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum RowMode {
    #[default]
    Normal,
    Menu,
    Bid,
    Buy,
    Withdraw,
}

impl RowMode {
    /// A3D4D0 按列表类型控制可见性，A3E37A 再以行内两个报价的哨兵控制启用。
    pub(super) fn enabled(self, page: Page, row: &Row) -> bool {
        match self {
            Self::Bid => page == Page::Search && row.price != u32::MAX,
            Self::Buy => page != Page::Mine && row.buyout != u32::MAX,
            Self::Withdraw => page == Page::Mine,
            _ => false,
        }
    }
}

impl GameUi {
    /// 966478..9664D1 先由底栏指定 25、26、27，再用该指针选中一条挂单。
    pub(in crate::game_ui) fn auction_cursor(&self) -> Option<CursorAction> {
        self.manager.find(MAIN)?;
        match self.auction.row_mode {
            RowMode::Bid => Some(CursorAction::AuctionBid),
            RowMode::Buy => Some(CursorAction::AuctionBuy),
            RowMode::Withdraw => Some(CursorAction::AuctionWithdraw),
            _ => None,
        }
    }

    /// 公共取消入口只在当前指针确属拍卖行时调用。
    pub(in crate::game_ui) fn cancel_auction_cursor(&mut self) {
        self.auction.row_mode = RowMode::Normal;
    }

    /// A3E402 检查右键持续按住位。外部点击沿用公共命令菜单的按下捕获，阻止穿透。
    pub(crate) fn auction_pointer(&mut self, scene: &mut Scene) -> bool {
        if self.auction.row_mode != RowMode::Menu {
            return false;
        }
        if scene.dismiss_popup || scene.cursor.as_ref().is_some_and(|c| c.IsRBDown()) {
            scene.dismiss_popup = false;
            self.auction.row_mode = RowMode::Normal;
            return true;
        }
        false
    }

    /// A3E2F2..A3E3D9 菜单坐标随主窗移动。BB4790 仍为隐藏的前项保留原图高度。
    pub(super) fn auction_row_click(
        &mut self,
        id: u64,
        point: [i32; 2],
        assets: &Assets,
        modal: &mut Option<Modal>,
        player: &str,
    ) -> Result<()> {
        let a = &mut self.auction;
        if a.pending.is_some() || !a.rows.iter().any(|p| p.row.id == id) {
            return Ok(());
        }
        a.selected = Some(id);
        let action = a.row_mode;
        if action == RowMode::Normal {
            let handle = self.manager.find(MAIN).context("missing auction window")?;
            let [x, y] = self.manager.window(handle)?.position;
            let hidden = match a.page {
                Page::Search => 0,
                Page::Bids => 1,
                Page::Mine => 2,
            };
            a.menu_origin = Some([point[0] - x, point[1] - y - 21 * hidden]);
            a.row_mode = RowMode::Menu;
            return Ok(());
        }
        self.run_auction_command(action, point, assets, modal, player)
    }

    /// 菜单以挂单编号为所有者。刷新、翻页或菜单重建后拒绝上一代按钮的释放。
    pub(super) fn auction_menu_events(
        &mut self,
        assets: &Assets,
        scene: &Scene,
        events: &[UiEvent],
        modal: &mut Option<Modal>,
        player: &str,
    ) -> Result<()> {
        let Some(id) = self.auction.selected else {
            return Ok(());
        };
        let target = CNRDPopupMenu::Auction(id);
        let action = match scene.popup_menu_command(target, events) {
            Some("game-window:auction:menu:bid") => RowMode::Bid,
            Some("game-window:auction:menu:buy") => RowMode::Buy,
            Some("game-window:auction:menu:withdraw") => RowMode::Withdraw,
            _ => return Ok(()),
        };
        self.run_auction_command(
            action,
            scene.pointer.unwrap_or_default(),
            assets,
            modal,
            player,
        )
    }

    /// A3E161..A3E2F1 有效报价先取消光标与菜单，再进入同一组弹窗。
    fn run_auction_command(
        &mut self,
        command: RowMode,
        point: [i32; 2],
        assets: &Assets,
        modal: &mut Option<Modal>,
        player: &str,
    ) -> Result<()> {
        let a = &mut self.auction;
        let Some(p) = a.selected() else {
            return Ok(());
        };
        if !command.enabled(a.page, &p.row) || a.pending.is_some() {
            return Ok(());
        }
        let own = p.row.name == player;
        let id = p.row.id;
        let price = p.row.price;
        let buyout = p.row.buyout;
        a.row_mode = RowMode::Normal;
        match command {
            RowMode::Withdraw => {
                a.confirm = Some(Confirmation::Cancel(id));
                self.manager.open(WARNING, point)?;
            }
            RowMode::Buy | RowMode::Bid if own => notice(assets, modal, 60172)?,
            RowMode::Buy => self.auction_purchase(assets, modal, true, point)?,
            RowMode::Bid => {
                // A3D2FF 直接读取菜单坐标。未曾打开时该子控件仍在列表原点。
                let [dx, dy] = a.menu_origin.unwrap_or([95, 68]);
                let handle = self.manager.find(MAIN).context("missing auction window")?;
                let [x, y] = self.manager.window(handle)?.position;
                a.bid = next_bid(price).min(buyout).to_string();
                self.manager.open(BID, [x + dx - 75, y + dy - 11])?;
            }
            _ => {}
        }
        Ok(())
    }
}
