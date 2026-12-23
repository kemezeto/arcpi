//! 结构化决策卡片（借鉴 Kettu `decision-card.tsx`）：支持 `AskUserQuestion` 多问题多选项与方案审批。

use std::collections::{BTreeMap, HashMap};

use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};

use crate::components::icon;
use crate::fm_state::PendingApproval;
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_12, FS_13, R_8, R_FULL, S_12, S_4, S_6, S_8};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionOption {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionQuestion {
    pub header: String,
    pub question: String,
    pub options: Vec<DecisionOption>,
}

/// 从审批详情 JSON 中解析结构化问题选项（如 Claude `AskUserQuestion` / 方案选择）。
pub fn parse_decision_questions(details_json: &str) -> Vec<DecisionQuestion> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(details_json) else {
        return Vec::new();
    };
    let Some(arr) = val.get("questions").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|q| {
            let question = q.get("question").and_then(|v| v.as_str())?.trim();
            if question.is_empty() {
                return None;
            }
            let header = q
                .get("header")
                .and_then(|v| v.as_str())
                .unwrap_or("待选择")
                .trim()
                .to_owned();
            let options = q
                .get("options")
                .and_then(|v| v.as_array())
                .map(|opts| {
                    opts.iter()
                        .filter_map(|opt| {
                            let label = opt.get("label").and_then(|v| v.as_str())?.trim();
                            if label.is_empty() {
                                return None;
                            }
                            let description = opt
                                .get("description")
                                .and_then(|v| v.as_str())
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned);
                            Some(DecisionOption {
                                label: label.to_owned(),
                                description,
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if options.is_empty() {
                return None;
            }
            Some(DecisionQuestion {
                header,
                question: question.to_owned(),
                options,
            })
        })
        .collect()
}

pub fn option_letter(idx: usize) -> char {
    let b = b'A' + (idx.min(25) as u8);
    b as char
}

/// 根据每题已选下标生成回传反馈：
/// - 单问题回传选中项 label（兼容 Pi `select` 的 `{value}` 语义）；
/// - 多问题回传 JSON 对象 `{ "问题": "选项" }`（Claude `AskUserQuestion` 的 `answers` 形状）。
pub fn decision_feedback(
    questions: &[DecisionQuestion],
    selections: &HashMap<usize, usize>,
) -> Option<String> {
    if questions.is_empty() {
        return None;
    }
    let mut answers: Vec<(String, String)> = Vec::with_capacity(questions.len());
    for (qi, question) in questions.iter().enumerate() {
        let oi = *selections.get(&qi)?;
        let option = question.options.get(oi)?;
        answers.push((question.question.clone(), option.label.clone()));
    }
    if answers.len() == 1 {
        answers.into_iter().next().map(|(_, label)| label)
    } else {
        let map: BTreeMap<String, String> = answers.into_iter().collect();
        serde_json::to_string(&map).ok()
    }
}

/// 渲染结构化多选项决策卡片（支持多问题逐题选择，一次确认后回传给 `respond_to_approval_with_feedback`）。
pub fn render_decision_card(
    tab_key: &str,
    req: &PendingApproval,
    questions: &[DecisionQuestion],
    selections: Option<&HashMap<usize, usize>>,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let req_id_ok = req.external_request_id.clone();
    let req_id_no = req.external_request_id.clone();
    let tab_ok = tab_key.to_owned();
    let tab_no = tab_key.to_owned();
    let feedback = selections.and_then(|sel| decision_feedback(questions, sel));
    let can_submit = feedback.is_some();

    let question_blocks = questions.iter().enumerate().map(|(qi, question)| {
        let selected_idx = selections.and_then(|sel| sel.get(&qi).copied());
        let options = question.options.iter().enumerate().map(|(oi, opt)| {
            let is_sel = selected_idx == Some(oi);
            let sel_key = format!("{}::{}", tab_key, req.external_request_id);
            div()
                .id(SharedString::from(format!(
                    "ac-decision-opt-{}-{qi}-{oi}",
                    req.external_request_id
                )))
                .w_full()
                .px(px(S_8))
                .py(px(S_6))
                .rounded(px(R_8))
                .bg(if is_sel {
                    palette.signal_wash()
                } else {
                    palette.wash()
                })
                .border_1()
                .border_color(if is_sel {
                    palette.signal_line()
                } else {
                    palette.line()
                })
                .flex()
                .items_start()
                .gap(px(S_8))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    let entry = this.decision_selections.entry(sel_key.clone()).or_default();
                    entry.insert(qi, oi);
                    cx.notify();
                }))
                .child(
                    div()
                        .size(px(18.0))
                        .rounded(px(R_FULL))
                        .bg(if is_sel {
                            palette.signal()
                        } else {
                            palette.wash_strong()
                        })
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .text_size(px(FS_12))
                        .text_color(if is_sel {
                            palette.on_accent
                        } else {
                            palette.text_muted()
                        })
                        .child(option_letter(oi).to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(FS_13))
                                .text_color(palette.text())
                                .child(opt.label.clone()),
                        )
                        .when_some(opt.description.clone(), |el, desc| {
                            el.child(
                                div()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .child(desc),
                            )
                        }),
                )
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(S_4))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S_6))
                    .child(icon(LucideIcon::Shield, 13.0, palette.signal()))
                    .child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child(question.header.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(FS_13))
                            .text_color(palette.text())
                            .truncate()
                            .child(question.question.clone()),
                    ),
            )
            .children(options)
    });

    div()
        .id(SharedString::from(format!(
            "ac-decision-{}",
            req.external_request_id
        )))
        .w_full()
        .p(px(S_12))
        .rounded(px(12.0))
        .bg(palette.card())
        .border_1()
        .border_color(palette.line_strong())
        .flex()
        .flex_col()
        .gap(px(S_8))
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(S_12))
                .children(question_blocks),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(S_8))
                .child(
                    div()
                        .id(SharedString::from(format!(
                            "ac-decision-deny-{}",
                            req.external_request_id
                        )))
                        .h(px(26.0))
                        .px(px(S_12))
                        .rounded(px(R_8))
                        .bg(palette.wash())
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash_strong()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.respond_to_approval(&tab_no, &req_id_no, false, cx);
                        }))
                        .child("跳过/拒绝"),
                )
                .child(
                    div()
                        .id(SharedString::from(format!(
                            "ac-decision-ok-{}",
                            req.external_request_id
                        )))
                        .h(px(26.0))
                        .px(px(S_12))
                        .rounded(px(R_8))
                        .bg(if can_submit {
                            palette.signal()
                        } else {
                            palette.wash_strong()
                        })
                        .text_size(px(FS_12))
                        .text_color(if can_submit {
                            palette.on_accent
                        } else {
                            palette.text_disabled()
                        })
                        .flex()
                        .items_center()
                        .when(can_submit, |el| {
                            el.cursor_pointer().hover(|s| s.opacity(0.9))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(ref label) = feedback {
                                this.respond_to_approval_with_feedback(
                                    &tab_ok,
                                    &req_id_ok,
                                    true,
                                    Some(label.clone()),
                                    cx,
                                );
                            }
                        }))
                        .child("确认选择"),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_structured_decision_questions_and_letters() {
        let json = r#"{
            "questions": [{
                "header": "方案",
                "question": "使用哪种布局？",
                "options": [
                    {"label": "极简单行", "description": "更干净"},
                    {"label": "卡片模式"}
                ]
            }]
        }"#;
        let qs = parse_decision_questions(json);
        assert_eq!(qs.len(), 1);
        assert_eq!(qs[0].options.len(), 2);
        assert_eq!(qs[0].options[0].description.as_deref(), Some("更干净"));
        assert_eq!(option_letter(0), 'A');
        assert_eq!(option_letter(1), 'B');
    }

    #[test]
    fn decision_feedback_handles_single_and_multi_question_answers() {
        let json = r#"{
            "questions": [
                {"header": "方案", "question": "布局？", "options": [{"label": "单栏"}, {"label": "分屏"}]},
                {"header": "权限", "question": "审批模式？", "options": [{"label": "手动"}, {"label": "自动"}]}
            ]
        }"#;
        let qs = parse_decision_questions(json);
        assert_eq!(qs.len(), 2);

        let mut one = HashMap::new();
        one.insert(0, 1);
        assert_eq!(decision_feedback(&qs[..1], &one).as_deref(), Some("分屏"));
        assert!(decision_feedback(&qs, &one).is_none());

        one.insert(1, 0);
        let feedback = decision_feedback(&qs, &one).expect("multi feedback");
        let parsed: serde_json::Value = serde_json::from_str(&feedback).expect("json answers");
        assert_eq!(parsed["布局？"], "分屏");
        assert_eq!(parsed["审批模式？"], "手动");
    }
}
