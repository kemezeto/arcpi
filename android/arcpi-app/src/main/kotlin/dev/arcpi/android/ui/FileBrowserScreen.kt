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
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.arcpi.android.RemoteUiState
import dev.arcpi.kit.FileReadResponse
import dev.arcpi.kit.RemoteFileEntry
import dev.arcpi.kit.SpaceSummary

@Composable
fun FileBrowserScreen(
    state: RemoteUiState,
    onBack: () -> Unit,
    onUp: () -> Unit,
    onRefresh: () -> Unit,
    onSwitchSpace: (SpaceSummary) -> Unit,
    onOpenEntry: (RemoteFileEntry) -> Unit,
    onClosePreview: () -> Unit,
) {
    val palette = LocalArcPiPalette.current
    val activeSpace = state.browsingSpace
    Column(modifier = Modifier.fillMaxSize()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(palette.surface)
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
                    color = palette.muted,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            TextButton(onClick = onUp, enabled = state.fileHistory.isNotEmpty()) { Text("上级", fontSize = 12.sp) }
            TextButton(onClick = onRefresh) { Text("刷新", fontSize = 12.sp) }
        }
        HorizontalDivider(color = palette.line)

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
                        border = BorderStroke(1.dp, if (selected) palette.accent else palette.line),
                    ) {
                        Text(
                            sp.name.ifBlank { sp.rootPath },
                            color = if (selected) palette.accent else palette.muted,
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
                Text("正在读取远端文件…", color = palette.muted, fontSize = 13.sp)
            }
            state.fileError != null -> Box(
                modifier = Modifier.fillMaxSize().padding(24.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(state.fileError, color = palette.err, fontSize = 13.sp)
            }
            state.fileEntries.isEmpty() -> Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text("目录为空", color = palette.muted, fontSize = 13.sp)
            }
            else -> LazyColumn(
                modifier = Modifier.fillMaxSize(),
                verticalArrangement = Arrangement.spacedBy(6.dp),
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
            ) {
                if (state.fileTruncated) {
                    item(key = "truncated") {
                        Text(
                            "条目过多，仅展示前 ${state.fileEntries.size} 项（只读）",
                            fontSize = 11.sp,
                            color = palette.warn,
                            modifier = Modifier.padding(bottom = 4.dp),
                        )
                    }
                }
                items(state.fileEntries, key = { it.path }) { entry ->
                    Card(
                        modifier = Modifier.fillMaxWidth().clickable { onOpenEntry(entry) },
                        colors = CardDefaults.cardColors(containerColor = palette.surface),
                        border = BorderStroke(1.dp, palette.line),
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
                                    color = palette.muted,
                                )
                            }
                            if (entry.isDir) {
                                Text("›", color = palette.muted, fontSize = 16.sp)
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
    val palette = LocalArcPiPalette.current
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
                Text("只读 · ${formatBytes(preview.sizeBytes)}", fontSize = 11.sp, color = palette.muted)
            }
        },
        text = {
            Surface(
                color = palette.bg,
                shape = RoundedCornerShape(8.dp),
                border = BorderStroke(1.dp, palette.line),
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
