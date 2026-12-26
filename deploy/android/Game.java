package org.dnfclassic.client;

import android.app.NativeActivity;
import android.os.Build;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.WindowManager;

// 这里只对系统窗口请求高刷新率。实际呈现由 Rust 窗口负责。
public final class Game extends NativeActivity {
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
