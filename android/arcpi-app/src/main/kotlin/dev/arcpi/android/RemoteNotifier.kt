package dev.arcpi.android

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.content.ContextCompat

/**
 * Android 本地系统通知：在应用处于后台或非目标会话时提醒审批请求、回合完成与异常退出。
 */
class RemoteNotifier(private val context: Context) {
    private val manager: NotificationManager? =
        context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager

    init {
        ensureChannel()
    }

    private fun ensureChannel() {
        val nm = manager ?: return
        val existing = nm.getNotificationChannel(CHANNEL_ID)
        if (existing != null) return
        val channel = NotificationChannel(
            CHANNEL_ID,
            "ArcPi 远程会话提醒",
            NotificationManager.IMPORTANCE_HIGH,
        ).apply {
            description = "权限审批请求、回合完成与异常退出提醒"
        }
        nm.createNotificationChannel(channel)
    }

    private fun canPostNotifications(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return true
        return ContextCompat.checkSelfPermission(
            context,
            Manifest.permission.POST_NOTIFICATIONS,
        ) == PackageManager.PERMISSION_GRANTED
    }

    fun notifyApproval(sessionId: String, sessionTitle: String) {
        post(
            sessionId = sessionId,
            title = "需要权限确认 · $sessionTitle",
            body = "点击打开会话并处理审批请求",
            iconRes = android.R.drawable.ic_dialog_alert,
        )
    }

    fun notifyTurnCompleted(sessionId: String, sessionTitle: String) {
        post(
            sessionId = sessionId,
            title = "已完成 · $sessionTitle",
            body = "远程 Agent 本轮回复已结束",
            iconRes = android.R.drawable.stat_notify_chat,
        )
    }

    fun notifyTurnError(sessionId: String, sessionTitle: String, reason: String?) {
        val detail = reason?.trim().takeUnless { it.isNullOrEmpty() } ?: "远程 Agent 回合异常退出"
        post(
            sessionId = sessionId,
            title = "执行异常 · $sessionTitle",
            body = detail.take(180),
            iconRes = android.R.drawable.ic_dialog_alert,
        )
    }

    private fun post(sessionId: String, title: String, body: String, iconRes: Int) {
        val nm = manager ?: return
        if (!canPostNotifications()) return
        ensureChannel()
        val intent = Intent(context, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            putExtra(EXTRA_SESSION_ID, sessionId)
        }
        val pending = PendingIntent.getActivity(
            context,
            sessionId.hashCode(),
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val notification = Notification.Builder(context, CHANNEL_ID)
            .setSmallIcon(iconRes)
            .setContentTitle(title)
            .setContentText(body)
            .setAutoCancel(true)
            .setContentIntent(pending)
            .build()
        runCatching { nm.notify(sessionId.hashCode(), notification) }
    }

    companion object {
        const val CHANNEL_ID = "arcpi_remote_alerts"
        const val EXTRA_SESSION_ID = "dev.arcpi.android.EXTRA_SESSION_ID"
    }
}
