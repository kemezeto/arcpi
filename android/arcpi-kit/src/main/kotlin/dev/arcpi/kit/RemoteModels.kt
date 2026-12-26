package dev.arcpi.kit

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

@Serializable
data class SpaceSummary(
    val id: String,
    val name: String = "",
    @SerialName("root_path") val rootPath: String = "",
)

@Serializable
data class SessionSummary(
    val id: String,
    @SerialName("space_id") val spaceId: String = "",
    val title: String = "",
    @SerialName("agent_kind") val agentKind: String = "",
    val status: String = "idle",
    @SerialName("pin_state") val pinState: String = "today",
    @SerialName("updated_at") val updatedAt: Long = 0,
)

@Serializable
data class MessageSummary(
    val id: String,
    val seq: Long = 0,
    val role: String,
    val content: String = "",
    val thinking: String = "",
)

@Serializable
data class ToolCallSummary(
    val id: String,
    @SerialName("message_id") val messageId: String? = null,
    val name: String = "",
    @SerialName("input_json") val inputJson: String = "",
    @SerialName("output_text") val outputText: String = "",
    val status: String = "",
)

@Serializable
data class PendingApprovalSummary(
    @SerialName("external_request_id") val externalRequestId: String,
    val kind: String = "permission",
    val summary: String = "",
    @SerialName("details_json") val detailsJson: String = "",
)

@Serializable
data class SessionSnapshot(
    val session: SessionSummary,
    val messages: List<MessageSummary> = emptyList(),
    @SerialName("tool_calls") val toolCalls: List<ToolCallSummary> = emptyList(),
    @SerialName("pending_approvals") val pendingApprovals: List<PendingApprovalSummary> = emptyList(),
)

@Serializable
data class SpacesListResponse(
    val spaces: List<SpaceSummary> = emptyList(),
)

@Serializable
data class SessionsListResponse(
    val sessions: List<SessionSummary> = emptyList(),
)

/** Host 连接状态。 */
sealed class HostClientState {
    data object Disconnected : HostClientState()
    data object Connecting : HostClientState()
    data class AwaitingPairingConfirm(val hostName: String, val verificationCode: String) : HostClientState()
    data class Connected(val hostName: String, val hostVersion: String, val address: String) : HostClientState()
    data class Error(val message: String) : HostClientState()
}
