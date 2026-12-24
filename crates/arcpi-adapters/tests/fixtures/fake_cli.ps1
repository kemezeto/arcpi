param([Parameter(Position = 0)][string]$Mode)

$ErrorActionPreference = 'Stop'

function Emit([string]$Line) {
    [Console]::Out.WriteLine($Line)
    [Console]::Out.Flush()
}

if ($Mode -eq 'codex') {
    $initLine = [Console]::In.ReadLine()
    if (-not $initLine) { exit 2 }
    $init = $initLine | ConvertFrom-Json
    Emit ('{"jsonrpc":"2.0","id":' + [int]$init.id + ',"result":{"userAgent":"ArcPi/0.1.0","codexHome":"C:\\fake-codex"}}')
    $initialized = [Console]::In.ReadLine()
    if (-not $initialized) { exit 2 }
    $listLine = [Console]::In.ReadLine()
    if (-not $listLine) { exit 2 }
    $listReq = $listLine | ConvertFrom-Json
    Emit ('{"jsonrpc":"2.0","id":' + [int]$listReq.id + ',"result":{"data":[{"id":"gpt-6-luna","model":"gpt-6-luna","displayName":"GPT-6-Luna","description":"fake model","supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"medium"},{"reasoningEffort":"high"}],"defaultReasoningEffort":"medium","additionalSpeedTiers":[],"serviceTiers":[],"isDefault":true}],"nextCursor":null}}')
    $threadLine = [Console]::In.ReadLine()
    if (-not $threadLine) { exit 3 }
    $req = $threadLine | ConvertFrom-Json
    Emit ('{"jsonrpc":"2.0","id":' + [int]$req.id + ',"result":{"thread":{"id":"thr-fake","model":"gpt-6-luna"},"model":"gpt-6-luna","reasoningEffort":"medium"}}')
    $turn = [Console]::In.ReadLine()
    if (-not $turn) { exit 3 }
    Emit '{"jsonrpc":"2.0","method":"turn/started","params":{"turn":{"id":"turn-1"}}}'
    Emit '{"jsonrpc":"2.0","method":"item/agentMessage/delta","params":{"delta":"codex fake reply"}}'
    Emit '{"jsonrpc":"2.0","method":"turn/completed","params":{}}'
    Start-Sleep -Milliseconds 60
    exit 0
}

if ($Mode -eq 'pi') {
    $stateLine = [Console]::In.ReadLine()
    if (-not $stateLine) { exit 2 }
    $stateReq = $stateLine | ConvertFrom-Json
    Emit ('{"id":"' + $stateReq.id + '","type":"response","command":"get_state","success":true,"data":{"sessionId":"pi-fake","model":{"provider":"example","id":"model","name":"Example","reasoning":true,"thinkingLevelMap":{"low":"low","high":"high","max":"max","medium":null,"off":null}},"thinkingLevel":"low"}}')
    $modelsLine = [Console]::In.ReadLine()
    if (-not $modelsLine) { exit 2 }
    $modelsReq = $modelsLine | ConvertFrom-Json
    Emit ('{"id":"' + $modelsReq.id + '","type":"response","command":"get_available_models","success":true,"data":{"models":[{"provider":"example","id":"model","name":"Example","reasoning":true,"thinkingLevelMap":{"low":"low","high":"high","max":"max","medium":null,"off":null}}]}}')
    $levelsLine = [Console]::In.ReadLine()
    if (-not $levelsLine) { exit 2 }
    $levelsReq = $levelsLine | ConvertFrom-Json
    Emit ('{"id":"' + $levelsReq.id + '","type":"response","command":"get_available_thinking_levels","success":true,"data":{"levels":["low","high","max"]}}')
    $commandsLine = [Console]::In.ReadLine()
    if (-not $commandsLine) { exit 2 }
    $commandsReq = $commandsLine | ConvertFrom-Json
    Emit ('{"id":"' + $commandsReq.id + '","type":"response","command":"get_commands","success":true,"data":{"commands":[{"name":"fix-tests","description":"Fix failing tests","source":"prompt"}]}}')
    $prompt = [Console]::In.ReadLine()
    if (-not $prompt) { exit 2 }
    Emit '{"type":"thinking_delta","delta":"pi thinking"}'
    Emit '{"type":"message_update","assistantMessageEvent":{"type":"text_delta","delta":"pi fake reply"}}'
    Emit '{"type":"tool_execution_start","toolCallId":"pi-tool-1","toolName":"bash","args":{"command":"echo hi"}}'
    Emit '{"type":"tool_execution_end","toolCallId":"pi-tool-1","result":"hi","isError":false}'
    Emit '{"type":"approval_request","id":"pi-req-1","summary":"run bash"}'
    Emit '{"type":"agent_settled"}'
    $statsLine = [Console]::In.ReadLine()
    if ($statsLine) {
        $statsReq = $statsLine | ConvertFrom-Json
        Emit ('{"id":"' + $statsReq.id + '","type":"response","command":"get_session_stats","success":true,"data":{"tokens":{"input":12,"output":8,"cacheRead":4,"cacheWrite":0},"cost":0.01,"contextUsage":{"tokens":16,"contextWindow":200000,"percent":1}}}')
    }
    Start-Sleep -Milliseconds 60
    exit 0
}

exit 1
