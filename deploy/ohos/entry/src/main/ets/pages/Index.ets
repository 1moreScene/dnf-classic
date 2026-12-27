import common from '@ohos.app.ability.common';
import inputMethod from '@ohos.inputMethod';
import vibrator from '@ohos.vibrator';
import game from 'libdnf_client.so';

class GameSurface extends XComponentController {
  // SurfaceRect 按物理像素报告，编号保留十进制原文以免浮点截断。
  onSurfaceChanged(id: string, rect: SurfaceRect): void {
    game.surface(id, rect.surfaceWidth, rect.surfaceHeight);
  }

  // 由游戏线程解绑 EGL，避免在 UI 线程等待下一帧。
  onSurfaceDestroyed(id: string): void {
    game.surface(id, 0, 0);
  }
}

@Entry
@Component
struct Index {
  private surface: GameSurface = new GameSurface();
  private ime: inputMethod.InputMethodController = inputMethod.getController();
  private session: number = 0;
  private connected: boolean = false;
  private alive: boolean = false;
  private pending: Promise<void> = Promise.resolve();

  // 只把已提交的文字和编辑键传给当前控件，候选由系统输入法管理。
  private async keyboard(kind: string, session: number): Promise<void> {
    try {
      if (this.connected) {
        this.ime.off('insertText');
        this.ime.off('deleteLeft');
        this.ime.off('deleteRight');
        this.ime.off('sendFunctionKey');
        this.ime.off('moveCursor');
        this.connected = false;
        await this.ime.detach().catch(() => {});
      }
      if (!this.alive || session !== this.session || kind === 'hide') {
        return;
      }
      await this.ime.attach(true, { inputAttribute: {
        textInputType: kind === 'password' ? inputMethod.TextInputType.VISIBLE_PASSWORD : inputMethod.TextInputType.TEXT,
        enterKeyType: inputMethod.EnterKeyType.DONE
      } });
      this.connected = true;
      this.ime.on('insertText', (text: string) => game.input(session, text, ''));
      this.ime.on('deleteLeft', (length: number) => this.erase(session, length, 'Backspace'));
      this.ime.on('deleteRight', (length: number) => this.erase(session, length, 'Delete'));
      this.ime.on('sendFunctionKey', () => game.input(session, '', 'Enter'));
      this.ime.on('moveCursor', (direction: inputMethod.Direction) => {
        const keys = ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'];
        game.input(session, '', keys[direction - inputMethod.Direction.CURSOR_UP]);
      });
    } catch (error) {
      console.error('DNF IME connection failed');
    }
  }

  // 连续删除沿用场景编辑器的选择区和字数规则。
  private erase(session: number, length: number, key: string): void {
    for (let i = 0; i < length; i++) {
      game.input(session, '', key);
    }
  }

  // 系统输入法连接按会话串行切换，晚到的回调不会写入下一个输入框。
  private async notify(kind: string, session: number): Promise<void> {
    if (!this.alive) {
      return;
    }
    if (kind === 'finish') {
      try {
        await (this.getUIContext().getHostContext() as common.UIAbilityContext).terminateSelf();
      } catch (error) {
        console.error('DNF ability termination failed');
      }
    } else if (kind === 'soft' || kind === 'hard') {
      const effect = kind === 'hard' ? vibrator.HapticFeedback.EFFECT_HARD : vibrator.HapticFeedback.EFFECT_SOFT;
      try {
        await vibrator.startVibration({ type: 'preset', effectId: effect }, { usage: 'touch' });
      } catch (error) {
        // 设备没有该预置振动时仍保留本次操作。
      }
    } else {
      this.session = session;
      this.pending = this.pending.then(() => this.keyboard(kind, session));
    }
  }

  // 资源目录只读，配置目录由应用沙箱提供。
  aboutToAppear(): void {
    this.alive = true;
    const context = this.getUIContext().getHostContext() as common.UIAbilityContext;
    game.start(context.resourceDir + '/dnf-client', context.filesDir,
      (kind: string, session: number) => { this.notify(kind, session); });
  }

  // 页面离开时断开系统编辑连接。
  aboutToDisappear(): void {
    this.alive = false;
    this.pending = this.pending.then(() => this.keyboard('hide', 0));
    game.stop();
  }

  // 仅提交改变的触点，坐标从组件本地 vp 转为与表面一致的 px。
  private dispatch(event: TouchEvent): void {
    for (const finger of event.changedTouches) {
      game.touch(finger.id, event.type, this.getUIContext().vp2px(finger.x), this.getUIContext().vp2px(finger.y));
    }
  }

  // 通知游戏处理返回键，优先关闭当前模态窗口。
  onBackPress(): boolean {
    game.input(0, '', 'Escape');
    return true;
  }

  // 视口与触摸区域始终铺满同一块 XComponent。
  build() {
    Stack() {
      XComponent({ id: 'game', type: XComponentType.SURFACE, controller: this.surface })
        .width('100%').height('100%')
        .onTouch((event: TouchEvent) => this.dispatch(event))
    }
  }
}
