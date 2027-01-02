package dev.arcpi.android.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.arcpi.android.RemoteUiState
import dev.arcpi.kit.HostClientState
import dev.arcpi.kit.ProfileSummary
import dev.arcpi.kit.SessionSummary
import dev.arcpi.kit.SpaceSummary

private val FallbackAgents = listOf(
    "claude" to "Claude",
    "codex" to "Codex",
    "pi" to "Pi",
    "gemini" to "Gemini",
    "opencode" to "OpenCode",
    "copilot" to "Copilot",
    "qwen" to "Qwen",
    "kimi" to "Kimi",
    "cursor" to "Cursor",
    "codebuddy" to "Codebuddy",
    "trae" to "Trae",
)

@Composable
fun SessionInboxScreen(
    state: RemoteUiState,
    onRefresh: () -> Unit,
    onOpenSession: (String) -> Unit,
    onCreateSession: (SpaceSummary, String, String, String?) -> Unit,
    onOpenFiles: (SpaceSummary) -> Unit,
    onUnpair: () -> Unit,
) {
    val palette = LocalArcPiPalette.current
    var showCreate by remember { mutableStateOf(false) }
    var showPickSpace by remember { mutableStateOf(false) }
    var confirmUnpair by remember { mutableStateOf(false) }
    val totalPending = state.pendingCountBySession.values.sum()

    Column(modifier = Modifier.fillMaxSize()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(palette.surface)
                .padding(horizontal = 16.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    state.pairedHost?.hostName ?: "ArcPi",
                    fontWeight = FontWeight.SemiBold,
                    fontSize = 16.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                ConnectionBadge(state.connectionState)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = onRefresh) { Text("刷新", fontSize = 12.sp) }
                TextButton(onClick = { confirmUnpair = true }) {
                    Text("解绑", color = palette.err, fontSize = 12.sp)
                }
            }
        }
        HorizontalDivider(color = palette.line)

        if (totalPending > 0) {
            val targetId = state.pendingCountBySession.entries.firstOrNull { it.value > 0 }?.key
            Surface(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(enabled = targetId != null) { targetId?.let(onOpenSession) },
                color = palette.warn.copy(alpha = 0.14f),
            ) {
                Text(
                    "有 $totalPending 个权限审批等待处理 · 点击进入",
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
                    color = palette.warn,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Medium,
                )
            }
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 10.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("会话列表（${state.sessions.size}）", color = palette.muted, fontSize = 13.sp)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(
                    onClick = {
                        when (state.spaces.size) {
                            0 -> Unit
                            1 -> onOpenFiles(state.spaces.first())
                            else -> showPickSpace = true
                        }
                    },
                    enabled = state.spaces.isNotEmpty(),
                ) { Text("文件", fontSize = 12.sp) }
                Button(onClick = { showCreate = true }) { Text("+ 新建会话", fontSize = 12.sp) }
            }
        }

        if (state.sessions.isEmpty()) {
            Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text("暂无会话，点击右上角「+ 新建会话」", color = palette.muted)
            }
        } else {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                verticalArrangement = Arrangement.spacedBy(8.dp),
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
            ) {
                items(state.sessions, key = { it.id }) { sess ->
                    val pending = state.pendingCountBySession[sess.id] ?: 0
                    SessionRow(sess, pending, onClick = { onOpenSession(sess.id) })
                }
            }
        }
    }

    if (showCreate) {
        CreateSessionDialog(
            spaces = state.spaces,
            profiles = state.profiles,
            onDismiss = { showCreate = false },
            onCreate = { space, kind, title, profileId ->
                showCreate = false
                onCreateSession(space, kind, title, profileId)
            },
        )
    }

    if (showPickSpace) {
        AlertDialog(
            onDismissRequest = { showPickSpace = false },
            title = { Text("选择要浏览的项目") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    state.spaces.forEach { sp ->
                        Surface(
                            modifier = Modifier.fillMaxWidth().clickable {
                                showPickSpace = false
                                onOpenFiles(sp)
                            },
                            shape = RoundedCornerShape(8.dp),
                            color = palette.overlay,
                            border = BorderStroke(1.dp, palette.line),
                        ) {
                            Column(modifier = Modifier.padding(10.dp)) {
                                Text(sp.name.ifBlank { sp.rootPath }, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text(sp.rootPath, fontSize = 11.sp, color = palette.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { showPickSpace = false }) { Text("关闭") }
            },
        )
    }

    if (confirmUnpair) {
        AlertDialog(
            onDismissRequest = { confirmUnpair = false },
            title = { Text("解除配对") },
            text = { Text("确认清除本机保存的主机配对信息？") },
            confirmButton = {
                Button(
                    onClick = {
                        confirmUnpair = false
                        onUnpair()
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = palette.err),
                ) { Text("解除配对") }
            },
            dismissButton = {
                TextButton(onClick = { confirmUnpair = false }) { Text("取消") }
            },
        )
    }
}

@Composable
private fun ConnectionBadge(state: HostClientState) {
    val palette = LocalArcPiPalette.current
    val (color, label) = when (state) {
        is HostClientState.Connected -> palette.ok to "已加密连接 · ${state.address}"
        is HostClientState.Connecting -> palette.warn to "连接中…"
        is HostClientState.AwaitingPairingConfirm -> palette.accent to "等待电脑确认"
        is HostClientState.Error -> palette.err to state.message
        HostClientState.Disconnected -> palette.muted to "未连接（自动重连中）"
    }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Box(modifier = Modifier.size(7.dp).clip(CircleShape).background(color))
        Text(label, color = color, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun SessionRow(session: SessionSummary, pendingCount: Int, onClick: () -> Unit) {
    val palette = LocalArcPiPalette.current
    val effectiveStatus = if (pendingCount > 0) "waiting_approval" else session.status
    val dotColor = when (effectiveStatus) {
        "running" -> palette.accent
        "waiting_approval" -> palette.warn
        "done" -> palette.ok
        "error" -> palette.err
        else -> palette.muted
    }
    Card(
        modifier = Modifier.fillMaxWidth().clickable(onClick = onClick),
        colors = CardDefaults.cardColors(containerColor = palette.surface),
        border = BorderStroke(1.dp, if (pendingCount > 0) palette.warn.copy(alpha = 0.5f) else palette.line),
        shape = RoundedCornerShape(12.dp),
    ) {
        Row(
            modifier = Modifier.padding(14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Box(modifier = Modifier.size(8.dp).clip(CircleShape).background(dotColor))
            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(
                    session.title.ifBlank { "未命名会话" },
                    fontWeight = FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    "${session.agentKind} · ${statusText(effectiveStatus)}",
                    fontSize = 12.sp,
                    color = palette.muted,
                )
            }
            if (pendingCount > 0) {
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(999.dp))
                        .background(palette.warn.copy(alpha = 0.18f))
                        .padding(horizontal = 8.dp, vertical = 2.dp),
                ) {
                    Text("$pendingCount 待审批", fontSize = 11.sp, color = palette.warn, fontWeight = FontWeight.Medium)
                }
            }
        }
    }
}

@Composable
private fun CreateSessionDialog(
    spaces: List<SpaceSummary>,
    profiles: List<ProfileSummary>,
    onDismiss: () -> Unit,
    onCreate: (SpaceSummary, String, String, String?) -> Unit,
) {
    val palette = LocalArcPiPalette.current
    var selectedSpace by remember { mutableStateOf(spaces.firstOrNull()) }
    var selectedProfile by remember(profiles) { mutableStateOf(profiles.firstOrNull()) }
    var agentKind by remember(profiles) { mutableStateOf(profiles.firstOrNull()?.kind ?: "claude") }
    var title by remember { mutableStateOf("") }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("新建远程会话") },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                if (spaces.isEmpty()) {
                    Text("电脑端尚未打开任何项目目录。", color = palette.muted, fontSize = 13.sp)
                } else {
                    Text("选择项目", fontSize = 12.sp, color = palette.muted)
                    spaces.take(8).forEach { sp ->
                        val active = sp.id == selectedSpace?.id
                        Surface(
                            modifier = Modifier.fillMaxWidth().clickable { selectedSpace = sp },
                            shape = RoundedCornerShape(8.dp),
                            color = if (active) palette.accent.copy(alpha = 0.16f) else palette.overlay,
                            border = BorderStroke(1.dp, if (active) palette.accent else palette.line),
                        ) {
                            Text(
                                sp.name.ifBlank { sp.rootPath },
                                modifier = Modifier.padding(10.dp),
                                fontSize = 13.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                    Text("选择 Agent", fontSize = 12.sp, color = palette.muted)
                    if (profiles.isNotEmpty()) {
                        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            profiles.forEach { profile ->
                                val active = selectedProfile?.id == profile.id
                                Surface(
                                    modifier = Modifier.fillMaxWidth().clickable {
                                        selectedProfile = profile
                                        agentKind = profile.kind
                                    },
                                    shape = RoundedCornerShape(8.dp),
                                    color = if (active) palette.accent.copy(alpha = 0.16f) else palette.overlay,
                                    border = BorderStroke(1.dp, if (active) palette.accent else palette.line),
                                ) {
                                    Row(
                                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Column(modifier = Modifier.weight(1f)) {
                                            Text(
                                                profile.name.ifBlank { profile.kind },
                                                fontSize = 13.sp,
                                                color = if (active) palette.accent else MaterialTheme.colorScheme.onSurface,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                            Text(
                                                listOfNotNull(profile.kind, profile.detectedVersion).joinToString(" · "),
                                                fontSize = 11.sp,
                                                color = palette.muted,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        Row(
                            modifier = Modifier.horizontalScroll(rememberScrollState()),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            FallbackAgents.forEach { (k, label) ->
                                val active = agentKind == k
                                OutlinedButton(
                                    onClick = { agentKind = k },
                                    border = BorderStroke(1.dp, if (active) palette.accent else palette.line),
                                ) {
                                    Text(label, color = if (active) palette.accent else palette.muted, fontSize = 12.sp)
                                }
                            }
                        }
                    }
                    OutlinedTextField(
                        value = title,
                        onValueChange = { title = it },
                        label = { Text("标题（可选）") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
        },
        confirmButton = {
            Button(
                onClick = { selectedSpace?.let { onCreate(it, agentKind, title, selectedProfile?.id) } },
                enabled = selectedSpace != null,
            ) { Text("创建") }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("取消") }
        },
    )
}
