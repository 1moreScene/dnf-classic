import UIAbility from '@ohos.app.ability.UIAbility';
import window from '@ohos.window';
import game from 'libdnf_client.so';

export default class EntryAbility extends UIAbility {
  // 由系统窗口管理方向和全屏区域，避免软键盘改变画布比例。
  async onWindowStageCreate(stage: window.WindowStage): Promise<void> {
    try {
      const main = stage.getMainWindowSync();
      await main.setWindowLayoutFullScreen(true);
      await main.setWindowSystemBarEnable([]);
    } catch (error) {
      console.warn('DNF fullscreen unavailable');
    }
    try {
      await stage.loadContent('pages/Index');
    } catch (error) {
      console.error('DNF page loading failed');
    }
  }

  // 切到后台时立即释放持续输入并暂停游戏时钟。
  onBackground(): void {
    game.active(false);
  }

  // 回到前台后按当前表面大小继续会话。
  onForeground(): void {
    game.active(true);
  }

  // 销毁窗口时通知游戏线程清理图形和声音设备。
  onWindowStageDestroy(): void {
    game.stop();
  }
}
