use arcpi_contract::{AgentCommand, AgentKind, AppResult};

/// 统一 Agent 适配器接口（具体 Claude/Codex/Pi 实现在阶段 4 落地）。
pub trait AgentAdapter: Send {
    fn kind(&self) -> AgentKind;
    fn send(&mut self, command: AgentCommand) -> AppResult<()>;
}
