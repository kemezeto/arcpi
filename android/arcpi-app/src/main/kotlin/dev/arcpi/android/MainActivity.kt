package dev.arcpi.android

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import dev.arcpi.kit.PairingException
import dev.arcpi.kit.PairingPayload

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            ArcPiTheme {
                Surface(modifier = Modifier.fillMaxSize()) {
                    PairingPreviewScreen()
                }
            }
        }
    }
}

@Composable
private fun ArcPiTheme(content: @Composable () -> Unit) {
    val colors = darkColorScheme(
        primary = Color(0xFF5CC8FF),
        onPrimary = Color(0xFF06202C),
        background = Color(0xFF0E1116),
        onBackground = Color(0xFFE7EBF1),
        surface = Color(0xFF151A22),
        onSurface = Color(0xFFE7EBF1),
        outline = Color(0xFF283140),
    )
    MaterialTheme(colorScheme = colors, content = content)
}

@Composable
private fun PairingPreviewScreen() {
    var link by remember { mutableStateOf("") }
    var result by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text("ArcPi", style = MaterialTheme.typography.headlineMedium)
        Text(
            "Android 伴生端 · P2 骨架",
            style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.primary,
        )
        Text(
            "当前阶段验证配对链接解析；Noise 加密连接、会话列表与审批将在后续阶段接入。",
            style = MaterialTheme.typography.bodySmall,
        )
        OutlinedTextField(
            value = link,
            onValueChange = {
                link = it
                error = null
            },
            label = { Text("桌面端配对链接（arcpi://pair#…）") },
            modifier = Modifier.fillMaxWidth(),
            minLines = 3,
            textStyle = TextStyle(fontFamily = FontFamily.Monospace),
        )
        Button(
            onClick = {
                result = null
                error = null
                try {
                    val payload = PairingPayload.fromLink(link)
                    result = buildString {
                        appendLine("主机：${payload.hostName}")
                        appendLine("地址：${payload.addresses.joinToString(", ")}")
                        appendLine("公钥：${payload.hostPublicKey.take(16)}…")
                        appendLine("过期时间：${payload.expiresAtMs}")
                    }
                } catch (exc: PairingException) {
                    error = exc.message ?: "配对载荷无效"
                }
            },
            enabled = link.isNotBlank(),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Text("解析配对链接")
        }
        result?.let {
            Text(
                it,
                style = MaterialTheme.typography.bodySmall,
                fontFamily = FontFamily.Monospace,
            )
        }
        error?.let {
            Text(
                it,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.error,
            )
        }
    }
}
