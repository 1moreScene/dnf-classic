package org.dnfclassic.client;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.util.Log;
import android.widget.ProgressBar;
import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.zip.*;

// 在进入 NativeActivity 前准备 Rust 文件系统所需的资源，避免首启阻塞系统事件。
public final class Launcher extends Activity {
    /** 只在工作线程展开安装包，首次启动显示系统进度指示器。 */
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        if (!isTaskRoot()) {
            finish();
            return;
        }
        setContentView(new ProgressBar(this));
        new Thread(() -> {
            try {
                install(getPackageResourcePath(), getFilesDir().toPath());
                runOnUiThread(() -> {
                    if (!isFinishing() && !isDestroyed()) {
                        startActivity(new Intent(this, Game.class));
                        finish();
                    }
                });
            } catch (IOException e) {
                Log.e("DNF", "Asset installation", e);
                runOnUiThread(this::finish);
            }
        }).start();
    }

    /** 同一 APK 复用已安装的文件。中断时保留用户设置，下次启动重试未完成的安装。 */
    static synchronized void install(String apk, Path base) throws IOException {
        Path marker = base.resolve("installed");
        byte[] version = apk.getBytes(java.nio.charset.StandardCharsets.UTF_8);
        if (Files.isRegularFile(marker) && Arrays.equals(version, Files.readAllBytes(marker))) return;
        Files.deleteIfExists(marker);
        Path root = base.resolve("dnf-client");
        Path tmp = base.resolve("install.tmp");
        byte[] buffer = new byte[262144];
        try (ZipFile zip = new ZipFile(apk)) {
            Enumeration<? extends ZipEntry> entries = zip.entries();
            while (entries.hasMoreElements()) {
                ZipEntry entry = entries.nextElement();
                String name = entry.getName();
                if (entry.isDirectory() || !name.startsWith("assets/dnf-client/")) continue;
                Path path = base.resolve(name.substring("assets/".length())).normalize();
                if (!path.startsWith(root)) throw new IOException(name);
                Files.createDirectories(path.getParent());
                CRC32 crc = new CRC32();
                try (InputStream in = zip.getInputStream(entry);
                     OutputStream out = new FileOutputStream(tmp.toFile())) {
                    int count;
                    while ((count = in.read(buffer)) != -1) {
                        crc.update(buffer, 0, count);
                        out.write(buffer, 0, count);
                    }
                }
                if (crc.getValue() != entry.getCrc()) throw new IOException(name);
                Files.move(tmp, path, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
            }
        }
        Files.write(marker, version);
    }
}
