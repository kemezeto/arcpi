package dev.arcpi.android.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.arcpi.android.RemoteUiState
import dev.arcpi.kit.MessageSummary
import dev.arcpi.kit.PendingApprovalSummary
import dev.arcpi.kit.ToolCallSummary

@Composable
fun ConversationScreen(
    state: RemoteUiState,
    onBack: () -> Unit,
    onSend: (String, () -> Unit) -> Unit,
    onInterrupt: () -> Unit,
    onStop: () -> Unit,
    onResolveApproval: (String, String) -> Unit,
) {
    val palette = LocalArcPiPalette.current
    val session = state.sessions.find { it.id == state.activeSessionId }
    val running = session?.status == "running" || state.approvals.isNotEmpty()
    var draft by remember(state.activeSessionId) { mutableStateOf("") }
    val listState = rememberLazyListState()
    val toolsByMsg = remember(state.toolCalls) { state.toolCalls.groupBy { it.messageId.orEmpty() } }
    val hasStreaming = state.streamThinking.isNotBlank() || state.streamText.isNotBlank()
    val itemCount = state.messages.size + (if (hasStreaming) 1 else 0) + state.approvals.size

    LaunchedEffect(itemCount, state.streamText.length) {
        if (itemCount > 0) {
            listState.animateScrollToItem((itemCount - 1).coerceAtLeast(0))
        }
    }

    Column(modifier = Modifier.fillMaxSize().imePadding()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(palette.surface)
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
                    color = palette.muted,
                )
            }
        }
        HorizontalDivider(color = palette.line)

        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f).fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(10.dp),
            contentPadding = PaddingValues(12.dp),
        ) {
            items(state.messages, key = { it.id }) { msg ->
                MessageItemView(msg, toolsByMsg[msg.id].orEmpty())
            }
            if (hasStreaming) {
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

        HorizontalDivider(color = palette.line)
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .background(palette.surface)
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
                    TextButton(onClick = onInterrupt) { Text("中断", color = palette.warn) }
                    TextButton(onClick = onStop) { Text("停止", color = palette.err) }
                    Spacer(Modifier.width(4.dp))
                }
                Button(
                    onClick = {
                        val toSend = draft
                        onSend(toSend) { draft = "" }
                    },
                    enabled = draft.isNotBlank(),
                ) { Text("发送") }
            }
        }
    }
}

@Composable
private fun MessageItemView(msg: MessageSummary, tools: List<ToolCallSummary>) {
    val palette = LocalArcPiPalette.current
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
                color = if (isUser) palette.overlay else Color.Transparent,
                shape = RoundedCornerShape(12.dp),
                border = if (isUser) BorderStroke(1.dp, palette.line) else null,
            ) {
                Text(
                    msg.content,
                    modifier = Modifier.padding(
                        horizontal = if (isUser) 12.dp else 2.dp,
                        vertical = if (isUser) 8.dp else 2.dp,
                    ),
                    fontSize = 14.sp,
                    lineHeight = 21.sp,
                )
            }
        }
    }
}

@Composable
private fun CollapsibleTraceCard(title: String, body: String, defaultOpen: Boolean = false) {
    val palette = LocalArcPiPalette.current
    var open by remember { mutableStateOf(defaultOpen) }
    Card(
        modifier = Modifier.fillMaxWidth().clickable { open = !open },
        colors = CardDefaults.cardColors(containerColor = palette.surface),
        border = BorderStroke(1.dp, palette.line),
        shape = RoundedCornerShape(8.dp),
    ) {
        Column(modifier = Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                "${if (open) "▾" else "▸"} $title",
                fontSize = 12.sp,
                color = palette.muted,
                fontWeight = FontWeight.Medium,
            )
            if (open && body.isNotBlank()) {
                Text(
                    body.take(2000),
                    fontSize = 11.sp,
                    fontFamily = FontFamily.Monospace,
                    color = palette.muted,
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
    val palette = LocalArcPiPalette.current
    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = palette.surface),
        border = BorderStroke(1.dp, palette.warn.copy(alpha = 0.5f)),
        shape = RoundedCornerShape(12.dp),
    ) {
        Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("⚠ 需要权限确认 · ${approval.kind}", color = palette.warn, fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
            Text(approval.summary.ifBlank { approval.externalRequestId }, fontSize = 13.sp)
            if (approval.detailsJson.isNotBlank()) {
                Surface(color = palette.bg, shape = RoundedCornerShape(8.dp), modifier = Modifier.fillMaxWidth()) {
                    Text(
                        approval.detailsJson.take(1000),
                        modifier = Modifier.padding(8.dp),
                        fontSize = 11.sp,
                        fontFamily = FontFamily.Monospace,
                        color = palette.muted,
                    )
                }
            }
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
                OutlinedButton(onClick = onDeny) { Text("拒绝", color = palette.err) }
                Button(
                    onClick = onAllow,
                    colors = ButtonDefaults.buttonColors(containerColor = palette.ok, contentColor = palette.onOk),
                ) { Text("允许一次") }
            }
        }
    }
}
