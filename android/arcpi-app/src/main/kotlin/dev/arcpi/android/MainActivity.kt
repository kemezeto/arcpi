package dev.arcpi.android

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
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
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.arcpi.kit.FileReadResponse
import dev.arcpi.kit.HostClientState
import dev.arcpi.kit.MessageSummary
import dev.arcpi.kit.PendingApprovalSummary
import dev.arcpi.kit.ProfileSummary
import dev.arcpi.kit.RemoteFileEntry
import dev.arcpi.kit.SessionSummary
import dev.arcpi.kit.SpaceSummary
import dev.arcpi.kit.ToolCallSummary

private val ArcPiBg = Color(0xFF101012)
private val ArcPiSurface = Color(0xFF18191B)
private val ArcPiOverlay = Color(0xFF222326)
private val ArcPiLine = Color(0x1FFFFFFF)
private val ArcPiAccent = Color(0xFFFB923C)
private val ArcPiOk = Color(0xFF34D399)
private val ArcPiWarn = Color(0xFFFBBF24)
private val ArcPiErr = Color(0xFFF87171)
private val ArcPiMuted = Color(0xFFA1A1AA)

class MainActivity : ComponentActivity() {
    private lateinit var controller: RemoteController
    private val incomingLink = mutableStateOf("")
    private val notificationPermissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { _ -> }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        controller = RemoteController(this)
        requestNotificationPermissionIfNeeded()
        handleIntent(intent)
        setContent {
            ArcPiTheme {
                ArcPiAppRoot(controller = controller, deepLink = incomingLink.value)
            }
        }
    }

    override fun onStart() {
        super.onStart()
        controller.setAppInForeground(true)
    }

    override fun onStop() {
        controller.setAppInForeground(false)
        super.onStop()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIntent(intent)
    }

    private fun requestNotificationPermissionIfNeeded() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        val granted = ContextCompat.checkSelfPermission(
            this,
            Manifest.permission.POST_NOTIFICATIONS,
        ) == PackageManager.PERMISSION_GRANTED
        if (!granted) {
            notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    private fun handleIntent(intent: Intent?) {
        val data = intent?.dataString
        if (!data.isNullOrBlank() && data.contains("pair")) {
            incomingLink.value = data
        }
        val sessionId = intent?.getStringExtra(RemoteNotifier.EXTRA_SESSION_ID)
        if (!sessionId.isNullOrBlank()) {
            controller.openSessionFromNotification(sessionId)
        }
    }

    override fun onDestroy() {
        controller.dispose()
        super.onDestroy()
    }
}

@Composable
private fun ArcPiTheme(content: @Composable () -> Unit) {
    val colors = darkColorScheme(
        primary = ArcPiAccent,
        onPrimary = Color(0xFF141416),
        background = ArcPiBg,
        onBackground = Color(0xFFF4F4F5),
        surface = ArcPiSurface,
        onSurface = Color(0xFFF4F4F5),
        surfaceVariant = ArcPiOverlay,
        outline = ArcPiLine,
        error = ArcPiErr,
    )
    MaterialTheme(colorScheme = colors, content = content)
}

@Composable
private fun ArcPiAppRoot(controller: RemoteController, deepLink: String) {
    val state by controller.uiState.collectAsStateWithLifecycle()
    val snackbar = remember { SnackbarHostState() }

    LaunchedEffect(state.toast) {
        val msg = state.toast ?: return@LaunchedEffect
        snackbar.showSnackbar(msg)
        controller.clearToast()
    }

    Scaffold(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding()
            .navigationBarsPadding(),
        containerColor = ArcPiBg,
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        Surface(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
            color = ArcPiBg,
        ) {
            when {
                state.pairedHost == null -> PairingScreen(
                    state = state,
                    initialLink = deepLink,
                    onPair = controller::startPairing,
                )
                state.browsingSpace != null -> FileBrowserScreen(
                    state = state,
                    onBack = controller::closeFileBrowser,
                    onUp = controller::navigateFilesUp,
                    onRefresh = controller::refreshFileDir,
                    onSwitchSpace = controller::openFileBrowser,
                    onOpenEntry = controller::openFilePreview,
                    onClosePreview = controller::closeFilePreview,
                )
                state.activeSessionId == null -> SessionInboxScreen(
                    state = state,
                    onRefresh = controller::refreshAll,
                    onOpenSession = controller::openSession,
                    onCreateSession = controller::createSession,
                    onOpenFiles = controller::openFileBrowser,
                    onUnpair = { controller.unpair("已解除配对") },
                )
                else -> ConversationScreen(
                    state = state,
                    onBack = controller::closeSessionView,
                    onSend = controller::sendMessage,
                    onInterrupt = controller::interruptActive,
                    onStop = controller::stopActive,
                    onResolveApproval = controller::resolveApproval,
                )
            }
        }
    }
}

@Composable
private fun PairingScreen(
    state: RemoteUiState,
    initialLink: String,
    onPair: (String, String) -> Unit,
) {
    var link by remember(initialLink) { mutableStateOf(initialLink) }
    var deviceName by remember { mutableStateOf(state.defaultDeviceName) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Spacer(Modifier.height(12.dp))
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(
                modifier = Modifier
                    .size(40.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(ArcPiAccent.copy(alpha = 0.16f)),
                contentAlignment = Alignment.Center,
            ) {
                Text("A", color = ArcPiAccent, fontWeight = FontWeight.Bold, fontSize = 20.sp)
            }
            Column {
                Text("ArcPi Remote", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.SemiBold)
                Text("端到端加密 · Noise IK/IKpsk1", style = MaterialTheme.typography.bodySmall, color = ArcPiMuted)
            }
        }

        Card(
            colors = CardDefaults.cardColors(containerColor = ArcPiSurface),
            border = BorderStroke(1.dp, ArcPiLine),
            shape = RoundedCornerShape(16.dp),
        ) {
            Column(
                modifier = Modifier.padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                OutlinedTextField(
                    value = link,
                    onValueChange = { link = it },
                    label = { Text("配对链接（arcpi://pair#… 或网页链接）") },
                    modifier = Modifier.fillMaxWidth(),
                    minLines = 3,
                    textStyle = TextStyle(fontFamily = FontFamily.Monospace, fontSize = 12.sp),
                )
                OutlinedTextField(
                    value = deviceName,
                    onValueChange = { deviceName = it },
                    label = { Text("本机设备名称") },
                    modifier = Modifier.fillMaxWidth(),
                    singleLine = true,
                )

                val awaiting = state.connectionState as? HostClientState.AwaitingPairingConfirm
                if (awaiting != null) {
                    Card(
                        colors = CardDefaults.cardColors(containerColor = ArcPiAccent.copy(alpha = 0.14f)),
                        border = BorderStroke(1.dp, ArcPiAccent.copy(alpha = 0.45f)),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(16.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Text("请在电脑「设置 › 远程控制」核对并允许", fontSize = 12.sp, color = ArcPiMuted)
                            Text(
                                awaiting.verificationCode,
                                fontSize = 32.sp,
                                fontWeight = FontWeight.Bold,
                                color = ArcPiAccent,
                                letterSpacing = 6.sp,
                                fontFamily = FontFamily.Monospace,
                            )
                            Text("主机：${awaiting.hostName}", fontSize = 12.sp, color = ArcPiMuted)
                        }
                    }
                }

                state.error?.let {
                    Text(it, color = ArcPiErr, style = MaterialTheme.typography.bodySmall)
                }

                Button(
                    onClick = { onPair(link, deviceName) },
                    enabled = link.isNotBlank() && !state.busy,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(if (state.busy) "正在建立加密通道…" else "开始加密配对")
                }
            }
        }
    }
}

@Composable
private fun SessionInboxScreen(
    state: RemoteUiState,
    onRefresh: () -> Unit,
    onOpenSession: (String) -> Unit,
    onCreateSession: (SpaceSummary, String, String, String?) -> Unit,
    onOpenFiles: (SpaceSummary) -> Unit,
    onUnpair: () -> Unit,
) {
    var showCreate by remember { mutableStateOf(false) }
    var showPickSpace by remember { mutableStateOf(false) }
    var confirmUnpair by remember { mutableStateOf(false) }
    val totalPending = state.pendingCountBySession.values.sum()

    Column(modifier = Modifier.fillMaxSize()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(ArcPiSurface)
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
                    Text("解绑", color = ArcPiErr, fontSize = 12.sp)
                }
            }
        }
        HorizontalDivider(color = ArcPiLine)

        if (totalPending > 0) {
            val targetId = state.pendingCountBySession.entries.firstOrNull { it.value > 0 }?.key
            Surface(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(enabled = targetId != null) { targetId?.let(onOpenSession) },
                color = ArcPiWarn.copy(alpha = 0.14f),
            ) {
                Text(
                    "有 $totalPending 个权限审批等待处理 · 点击进入",
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
                    color = ArcPiWarn,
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
            Text("会话列表（${state.sessions.size}）", color = ArcPiMuted, fontSize = 13.sp)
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
                Text("暂无会话，点击右上角「+ 新建会话」", color = ArcPiMuted)
            }
        } else {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                verticalArrangement = Arrangement.spacedBy(8.dp),
                contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 12.dp, vertical = 4.dp),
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
                            color = ArcPiOverlay,
                            border = BorderStroke(1.dp, ArcPiLine),
                        ) {
                            Column(modifier = Modifier.padding(10.dp)) {
                                Text(sp.name.ifBlank { sp.rootPath }, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text(sp.rootPath, fontSize = 11.sp, color = ArcPiMuted, maxLines = 1, overflow = TextOverflow.Ellipsis)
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
                    colors = ButtonDefaults.buttonColors(containerColor = ArcPiErr),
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
    val (color, label) = when (state) {
        is HostClientState.Connected -> ArcPiOk to "已加密连接 · ${state.address}"
        is HostClientState.Connecting -> ArcPiWarn to "连接中…"
        is HostClientState.AwaitingPairingConfirm -> ArcPiAccent to "等待电脑确认"
        is HostClientState.Error -> ArcPiErr to state.message
        HostClientState.Disconnected -> ArcPiMuted to "未连接（自动重连中）"
    }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Box(modifier = Modifier.size(7.dp).clip(CircleShape).background(color))
        Text(label, color = color, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun SessionRow(session: SessionSummary, pendingCount: Int, onClick: () -> Unit) {
    val effectiveStatus = if (pendingCount > 0) "waiting_approval" else session.status
    val dotColor = when (effectiveStatus) {
        "running" -> ArcPiAccent
        "waiting_approval" -> ArcPiWarn
        "done" -> ArcPiOk
        "error" -> ArcPiErr
        else -> ArcPiMuted
    }
    Card(
        modifier = Modifier.fillMaxWidth().clickable(onClick = onClick),
        colors = CardDefaults.cardColors(containerColor = ArcPiSurface),
        border = BorderStroke(1.dp, if (pendingCount > 0) ArcPiWarn.copy(alpha = 0.5f) else ArcPiLine),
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
                    color = ArcPiMuted,
                )
            }
            if (pendingCount > 0) {
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(999.dp))
                        .background(ArcPiWarn.copy(alpha = 0.18f))
                        .padding(horizontal = 8.dp, vertical = 2.dp),
                ) {
                    Text("$pendingCount 待审批", fontSize = 11.sp, color = ArcPiWarn, fontWeight = FontWeight.Medium)
                }
            }
        }
    }
}

@Composable
private fun ConversationScreen(
    state: RemoteUiState,
    onBack: () -> Unit,
    onSend: (String) -> Unit,
    onInterrupt: () -> Unit,
    onStop: () -> Unit,
    onResolveApproval: (String, String) -> Unit,
) {
    val session = state.sessions.find { it.id == state.activeSessionId }
    val running = session?.status == "running" || state.approvals.isNotEmpty()
    var draft by remember { mutableStateOf("") }
    val listState = rememberLazyListState()
    val toolsByMsg = remember(state.toolCalls) { state.toolCalls.groupBy { it.messageId.orEmpty() } }

    LaunchedEffect(state.messages.size, state.streamText.length, state.approvals.size) {
        val total = state.messages.size + state.approvals.size + 2
        if (total > 0) listState.animateScrollToItem(total - 1)
    }

    Column(modifier = Modifier.fillMaxSize().imePadding()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(ArcPiSurface)
                .padding(horizontal = 8.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            TextButton(onClick = onBack) { Text("‹ 返回") }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    session?.title?.ifBlank { "会话" } ?: "会话",
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    statusText(if (state.approvals.isNotEmpty()) "waiting_approval" else (session?.status ?: "idle")),
                    fontSize = 11.sp,
                    color = ArcPiMuted,
                )
            }
        }
        HorizontalDivider(color = ArcPiLine)

        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f).fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(10.dp),
            contentPadding = androidx.compose.foundation.layout.PaddingValues(12.dp),
        ) {
            items(state.messages, key = { it.id }) { msg ->
                MessageItemView(msg, toolsByMsg[msg.id].orEmpty())
            }
            if (state.streamThinking.isNotBlank() || state.streamText.isNotBlank()) {
                item(key = "streaming") {
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (state.streamThinking.isNotBlank()) {
                            CollapsibleTraceCard("思考中…", state.streamThinking, defaultOpen = true)
                        }
                        if (state.streamText.isNotBlank()) {
                            Text(state.streamText, fontSize = 14.sp, lineHeight = 21.sp)
                        }
                    }
                }
            }
            items(state.approvals, key = { it.externalRequestId }) { ap ->
                ApprovalCardView(
                    approval = ap,
                    onDeny = { onResolveApproval(ap.externalRequestId, "deny") },
                    onAllow = { onResolveApproval(ap.externalRequestId, "allow_once") },
                )
            }
        }

        HorizontalDivider(color = ArcPiLine)
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .background(ArcPiSurface)
                .padding(10.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedTextField(
                value = draft,
                onValueChange = { draft = it },
                placeholder = { Text("输入消息发送到电脑上的 Agent…") },
                modifier = Modifier.fillMaxWidth(),
                maxLines = 4,
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.End,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (running) {
                    TextButton(onClick = onInterrupt) { Text("中断", color = ArcPiWarn) }
                    TextButton(onClick = onStop) { Text("停止", color = ArcPiErr) }
                    Spacer(Modifier.width(4.dp))
                }
                Button(
                    onClick = {
                        onSend(draft)
                        draft = ""
                    },
                    enabled = draft.isNotBlank(),
                ) { Text("发送") }
            }
        }
    }
}

@Composable
private fun MessageItemView(msg: MessageSummary, tools: List<ToolCallSummary>) {
    val isUser = msg.role == "user"
    Column(
        modifier = Modifier.fillMaxWidth(),
        horizontalAlignment = if (isUser) Alignment.End else Alignment.Start,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (msg.thinking.isNotBlank()) {
            CollapsibleTraceCard("思考过程", msg.thinking)
        }
        tools.forEach { tc ->
            val body = buildString {
                if (tc.inputJson.isNotBlank()) appendLine("参数：\n${tc.inputJson}")
                if (tc.outputText.isNotBlank()) appendLine("输出：\n${tc.outputText}")
            }
            CollapsibleTraceCard("工具 · ${tc.name} (${tc.status})", body)
        }
        if (msg.content.isNotBlank()) {
            Surface(
                color = if (isUser) ArcPiOverlay else Color.Transparent,
                shape = RoundedCornerShape(12.dp),
                border = if (isUser) BorderStroke(1.dp, ArcPiLine) else null,
            ) {
                Text(
                    msg.content,
                    modifier = Modifier.padding(horizontal = if (isUser) 12.dp else 2.dp, vertical = if (isUser) 8.dp else 2.dp),
                    fontSize = 14.sp,
                    lineHeight = 21.sp,
                )
            }
        }
    }
}

@Composable
private fun CollapsibleTraceCard(title: String, body: String, defaultOpen: Boolean = false) {
    var open by remember { mutableStateOf(defaultOpen) }
    Card(
        modifier = Modifier.fillMaxWidth().clickable { open = !open },
        colors = CardDefaults.cardColors(containerColor = ArcPiSurface),
        border = BorderStroke(1.dp, ArcPiLine),
        shape = RoundedCornerShape(8.dp),
    ) {
        Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text("${if (open) "▾" else "▸"} $title", fontSize = 12.sp, color = ArcPiMuted, fontWeight = FontWeight.Medium)
            if (open && body.isNotBlank()) {
                Text(
                    body.take(2000),
                    fontSize = 11.sp,
                    fontFamily = FontFamily.Monospace,
                    color = ArcPiMuted,
                )
            }
        }
    }
}

@Composable
private fun ApprovalCardView(
    approval: PendingApprovalSummary,
    onDeny: () -> Unit,
    onAllow: () -> Unit,
) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = ArcPiSurface),
        border = BorderStroke(1.dp, ArcPiWarn.copy(alpha = 0.5f)),
        shape = RoundedCornerShape(12.dp),
    ) {
        Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("⚠ 需要权限确认 · ${approval.kind}", color = ArcPiWarn, fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
            Text(approval.summary.ifBlank { approval.externalRequestId }, fontSize = 13.sp)
            if (approval.detailsJson.isNotBlank()) {
                Surface(color = ArcPiBg, shape = RoundedCornerShape(8.dp), modifier = Modifier.fillMaxWidth()) {
                    Text(
                        approval.detailsJson.take(1000),
                        modifier = Modifier.padding(8.dp),
                        fontSize = 11.sp,
                        fontFamily = FontFamily.Monospace,
                        color = ArcPiMuted,
                    )
                }
            }
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
                OutlinedButton(onClick = onDeny) { Text("拒绝", color = ArcPiErr) }
                Button(
                    onClick = onAllow,
                    colors = ButtonDefaults.buttonColors(containerColor = ArcPiOk, contentColor = Color(0xFF062018)),
                ) { Text("允许一次") }
            }
        }
    }
}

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
private fun CreateSessionDialog(
    spaces: List<SpaceSummary>,
    profiles: List<ProfileSummary>,
    onDismiss: () -> Unit,
    onCreate: (SpaceSummary, String, String, String?) -> Unit,
) {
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
                    Text("电脑端尚未打开任何项目目录。", color = ArcPiMuted, fontSize = 13.sp)
                } else {
                    Text("选择项目", fontSize = 12.sp, color = ArcPiMuted)
                    spaces.take(8).forEach { sp ->
                        val active = sp.id == selectedSpace?.id
                        Surface(
                            modifier = Modifier.fillMaxWidth().clickable { selectedSpace = sp },
                            shape = RoundedCornerShape(8.dp),
                            color = if (active) ArcPiAccent.copy(alpha = 0.16f) else ArcPiOverlay,
                            border = BorderStroke(1.dp, if (active) ArcPiAccent else ArcPiLine),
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
                    Text("选择 Agent", fontSize = 12.sp, color = ArcPiMuted)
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
                                    color = if (active) ArcPiAccent.copy(alpha = 0.16f) else ArcPiOverlay,
                                    border = BorderStroke(1.dp, if (active) ArcPiAccent else ArcPiLine),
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
                                                color = if (active) ArcPiAccent else MaterialTheme.colorScheme.onSurface,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                            Text(
                                                listOfNotNull(profile.kind, profile.detectedVersion).joinToString(" · "),
                                                fontSize = 11.sp,
                                                color = ArcPiMuted,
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
                                    border = BorderStroke(1.dp, if (active) ArcPiAccent else ArcPiLine),
                                ) {
                                    Text(label, color = if (active) ArcPiAccent else ArcPiMuted, fontSize = 12.sp)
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

@Composable
private fun FileBrowserScreen(
    state: RemoteUiState,
    onBack: () -> Unit,
    onUp: () -> Unit,
    onRefresh: () -> Unit,
    onSwitchSpace: (SpaceSummary) -> Unit,
    onOpenEntry: (RemoteFileEntry) -> Unit,
    onClosePreview: () -> Unit,
) {
    val activeSpace = state.browsingSpace
    Column(modifier = Modifier.fillMaxSize()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(ArcPiSurface)
                .padding(horizontal = 8.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            TextButton(onClick = onBack) { Text("‹ 返回") }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    activeSpace?.name?.ifBlank { "项目文件" } ?: "项目文件",
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    state.filePath.ifBlank { activeSpace?.rootPath.orEmpty() },
                    fontSize = 11.sp,
                    color = ArcPiMuted,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            TextButton(onClick = onUp, enabled = state.fileHistory.isNotEmpty()) { Text("上级", fontSize = 12.sp) }
            TextButton(onClick = onRefresh) { Text("刷新", fontSize = 12.sp) }
        }
        HorizontalDivider(color = ArcPiLine)

        if (state.spaces.size > 1) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 12.dp, vertical = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                state.spaces.forEach { sp ->
                    val selected = sp.id == activeSpace?.id
                    OutlinedButton(
                        onClick = { if (!selected) onSwitchSpace(sp) },
                        border = BorderStroke(1.dp, if (selected) ArcPiAccent else ArcPiLine),
                    ) {
                        Text(
                            sp.name.ifBlank { sp.rootPath },
                            color = if (selected) ArcPiAccent else ArcPiMuted,
                            fontSize = 11.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }

        when {
            state.fileLoading -> Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text("正在读取远端文件…", color = ArcPiMuted, fontSize = 13.sp)
            }
            state.fileError != null -> Box(
                modifier = Modifier.fillMaxSize().padding(24.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(state.fileError, color = ArcPiErr, fontSize = 13.sp)
            }
            state.fileEntries.isEmpty() -> Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text("目录为空", color = ArcPiMuted, fontSize = 13.sp)
            }
            else -> LazyColumn(
                modifier = Modifier.fillMaxSize(),
                verticalArrangement = Arrangement.spacedBy(6.dp),
                contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 12.dp, vertical = 8.dp),
            ) {
                if (state.fileTruncated) {
                    item(key = "truncated") {
                        Text(
                            "条目过多，仅展示前 ${state.fileEntries.size} 项（只读）",
                            fontSize = 11.sp,
                            color = ArcPiWarn,
                            modifier = Modifier.padding(bottom = 4.dp),
                        )
                    }
                }
                items(state.fileEntries, key = { it.path }) { entry ->
                    Card(
                        modifier = Modifier.fillMaxWidth().clickable { onOpenEntry(entry) },
                        colors = CardDefaults.cardColors(containerColor = ArcPiSurface),
                        border = BorderStroke(1.dp, ArcPiLine),
                        shape = RoundedCornerShape(10.dp),
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Text(if (entry.isDir) "📁" else "📄", fontSize = 15.sp)
                            Column(modifier = Modifier.weight(1f)) {
                                Text(entry.name, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text(
                                    if (entry.isDir) "目录" else formatBytes(entry.sizeBytes),
                                    fontSize = 11.sp,
                                    color = ArcPiMuted,
                                )
                            }
                            if (entry.isDir) {
                                Text("›", color = ArcPiMuted, fontSize = 16.sp)
                            }
                        }
                    }
                }
            }
        }
    }

    state.filePreview?.let { preview ->
        FilePreviewDialog(preview = preview, onDismiss = onClosePreview)
    }
}

@Composable
private fun FilePreviewDialog(preview: FileReadResponse, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = {
            Column {
                Text(
                    preview.path.substringAfterLast('/').substringAfterLast('\\').ifBlank { preview.path },
                    fontSize = 15.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text("只读 · ${formatBytes(preview.sizeBytes)}", fontSize = 11.sp, color = ArcPiMuted)
            }
        },
        text = {
            Surface(
                color = ArcPiBg,
                shape = RoundedCornerShape(8.dp),
                border = BorderStroke(1.dp, ArcPiLine),
                modifier = Modifier.fillMaxWidth().height(360.dp),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .verticalScroll(rememberScrollState())
                        .horizontalScroll(rememberScrollState())
                        .padding(10.dp),
                ) {
                    Text(
                        preview.content.ifEmpty { "（空文件）" },
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                        lineHeight = 16.sp,
                    )
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("关闭") }
        },
    )
}

private fun formatBytes(bytes: Long): String = when {
    bytes < 1024 -> "${bytes} B"
    bytes < 1024 * 1024 -> String.format("%.1f KB", bytes / 1024.0)
    else -> String.format("%.1f MB", bytes / (1024.0 * 1024.0))
}

private fun statusText(status: String): String = when (status) {
    "idle" -> "空闲"
    "running" -> "运行中"
    "waiting_approval" -> "待审批"
    "done" -> "已完成"
    "error" -> "异常"
    else -> status
}
