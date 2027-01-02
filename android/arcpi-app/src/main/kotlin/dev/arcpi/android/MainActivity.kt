package dev.arcpi.android

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.arcpi.android.ui.ArcPiTheme
import dev.arcpi.android.ui.ConversationScreen
import dev.arcpi.android.ui.FileBrowserScreen
import dev.arcpi.android.ui.LocalArcPiPalette
import dev.arcpi.android.ui.PairingScreen
import dev.arcpi.android.ui.SessionInboxScreen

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
private fun ArcPiAppRoot(controller: RemoteController, deepLink: String) {
    val state by controller.uiState.collectAsStateWithLifecycle()
    val palette = LocalArcPiPalette.current
    val snackbar = remember { SnackbarHostState() }

    LaunchedEffect(state.toast) {
        val msg = state.toast ?: return@LaunchedEffect
        snackbar.showSnackbar(msg)
        controller.clearToast()
    }

    val handleBack = state.filePreview != null ||
        state.fileHistory.isNotEmpty() ||
        state.browsingSpace != null ||
        state.activeSessionId != null
    BackHandler(enabled = handleBack) {
        when {
            state.filePreview != null -> controller.closeFilePreview()
            state.fileHistory.isNotEmpty() -> controller.navigateFilesUp()
            state.browsingSpace != null -> controller.closeFileBrowser()
            state.activeSessionId != null -> controller.closeSessionView()
        }
    }

    Scaffold(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding()
            .navigationBarsPadding(),
        containerColor = palette.bg,
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        Surface(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding),
            color = palette.bg,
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
