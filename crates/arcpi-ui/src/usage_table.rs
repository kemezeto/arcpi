//! 用量明细表格（基于 `gpui_component::table::DataTable`）：
//! 支持列排序、列宽拖拽调节、虚拟滚动、斑马纹与明暗主题语义色同步。

use std::cmp::Ordering;

use gpui::{div, prelude::*, px, App, Context, IntoElement, Window};
use gpui_component::table::{Column, ColumnSort, TableDelegate, TableState};

use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, UiFont as _, FS_12, S_6};
use crate::usage_dashboard::{
    aggregate_usage_view, compute_usage_table_sig, format_token_count, format_usd, BreakdownRow,
};

pub struct UsageBreakdownTableDelegate {
    columns: Vec<Column>,
    base_rows: Vec<BreakdownRow>,
    rows: Vec<BreakdownRow>,
    palette: FmPalette,
    active_sort: Option<(usize, ColumnSort)>,
}

impl UsageBreakdownTableDelegate {
    pub fn new(rows: Vec<BreakdownRow>, palette: FmPalette) -> Self {
        let columns = vec![
            Column::new("name", "名称")
                .width(px(250.0))
                .resizable(true)
                .movable(false)
                .sortable(),
            Column::new("total", "总 Token")
                .width(px(115.0))
                .text_right()
                .resizable(true)
                .movable(false)
                .descending(),
            Column::new("io", "输入 / 输出")
                .width(px(145.0))
                .text_right()
                .resizable(true)
                .movable(false)
                .sortable(),
            Column::new("cache", "缓存命中")
                .width(px(96.0))
                .text_right()
                .resizable(true)
                .movable(false)
                .sortable(),
            Column::new("requests", "请求数")
                .width(px(86.0))
                .text_right()
                .resizable(true)
                .movable(false)
                .sortable(),
            Column::new("cost", "估算费用")
                .width(px(105.0))
                .text_right()
                .resizable(true)
                .movable(false)
                .sortable(),
        ];
        Self {
            columns,
            rows: rows.clone(),
            base_rows: rows,
            palette,
            active_sort: Some((1, ColumnSort::Descending)),
        }
    }

    pub fn update_data(&mut self, rows: Vec<BreakdownRow>, palette: FmPalette) {
        self.palette = palette;
        self.base_rows = rows;
        self.rows = self.base_rows.clone();
        if let Some((col_ix, sort)) = self.active_sort {
            if sort != ColumnSort::Default {
                sort_rows_by_col(&mut self.rows, col_ix, sort);
            }
        }
    }
}

pub fn row_cache_hit_pct(row: &BreakdownRow) -> Option<f64> {
    let denom = row
        .input_tokens
        .saturating_add(row.cache_read_tokens)
        .saturating_add(row.cache_write_tokens);
    if denom == 0 || row.cache_read_tokens == 0 {
        None
    } else {
        Some((row.cache_read_tokens as f64 * 100.0) / denom as f64)
    }
}

pub fn sort_rows_by_col(rows: &mut [BreakdownRow], col_ix: usize, sort: ColumnSort) {
    if sort == ColumnSort::Default {
        return;
    }
    rows.sort_by(|a, b| {
        let ord = match col_ix {
            0 => a
                .label
                .to_ascii_lowercase()
                .cmp(&b.label.to_ascii_lowercase()),
            1 => a.total_tokens().cmp(&b.total_tokens()),
            2 => a
                .input_tokens
                .saturating_add(a.output_tokens)
                .cmp(&b.input_tokens.saturating_add(b.output_tokens)),
            3 => row_cache_hit_pct(a)
                .unwrap_or(-1.0)
                .partial_cmp(&row_cache_hit_pct(b).unwrap_or(-1.0))
                .unwrap_or(Ordering::Equal),
            4 => a.requests.cmp(&b.requests),
            5 => a
                .cost_usd
                .unwrap_or(-1.0)
                .partial_cmp(&b.cost_usd.unwrap_or(-1.0))
                .unwrap_or(Ordering::Equal),
            _ => Ordering::Equal,
        };
        match sort {
            ColumnSort::Ascending => ord,
            ColumnSort::Descending => ord.reverse(),
            ColumnSort::Default => Ordering::Equal,
        }
    });
}

impl TableDelegate for UsageBreakdownTableDelegate {
    fn columns_count(&self, _: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        self.columns[col_ix].clone()
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        for (idx, col) in self.columns.iter_mut().enumerate() {
            if idx == col_ix {
                col.sort = Some(sort);
            } else {
                col.sort = Some(ColumnSort::Default);
            }
        }
        self.rows = self.base_rows.clone();
        if sort == ColumnSort::Default {
            self.active_sort = None;
        } else {
            self.active_sort = Some((col_ix, sort));
            sort_rows_by_col(&mut self.rows, col_ix, sort);
        }
        cx.notify();
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(row) = self.rows.get(row_ix) else {
            return div().into_any_element();
        };
        let palette = &self.palette;
        match col_ix {
            0 => {
                let dot = palette.agent_color(&row.agent_hint);
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(S_6))
                    .child(div().size(px(6.0)).flex_none().rounded_full().bg(dot))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(FS_12))
                            .text_color(palette.text())
                            .child(row.label.clone()),
                    )
                    .into_any_element()
            }
            1 => div()
                .w_full()
                .flex()
                .justify_end()
                .mono_font()
                .text_size(px(FS_12))
                .text_color(palette.text())
                .child(format_token_count(row.total_tokens()))
                .into_any_element(),
            2 => div()
                .w_full()
                .flex()
                .justify_end()
                .mono_font()
                .text_size(px(FS_12))
                .text_color(palette.text_muted())
                .child(format!(
                    "{} / {}",
                    format_token_count(row.input_tokens),
                    format_token_count(row.output_tokens)
                ))
                .into_any_element(),
            3 => {
                let (label, color) = match row_cache_hit_pct(row) {
                    Some(pct) if pct >= 1.0 => (format!("{pct:.0}%"), palette.success),
                    Some(pct) => (format!("{pct:.1}%"), palette.text_muted()),
                    None => ("—".to_owned(), palette.text_subtle()),
                };
                div()
                    .w_full()
                    .flex()
                    .justify_end()
                    .mono_font()
                    .text_size(px(FS_12))
                    .text_color(color)
                    .child(label)
                    .into_any_element()
            }
            4 => div()
                .w_full()
                .flex()
                .justify_end()
                .mono_font()
                .text_size(px(FS_12))
                .text_color(palette.text_muted())
                .child(row.requests.to_string())
                .into_any_element(),
            5 => div()
                .w_full()
                .flex()
                .justify_end()
                .mono_font()
                .text_size(px(FS_12))
                .text_color(if row.cost_usd.is_some() {
                    palette.text()
                } else {
                    palette.text_subtle()
                })
                .child(
                    row.cost_usd
                        .map(format_usd)
                        .unwrap_or_else(|| "—".to_owned()),
                )
                .into_any_element(),
            _ => div().into_any_element(),
        }
    }
}

impl ArcPiShell {
    /// 仅当用量筛选条件、扫描结果或主题变化时刷新明细 `DataTable`。
    pub(crate) fn sync_usage_breakdown_table(
        &mut self,
        palette: &FmPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let on_usage = (self.fm.settings_open
            && self.fm.settings.active == crate::fm_state::SettingsCategory::Usage)
            || self.fm.current_path() == "用量";
        if !on_usage {
            return;
        }
        let sig = compute_usage_table_sig(&self.fm, &self.usage_state, palette.is_dark);
        if self.usage_state.table_state.is_some() && self.usage_state.table_sig == sig {
            return;
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let view = aggregate_usage_view(&self.fm, &self.usage_state, now_ms);
        self.usage_state.table_sig = sig;
        if let Some(table_state) = &self.usage_state.table_state {
            let p = *palette;
            let rows = view.rows;
            table_state.update(cx, |state, cx| {
                state.delegate_mut().update_data(rows, p);
                state.refresh(cx);
            });
        } else {
            let delegate = UsageBreakdownTableDelegate::new(view.rows, *palette);
            let entity = cx.new(|cx| {
                TableState::new(delegate, window, cx)
                    .sortable(true)
                    .col_resizable(true)
                    .col_movable(false)
                    .row_selectable(true)
            });
            self.usage_state.table_state = Some(entity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{row_cache_hit_pct, sort_rows_by_col};
    use crate::usage_dashboard::BreakdownRow;
    use gpui_component::table::ColumnSort;

    fn sample_rows() -> Vec<BreakdownRow> {
        vec![
            BreakdownRow {
                label: "Beta".to_owned(),
                requests: 10,
                input_tokens: 100,
                output_tokens: 50,
                cache_read_tokens: 50,
                cache_write_tokens: 0,
                cost_usd: Some(0.25),
                ..Default::default()
            },
            BreakdownRow {
                label: "alpha".to_owned(),
                requests: 3,
                input_tokens: 400,
                output_tokens: 100,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                cost_usd: Some(1.50),
                ..Default::default()
            },
            BreakdownRow {
                label: "Gamma".to_owned(),
                requests: 25,
                input_tokens: 50,
                output_tokens: 20,
                cache_read_tokens: 30,
                cache_write_tokens: 0,
                cost_usd: None,
                ..Default::default()
            },
        ]
    }

    #[test]
    fn sort_rows_by_col_sorts_by_name_tokens_requests_and_cost() {
        let mut rows = sample_rows();
        sort_rows_by_col(&mut rows, 0, ColumnSort::Ascending);
        assert_eq!(rows[0].label, "alpha");
        assert_eq!(rows[2].label, "Gamma");

        sort_rows_by_col(&mut rows, 1, ColumnSort::Descending);
        assert_eq!(rows[0].label, "alpha");

        sort_rows_by_col(&mut rows, 4, ColumnSort::Descending);
        assert_eq!(rows[0].label, "Gamma");

        sort_rows_by_col(&mut rows, 5, ColumnSort::Descending);
        assert_eq!(rows[0].label, "alpha");
        assert_eq!(rows[2].label, "Gamma");
    }

    #[test]
    fn row_cache_hit_pct_handles_zero_and_cached_rows() {
        let empty = BreakdownRow::default();
        assert_eq!(row_cache_hit_pct(&empty), None);

        let rows = sample_rows();
        let pct = row_cache_hit_pct(&rows[0]).expect("expected cached ratio");
        assert!((pct - (50.0 / 150.0 * 100.0)).abs() < 1e-6);
        assert_eq!(row_cache_hit_pct(&rows[1]), None);
    }
}
