package dev.arcpi.android.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.arcpi.android.RemoteUiState
import dev.arcpi.kit.HostClientState

@Composable
fun PairingScreen(
    state: RemoteUiState,
    initialLink: String,
    onPair: (String, String) -> Unit,
) {
    val palette = LocalArcPiPalette.current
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
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(40.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(palette.accent.copy(alpha = 0.16f)),
                contentAlignment = Alignment.Center,
            ) {
                Text("A", color = palette.accent, fontWeight = FontWeight.Bold, fontSize = 20.sp)
            }
            Column {
                Text("ArcPi Remote", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.SemiBold)
                Text("端到端加密 · Noise IK/IKpsk1", style = MaterialTheme.typography.bodySmall, color = palette.muted)
            }
        }

        Card(
            colors = CardDefaults.cardColors(containerColor = palette.surface),
            border = BorderStroke(1.dp, palette.line),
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
                        colors = CardDefaults.cardColors(containerColor = palette.accent.copy(alpha = 0.14f)),
                        border = BorderStroke(1.dp, palette.accent.copy(alpha = 0.45f)),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(16.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Text("请在电脑「设置 › 远程控制」核对并允许", fontSize = 12.sp, color = palette.muted)
                            Text(
                                awaiting.verificationCode,
                                fontSize = 32.sp,
                                fontWeight = FontWeight.Bold,
                                color = palette.accent,
                                letterSpacing = 6.sp,
                                fontFamily = FontFamily.Monospace,
                            )
                            Text("主机：${awaiting.hostName}", fontSize = 12.sp, color = palette.muted)
                        }
                    }
                }

                state.error?.let {
                    Text(it, color = palette.err, style = MaterialTheme.typography.bodySmall)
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
