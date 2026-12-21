use arcpi_contract::SpaceId;

use crate::input::TextFieldState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpaceModalField {
    Name,
    RootDir,
}

#[derive(Debug, Clone)]
pub struct CreateSpaceModalState {
    pub name: TextFieldState,
    pub root_dir: TextFieldState,
    pub accent_index: usize,
    pub active_field: SpaceModalField,
    pub name_error: Option<String>,
    pub dir_error: Option<String>,
}

impl Default for CreateSpaceModalState {
    fn default() -> Self {
        let mut root_dir = TextFieldState::new("例如：E:\\bio_inf\\arcpi");
        if let Ok(cwd) = std::env::current_dir() {
            root_dir.value = cwd.to_string_lossy().into_owned();
        }
        Self {
            name: TextFieldState::new("Space 名称（1~32 字符）"),
            root_dir,
            accent_index: 0,
            active_field: SpaceModalField::Name,
            name_error: None,
            dir_error: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ActiveOverlay {
    CommandPalette {
        query: TextFieldState,
        selected: usize,
    },
    CreateSpace(CreateSpaceModalState),
    ConfirmDeleteSpace {
        space_id: SpaceId,
        space_name: String,
    },
}
