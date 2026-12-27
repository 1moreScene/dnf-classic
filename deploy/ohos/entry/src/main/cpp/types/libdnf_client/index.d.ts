/** 创建实例，通知回调在 ArkUI 线程执行。 */
export const start: (root: string, files: string, notify: (event: string, session: number) => void) => void;
/** 窗口创建、调整和释放都携带原始 64 位表面编号。 */
export const surface: (id: string, width: number, height: number) => void;
/** 转交物理像素和独立触点编号。 */
export const touch: (id: number, phase: number, x: number, y: number) => void;
/** 切换前后台和游戏焦点。 */
export const active: (visible: boolean) => void;
/** 输入仅对当前编辑会话生效。 */
export const input: (session: number, text: string, key: string) => void;
/** 页面销毁时结束游戏线程。 */
export const stop: () => void;
