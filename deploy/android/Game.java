package org.dnfclassic.client;

import android.app.NativeActivity;
import android.os.Build;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.HapticFeedbackConstants;
import android.view.WindowManager;

// 窗口刷新率和触感反馈走平台接口，实际呈现由 Rust 窗口负责。
public final class Game extends NativeActivity {
    // 一次焦点对应一个连接。游戏保管正文与选区，系统视图仅为当前候选提供编辑缓冲。
    private Editor editor;

    /** 将输入法事件投递给 NativeActivity 的游戏线程。 */
    private static native void imeInput(long session, String text, boolean composing, String key);

    /** 焦点转移后移除旧编辑器，晚到的候选不能写入新控件。 */
    public void setEditor(long session, int x, int y, boolean password, int maxUnits) {
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed()) return;
            InputMethodManager imm = getSystemService(InputMethodManager.class);
            if (editor != null && editor.session != session) {
                Editor old = editor;
                editor = null;
                if (session == 0) imm.hideSoftInputFromWindow(old.getWindowToken(), 0);
                ((ViewGroup)old.getParent()).removeView(old);
            }
            if (session == 0) return;
            if (editor == null) {
                editor = new Editor(session, password, maxUnits);
                addContentView(editor, new ViewGroup.LayoutParams(1, 1));
            }
            Editor current = editor;
            current.setX(x);
            current.setY(y);
            current.requestFocus();
            current.post(() -> {
                if (editor == current && current.hasWindowFocus()) {
                    imm.showSoftInput(current, 0);
                }
            });
        });
    }

    /** 不绘制第二套输入框，候选窗口跟随画布上实际的编辑位置。 */
    private final class Editor extends View {
        final long session;
        final boolean password;
        final int maxUnits;

        /** 系统焦点与游戏控件焦点同步，触摸仍由原画布分派。 */
        Editor(long session, boolean password, int maxUnits) {
            super(Game.this);
            this.session = session;
            this.password = password;
            this.maxUnits = maxUnits;
            setFocusableInTouchMode(true);
            setImportantForAutofill(IMPORTANT_FOR_AUTOFILL_NO);
            setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        }

        /** 使系统向此视图提供真实的文字编辑连接。 */
        @Override public boolean onCheckIsTextEditor() { return true; }

        /** 关闭横屏全屏编辑，密码框禁止输入法学习和明文建议。 */
        @Override public InputConnection onCreateInputConnection(EditorInfo info) {
            if (editor != this) return null;
            info.inputType = InputType.TYPE_CLASS_TEXT | (password
                ? InputType.TYPE_TEXT_VARIATION_PASSWORD | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                : InputType.TYPE_TEXT_VARIATION_NORMAL);
            info.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN
                | EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING | EditorInfo.IME_ACTION_DONE;
            info.initialSelStart = info.initialSelEnd = 0;
            return new Connection(this);
        }
    }

    private final class Connection extends BaseInputConnection {
        private final Editor owner;

        /** 一个连接绑定一次游戏焦点，正文不复制到系统的隐藏编辑器。 */
        Connection(Editor owner) {
            super(owner, true);
            this.owner = owner;
        }

        /** 仅更新拼音和候选，不计入名称长度，退格也可清空候选。 */
        @Override public boolean setComposingText(CharSequence text, int cursor) {
            if (editor != owner) return false;
            super.setComposingText(text, cursor);
            imeInput(owner.session, text.toString(), true, null);
            return true;
        }

        /** 只有最终提交才进入游戏的字符、长度与宽度校验。 */
        @Override public boolean commitText(CharSequence text, int cursor) {
            if (editor != owner) return false;
            String value = text.toString();
            getEditable().clear();
            super.finishComposingText();
            if ("\n".equals(value) || "\r".equals(value)) return key("Enter");
            imeInput(owner.session, value, false, null);
            return true;
        }

        /** 部分输入法以结束组合代替显式提交，已有提交时缓冲为空。 */
        @Override public boolean finishComposingText() {
            if (editor != owner) return false;
            if (getEditable().length() > 0) return commitText(getEditable(), 1);
            return super.finishComposingText();
        }

        /** 编辑键和回车与实体键盘使用相同的场景分派。 */
        private boolean key(String name) {
            if (editor != owner) return false;
            imeInput(owner.session, null, false, name);
            return true;
        }

        /** 删除围绕游标的正文，候选本身由输入法通过 setComposingText 更新。 */
        @Override public boolean deleteSurroundingText(int before, int after) {
            if (editor != owner || before < 0 || after < 0) return false;
            // 有些输入法用极大长度表示删到行首，事件数上限取当前游戏控件的容量。
            for (int i = 0; i < Math.min(before, owner.maxUnits); i++) key("Backspace");
            for (int i = 0; i < Math.min(after, owner.maxUnits); i++) key("Delete");
            return true;
        }

        /** 游戏编辑键本身按字符移动，复用普通删除。 */
        @Override public boolean deleteSurroundingTextInCodePoints(int before, int after) {
            return deleteSurroundingText(before, after);
        }

        /** 兼容把编辑操作编码成按键的软键盘，按下与松开只处理一次。 */
        @Override public boolean sendKeyEvent(KeyEvent event) {
            if (editor != owner) return false;
            if (event.getAction() == KeyEvent.ACTION_MULTIPLE && event.getCharacters() != null)
                return commitText(event.getCharacters(), 1);
            boolean up = event.getAction() == KeyEvent.ACTION_UP;
            switch (event.getKeyCode()) {
                case KeyEvent.KEYCODE_DEL: return up || key("Backspace");
                case KeyEvent.KEYCODE_FORWARD_DEL: return up || key("Delete");
                case KeyEvent.KEYCODE_ENTER: return up || performEditorAction(EditorInfo.IME_ACTION_DONE);
                default: return super.sendKeyEvent(event);
            }
        }

        /** 确认候选的回车不能同时触发创建角色。 */
        @Override public boolean performEditorAction(int action) {
            return getEditable().length() > 0 ? finishComposingText() : key("Enter");
        }
    }

    /** 只有切换有效扇区与首次满蓄会调用。使用系统触感设置，活动失焦时不补振。 */
    public void touchFeedback(boolean full) {
        runOnUiThread(() -> {
            if (hasWindowFocus() && !isFinishing() && !isDestroyed()) {
                getWindow().getDecorView().performHapticFeedback(full
                    ? HapticFeedbackConstants.LONG_PRESS : HapticFeedbackConstants.CLOCK_TICK);
            }
        });
    }

    /** 在显示表面建立及恢复时重新请求目标帧率，实际刷新率由系统选择。 */
    @Override public void surfaceCreated(SurfaceHolder holder) {
        WindowManager.LayoutParams attrs = getWindow().getAttributes();
        // 战斗以 120 帧为目标，已运行在更高刷新率的屏幕沿用当前模式。
        float refresh = Math.max(120f, getWindowManager().getDefaultDisplay().getRefreshRate());
        attrs.preferredRefreshRate = refresh;
        getWindow().setAttributes(attrs);
        if (Build.VERSION.SDK_INT >= 30) {
            holder.getSurface().setFrameRate(refresh, Surface.FRAME_RATE_COMPATIBILITY_DEFAULT);
        }
        super.surfaceCreated(holder);
    }
}
