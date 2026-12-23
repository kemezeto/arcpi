param([Parameter(Position = 0)][string]$Mode)

$ErrorActionPreference = 'Stop'

function Emit([string]$Line) {
    [Console]::Out.WriteLine($Line)
    [Console]::Out.Flush()
}

if ($Mode -eq 'codex') {
    $init = [Console]::In.ReadLine()
    $threadLine = [Console]::In.ReadLine()
    if (-not $threadLine) { exit 2 }
    $req = $threadLine | ConvertFrom-Json
    Emit ('{"jsonrpc":"2.0","id":' + [int]$req.id + ',"result":{"thread":{"id":"thr-fake"}}}')
    $turn = [Console]::In.ReadLine()
    if (-not $turn) { exit 3 }
    Emit '{"jsonrpc":"2.0","method":"turn/started","params":{"turn":{"id":"turn-1"}}}'
    Emit '{"jsonrpc":"2.0","method":"item/agentMessage/delta","params":{"delta":"codex fake reply"}}'
    Emit '{"jsonrpc":"2.0","method":"turn/completed","params":{}}'
    Start-Sleep -Milliseconds 60
    exit 0
}

if ($Mode -eq 'pi') {
    $prompt = [Console]::In.ReadLine()
    if (-not $prompt) { exit 2 }
    Emit '{"type":"session_started","sessionId":"pi-fake"}'
    Emit '{"type":"thinking_delta","delta":"pi thinking"}'
    Emit '{"type":"message_update","assistantMessageEvent":{"delta":"pi fake reply"}}'
    Emit '{"type":"tool_execution_start","toolCallId":"pi-tool-1","toolName":"bash","args":{"command":"echo hi"}}'
    Emit '{"type":"tool_execution_end","toolCallId":"pi-tool-1","result":"hi","isError":false}'
    Emit '{"type":"approval_request","id":"pi-req-1","summary":"run bash"}'
    Emit '{"type":"agent_settled"}'
    Start-Sleep -Milliseconds 60
    exit 0
}

exit 1
