package dev.arcpi.android

import android.content.Context
import android.os.Build
import dev.arcpi.kit.FileReadResponse
import dev.arcpi.kit.HostClient
import dev.arcpi.kit.HostClientState
import dev.arcpi.kit.MessageSummary
import dev.arcpi.kit.PairingPayload
import dev.arcpi.kit.PendingApprovalSummary
import dev.arcpi.kit.ProfileSummary
import dev.arcpi.kit.RemoteFileEntry
import dev.arcpi.kit.ServerFrame
import dev.arcpi.kit.SessionSummary
import dev.arcpi.kit.SpaceSummary
import dev.arcpi.kit.ToolCallSummary
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

data class RemoteUiState(
    val pairedHost: PairedHostRecord? = null,
    val connectionState: HostClientState = HostClientState.Disconnected,
    val spaces: List<SpaceSummary> = emptyList(),
    val profiles: List<ProfileSummary> = emptyList(),
    val sessions: List<SessionSummary> = emptyList(),
    val activeSessionId: String? = null,
    val messages: List<MessageSummary> = emptyList(),
    val toolCalls: List<ToolCallSummary> = emptyList(),
    val approvals: List<PendingApprovalSummary> = emptyList(),
    val pendingCountBySession: Map<String, Int> = emptyMap(),
    val streamText: String = "",
    val streamThinking: String = "",
    val browsingSpace: SpaceSummary? = null,
    val filePath: String = "",
    val fileHistory: List<String> = emptyList(),
    val fileEntries: List<RemoteFileEntry> = emptyList(),
    val fileTruncated: Boolean = false,
    val fileLoading: Boolean = false,
    val fileError: String? = null,
    val filePreview: FileReadResponse? = null,
    val busy: Boolean = false,
    val toast: String? = null,
    val error: String? = null,
    val defaultDeviceName: String = "${Build.MANUFACTURER} ${Build.MODEL}".trim().ifBlank { "ArcPi Android" },
)

class RemoteController(context: Context) {
    private val store = RemoteStore(context.applicationContext)
    private val notifier = RemoteNotifier(context.applicationContext)
    private val deviceKeys = store.loadOrCreateDeviceKeys()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    @Volatile
    private var appInForeground: Boolean = true

    private var client: HostClient? = null
    private var stateJob: Job? = null
    private var eventJob: Job? = null
    private var reconnectJob: Job? = null
    private var loadSessionJob: Job? = null
    private var loadFileJob: Job? = null
    private var seqSaveJob: Job? = null
    @Volatile
    private var latestSeq: Long = 0L
    private var reconnectAttempt: Int = 0

    private val _uiState = MutableStateFlow(RemoteUiState(pairedHost = store.loadPairedHost()))
    val uiState: StateFlow<RemoteUiState> = _uiState.asStateFlow()

    init {
        _uiState.value.pairedHost?.let { host ->
            connectPaired(host)
        }
    }

    fun setAppInForeground(foreground: Boolean) {
        appInForeground = foreground
    }

    fun openSessionFromNotification(sessionId: String) {
        if (sessionId.isBlank() || _uiState.value.pairedHost == null) return
        closeFileBrowser()
        openSession(sessionId)
    }

    fun clearToast() {
        _uiState.update { it.copy(toast = null) }
    }

    fun startPairing(rawLink: String, deviceName: String) {
        val payload = try {
            PairingPayload.fromAnyLink(rawLink)
        } catch (err: Exception) {
            _uiState.update { it.copy(error = err.message ?: "配对链接无效") }
            return
        }
        val cleanName = deviceName.trim().ifEmpty { _uiState.value.defaultDeviceName }
        resetClient()
        val c = HostClient(deviceKeys = deviceKeys, deviceName = cleanName)
        attachClient(c)
        _uiState.update { it.copy(busy = true, error = null) }
        scope.launch {
            try {
                val welcome = c.pair(payload)
                val record = PairedHostRecord(
                    hostPublicKey = payload.hostPublicKey,
                    hostName = welcome.host.name.ifBlank { payload.hostName },
                    addresses = (welcome.directAddresses + payload.addresses).distinct(),
                    deviceName = cleanName,
                )
                store.savePairedHost(record)
                _uiState.update { it.copy(pairedHost = record, busy = false, toast = "配对成功") }
                refreshAll()
            } catch (err: Exception) {
                _uiState.update { it.copy(busy = false, error = err.message ?: "配对失败") }
            }
        }
    }

    fun connectPaired(record: PairedHostRecord) {
        reconnectJob?.cancel()
        resetClient()
        val c = HostClient(deviceKeys = deviceKeys, deviceName = record.deviceName)
        attachClient(c)
        scope.launch {
            try {
                val welcome = c.connectPaired(
                    addresses = record.addresses,
                    hostPublicKeyB64 = record.hostPublicKey,
                    hostNameHint = record.hostName,
                    sinceSeq = store.loadLastSeq().takeIf { it > 0 },
                )
                reconnectAttempt = 0
                val merged = (welcome.directAddresses + record.addresses).map { it.trim() }.filter { it.isNotEmpty() }.distinct()
                if (merged != record.addresses && merged.isNotEmpty()) {
                    val updated = record.copy(addresses = merged)
                    store.savePairedHost(updated)
                    _uiState.update { it.copy(pairedHost = updated) }
                }
                refreshAll()
            } catch (_: Exception) {
                scheduleReconnect()
            }
        }
    }

    fun reconnectNow() {
        val host = _uiState.value.pairedHost ?: return
        reconnectAttempt = 0
        connectPaired(host)
    }

    private fun scheduleReconnect() {
        if (_uiState.value.pairedHost == null) return
        reconnectJob?.cancel()
        val delayMs = minOf(20_000L, (1_500L * (1L shl minOf(reconnectAttempt, 4))))
        reconnectAttempt++
        reconnectJob = scope.launch {
            delay(delayMs)
            _uiState.value.pairedHost?.let { connectPaired(it) }
        }
    }

    private fun persistSeqAsync(seq: Long, immediate: Boolean) {
        if (seq <= latestSeq) return
        latestSeq = seq
        if (immediate) {
            seqSaveJob?.cancel()
            scope.launch(Dispatchers.IO) {
                store.saveLastSeq(seq)
            }
            return
        }
        if (seqSaveJob?.isActive == true) return
        seqSaveJob = scope.launch(Dispatchers.IO) {
            delay(500L)
            store.saveLastSeq(latestSeq)
        }
    }

    private fun attachClient(c: HostClient) {
        client = c
        stateJob = scope.launch {
            c.state.collect { st ->
                _uiState.update { it.copy(connectionState = st) }
                when {
                    st is HostClientState.Error && st.message.contains("device_revoked") -> {
                        unpair("此设备已被电脑端撤销配对")
                    }
                    st is HostClientState.Error && _uiState.value.pairedHost != null && !_uiState.value.busy -> {
                        scheduleReconnect()
                    }
                    st is HostClientState.Disconnected && _uiState.value.pairedHost != null && !_uiState.value.busy -> {
                        scheduleReconnect()
                    }
                }
            }
        }
        eventJob = scope.launch {
            c.events.collect { frame ->
                val isDelta = runCatching {
                    val t = frame.envelope.jsonObject["event"]?.jsonObject?.get("type")?.jsonPrimitive?.content
                    t == "message_delta" || t == "thinking_delta"
                }.getOrDefault(false)
                persistSeqAsync(frame.seq, immediate = !isDelta)
                handleEventFrame(frame)
            }
        }
    }

    private fun handleEventFrame(frame: ServerFrame.Event) {
        val env = runCatching { frame.envelope.jsonObject }.getOrNull() ?: return
        val sid = env["session_id"]?.jsonPrimitive?.content ?: return
        val ev = env["event"]?.jsonObject ?: return
        val type = ev["type"]?.jsonPrimitive?.content ?: return
        val isCurrent = sid == _uiState.value.activeSessionId
        val shouldNotify = !appInForeground || !isCurrent
        val sessionTitle = _uiState.value.sessions.find { it.id == sid }?.title?.ifBlank { "远程会话" } ?: "远程会话"

        when (type) {
            "message_delta" -> {
                if (isCurrent) {
                    val delta = ev["text"]?.jsonPrimitive?.content.orEmpty()
                    _uiState.update { it.copy(streamText = it.streamText + delta) }
                }
            }
            "thinking_delta" -> {
                if (isCurrent) {
                    val delta = ev["text"]?.jsonPrimitive?.content.orEmpty()
                    _uiState.update { it.copy(streamThinking = it.streamThinking + delta) }
                }
            }
            "approval_requested" -> {
                _uiState.update { st ->
                    val nextMap = st.pendingCountBySession.toMutableMap()
                    nextMap[sid] = (nextMap[sid] ?: 0) + 1
                    st.copy(
                        pendingCountBySession = nextMap,
                        toast = if (isCurrent) st.toast else "有新的权限审批等待确认",
                    )
                }
                if (shouldNotify) {
                    notifier.notifyApproval(sid, sessionTitle)
                }
                if (isCurrent) loadSession(sid)
            }
            "approval_cancelled" -> {
                val extId = ev["external_request_id"]?.jsonPrimitive?.content
                if (isCurrent && extId != null) {
                    _uiState.update { st ->
                        val nextApprovals = st.approvals.filterNot { it.externalRequestId == extId }
                        val nextMap = st.pendingCountBySession.toMutableMap()
                        if (nextApprovals.isEmpty()) nextMap.remove(sid) else nextMap[sid] = nextApprovals.size
                        st.copy(approvals = nextApprovals, pendingCountBySession = nextMap)
                    }
                }
            }
            "tool_call_started", "tool_call_finished", "turn_completed", "turn_failed", "process_exited" -> {
                if (shouldNotify) {
                    when (type) {
                        "turn_completed" -> notifier.notifyTurnCompleted(sid, sessionTitle)
                        "turn_failed", "process_exited" -> {
                            val reason = ev["reason"]?.jsonPrimitive?.content
                                ?: ev["message"]?.jsonPrimitive?.content
                            notifier.notifyTurnError(sid, sessionTitle, reason)
                        }
                    }
                }
                if (isCurrent) {
                    val isTerminal = type == "turn_completed" || type == "turn_failed" || type == "process_exited"
                    loadSession(sid, clearStream = isTerminal)
                } else {
                    refreshSessionsOnly()
                }
            }
        }
    }

    fun refreshAll() {
        val st = _uiState.value
        if (st.pairedHost != null && (st.connectionState is HostClientState.Disconnected || st.connectionState is HostClientState.Error)) {
            reconnectNow()
            return
        }
        val c = client ?: return
        scope.launch {
            try {
                val spaces = c.listSpaces()
                val sessions = c.listSessions()
                val profiles = runCatching { c.listProfiles() }.getOrDefault(emptyList())
                _uiState.update {
                    it.copy(
                        spaces = spaces,
                        sessions = sessions,
                        profiles = profiles,
                        error = null,
                    )
                }
                _uiState.value.activeSessionId?.let { loadSession(it) }
            } catch (err: Exception) {
                _uiState.update { it.copy(toast = "刷新失败：${err.message}") }
            }
        }
    }

    private fun refreshSessionsOnly() {
        val c = client ?: return
        scope.launch {
            runCatching { c.listSessions() }.onSuccess { sessions ->
                _uiState.update { it.copy(sessions = sessions) }
            }
        }
    }

    fun openSession(sessionId: String) {
        _uiState.update {
            it.copy(
                activeSessionId = sessionId,
                streamText = "",
                streamThinking = "",
                messages = emptyList(),
                toolCalls = emptyList(),
                approvals = emptyList(),
            )
        }
        loadSession(sessionId)
    }

    fun closeSessionView() {
        _uiState.update { it.copy(activeSessionId = null, streamText = "", streamThinking = "") }
        refreshSessionsOnly()
    }

    private fun loadSession(sessionId: String, clearStream: Boolean = false) {
        val c = client ?: return
        loadSessionJob?.cancel()
        loadSessionJob = scope.launch {
            try {
                val snap = c.getSessionSnapshot(sessionId)
                _uiState.update { st ->
                    val nextMap = st.pendingCountBySession.toMutableMap()
                    if (snap.pendingApprovals.isEmpty()) nextMap.remove(sessionId)
                    else nextMap[sessionId] = snap.pendingApprovals.size
                    val updatedSessions = st.sessions.map {
                        if (it.id == snap.session.id) snap.session else it
                    }.let { list ->
                        if (list.any { it.id == snap.session.id }) list else listOf(snap.session) + list
                    }
                    if (st.activeSessionId == sessionId) {
                        val shouldClearStream = clearStream || snap.session.status != "running"
                        st.copy(
                            sessions = updatedSessions,
                            messages = snap.messages,
                            toolCalls = snap.toolCalls,
                            approvals = snap.pendingApprovals,
                            pendingCountBySession = nextMap,
                            streamText = if (shouldClearStream) "" else st.streamText,
                            streamThinking = if (shouldClearStream) "" else st.streamThinking,
                        )
                    } else {
                        st.copy(sessions = updatedSessions, pendingCountBySession = nextMap)
                    }
                }
            } catch (err: Exception) {
                if (err is kotlinx.coroutines.CancellationException) throw err
                _uiState.update { it.copy(toast = "加载会话失败：${err.message}") }
            }
        }
    }

    fun createSession(
        space: SpaceSummary,
        kind: String,
        title: String,
        profileId: String? = null,
    ) {
        val c = client ?: return
        scope.launch {
            try {
                val created = c.createSession(
                    cwd = space.rootPath,
                    kind = kind,
                    projectName = space.name.ifBlank { "ArcPi" },
                    title = title.trim().ifBlank { "新会话" },
                    profileId = profileId,
                )
                _uiState.update { it.copy(sessions = listOf(created) + it.sessions) }
                openSession(created.id)
            } catch (err: Exception) {
                _uiState.update { it.copy(toast = "创建失败：${err.message}") }
            }
        }
    }

    fun openFileBrowser(space: SpaceSummary) {
        _uiState.update {
            it.copy(
                browsingSpace = space,
                filePath = space.rootPath,
                fileHistory = emptyList(),
                fileEntries = emptyList(),
                fileTruncated = false,
                fileLoading = true,
                fileError = null,
                filePreview = null,
            )
        }
        loadFileDir(space = space, targetPath = null, pushHistoryFrom = null)
    }

    fun openFileDir(path: String) {
        val space = _uiState.value.browsingSpace ?: return
        val current = _uiState.value.filePath
        loadFileDir(space = space, targetPath = path, pushHistoryFrom = current.takeIf { it.isNotBlank() && it != path })
    }

    fun navigateFilesUp() {
        val space = _uiState.value.browsingSpace ?: return
        val history = _uiState.value.fileHistory
        if (history.isEmpty()) return
        val prev = history.last()
        _uiState.update { it.copy(fileHistory = history.dropLast(1)) }
        loadFileDir(space = space, targetPath = prev, pushHistoryFrom = null)
    }

    fun refreshFileDir() {
        val space = _uiState.value.browsingSpace ?: return
        val current = _uiState.value.filePath.takeIf { it.isNotBlank() }
        loadFileDir(space = space, targetPath = current, pushHistoryFrom = null)
    }

    private fun loadFileDir(space: SpaceSummary, targetPath: String?, pushHistoryFrom: String?) {
        val c = client ?: run {
            _uiState.update { it.copy(fileLoading = false, fileError = "尚未连接到电脑") }
            return
        }
        loadFileJob?.cancel()
        _uiState.update { st ->
            val nextHistory = if (pushHistoryFrom != null) st.fileHistory + pushHistoryFrom else st.fileHistory
            st.copy(fileHistory = nextHistory, fileLoading = true, fileError = null)
        }
        loadFileJob = scope.launch {
            try {
                val res = c.listFiles(spaceId = space.id, path = targetPath)
                if (_uiState.value.browsingSpace?.id == space.id) {
                    _uiState.update {
                        it.copy(
                            filePath = res.path,
                            fileEntries = res.entries,
                            fileTruncated = res.truncated,
                            fileLoading = false,
                            fileError = null,
                        )
                    }
                }
            } catch (err: Exception) {
                if (err is kotlinx.coroutines.CancellationException) throw err
                if (_uiState.value.browsingSpace?.id == space.id) {
                    _uiState.update {
                        it.copy(
                            fileLoading = false,
                            fileError = err.message ?: "读取目录失败",
                        )
                    }
                }
            }
        }
    }

    fun openFilePreview(entry: RemoteFileEntry) {
        if (entry.isDir) {
            openFileDir(entry.path)
            return
        }
        val space = _uiState.value.browsingSpace ?: return
        val c = client ?: return
        loadFileJob?.cancel()
        _uiState.update { it.copy(fileLoading = true, fileError = null) }
        loadFileJob = scope.launch {
            try {
                val preview = c.readFile(spaceId = space.id, path = entry.path)
                if (_uiState.value.browsingSpace?.id == space.id) {
                    _uiState.update { it.copy(fileLoading = false, filePreview = preview) }
                }
            } catch (err: Exception) {
                if (err is kotlinx.coroutines.CancellationException) throw err
                if (_uiState.value.browsingSpace?.id == space.id) {
                    _uiState.update {
                        it.copy(
                            fileLoading = false,
                            toast = "无法预览：${err.message ?: "读取失败"}",
                        )
                    }
                }
            }
        }
    }

    fun closeFilePreview() {
        _uiState.update { it.copy(filePreview = null) }
    }

    fun closeFileBrowser() {
        loadFileJob?.cancel()
        _uiState.update {
            it.copy(
                browsingSpace = null,
                filePath = "",
                fileHistory = emptyList(),
                fileEntries = emptyList(),
                fileTruncated = false,
                fileLoading = false,
                fileError = null,
                filePreview = null,
            )
        }
    }

    fun sendMessage(text: String, onSent: () -> Unit = {}) {
        val c = client
        val sid = _uiState.value.activeSessionId ?: return
        val trimmed = text.trim()
        if (trimmed.isEmpty()) return
        if (c == null || _uiState.value.connectionState !is HostClientState.Connected) {
            _uiState.update { it.copy(toast = "尚未连接到电脑，请等待重连后重试") }
            return
        }
        scope.launch {
            try {
                c.sendMessage(sid, trimmed)
                _uiState.update { st ->
                    val fake = MessageSummary(id = "local-${System.currentTimeMillis()}", role = "user", content = trimmed)
                    val nextSessions = st.sessions.map { if (it.id == sid) it.copy(status = "running") else it }
                    st.copy(messages = st.messages + fake, sessions = nextSessions)
                }
                withContext(Dispatchers.Main.immediate) { onSent() }
            } catch (err: Exception) {
                _uiState.update { it.copy(toast = "发送失败：${err.message}") }
            }
        }
    }

    fun interruptActive() {
        val c = client ?: return
        val sid = _uiState.value.activeSessionId ?: return
        scope.launch {
            runCatching { c.interruptSession(sid) }
                .onSuccess { _uiState.update { it.copy(toast = "已发送中断") } }
                .onFailure { err -> _uiState.update { it.copy(toast = "中断失败：${err.message}") } }
        }
    }

    fun stopActive() {
        val c = client ?: return
        val sid = _uiState.value.activeSessionId ?: return
        scope.launch {
            runCatching { c.stopSession(sid) }
                .onSuccess { _uiState.update { it.copy(toast = "已停止会话") } }
                .onFailure { err -> _uiState.update { it.copy(toast = "停止失败：${err.message}") } }
        }
    }

    fun resolveApproval(externalRequestId: String, decision: String) {
        val c = client ?: return
        val sid = _uiState.value.activeSessionId ?: return
        scope.launch {
            try {
                c.resolveApproval(sid, externalRequestId, decision)
                _uiState.update { st ->
                    val next = st.approvals.filterNot { it.externalRequestId == externalRequestId }
                    val nextMap = st.pendingCountBySession.toMutableMap()
                    if (next.isEmpty()) nextMap.remove(sid) else nextMap[sid] = next.size
                    st.copy(
                        approvals = next,
                        pendingCountBySession = nextMap,
                        toast = if (decision == "deny") "已拒绝" else "已允许一次",
                    )
                }
            } catch (err: Exception) {
                _uiState.update { it.copy(toast = "审批失败：${err.message}") }
            }
        }
    }

    fun unpair(message: String? = null) {
        reconnectJob?.cancel()
        resetClient()
        store.clearPairedHost()
        _uiState.value = RemoteUiState(
            pairedHost = null,
            toast = message,
            defaultDeviceName = _uiState.value.defaultDeviceName,
        )
    }

    private fun resetClient() {
        stateJob?.cancel()
        eventJob?.cancel()
        loadSessionJob?.cancel()
        loadFileJob?.cancel()
        seqSaveJob?.cancel()
        client?.close()
        client = null
    }

    fun dispose() {
        reconnectJob?.cancel()
        resetClient()
        scope.cancel()
    }
}
