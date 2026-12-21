use arcpi_contract::{AgentKind, SessionId, SpaceId};

#[derive(Debug, Clone)]
pub enum PaletteCommand {
    SwitchSpace(SpaceId),
    OpenSession(SessionId),
    NewSession(AgentKind),
    OpenCreateSpace,
    ToggleTheme,
    ToggleSidebar,
}

#[derive(Debug, Clone)]
pub struct PaletteItem {
    pub label: String,
    pub hint: String,
    pub command: PaletteCommand,
}

pub fn filter_items(items: &[PaletteItem], query: &str) -> Vec<PaletteItem> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|it| it.label.to_lowercase().contains(&q) || it.hint.to_lowercase().contains(&q))
        .cloned()
        .collect()
}
