//! Phase 7 upstream 1:1 page bodies for all thirteen MagpieRS views.
//!
//! Every function here renders the same block order, headings, toolbars and
//! controls as `internal/gui/assets/index.html` + the bundled page plugins.
//! Shared controls live in `crate::widgets`; the shell (sidebar, topbar and
//! navigation) stays in `desktop.rs`.

use iced::widget::{button, column, container, row, space, svg, text, text_input};
use iced::{Alignment, Background, Border, Element, Font, Length, Padding};

use super::*;
use crate::desktop_backend::AgentRow;
use crate::widgets::{
    ACCENT_SWATCHES, accent_palette, chevron_row, dropdown_pill, search_input_pill,
    segmented_control, status_dot, toggle_switch,
};

fn push_row<'a>(
    rows: iced::widget::Column<'a, Message>,
    content: impl Into<Element<'a, Message>>,
) -> iced::widget::Column<'a, Message> {
    rows.push(container(content).padding(Padding::from([9.0, 2.0])))
}

fn divider_row<'a>(palette: SemanticPalette) -> Element<'a, Message> {
    container(space::vertical().height(1.0))
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(color(palette.line_2))),
            ..container::Style::default()
        })
        .into()
}

fn link_style(palette: SemanticPalette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: None,
            text_color: color(if hovered { palette.fg } else { palette.accent }),
            border: Border::default(),
            ..button::Style::default()
        }
    }
}

fn text_link<'a>(
    label: impl Into<String>,
    message: Option<Message>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    button(text(label.into()).size(12.0).line_height(1.2))
        .padding(Padding::from([3.0, 4.0]))
        .on_press_maybe(message)
        .style(link_style(palette))
        .into()
}

fn muted<'a>(value: impl Into<String>, palette: SemanticPalette) -> Element<'a, Message> {
    text(value.into())
        .size(11.5)
        .color(color(palette.muted))
        .into()
}

fn card_section<'a>(
    content: impl Into<Element<'a, Message>>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .padding(Padding::from([4.0, 16.0]))
        .style(card_style(palette, 12.0))
        .into()
}

fn search_bar<'a>(
    ui: &'a DesktopUiState,
    placeholder: &'a str,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    search_input_pill(placeholder, &ui.search, Message::SearchChanged, palette)
}

fn segmented_row<'a>(
    title: impl Into<String>,
    detail: impl Into<String>,
    labels: Vec<&'static str>,
    active: Option<usize>,
    messages: Vec<Message>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let choices = labels
        .into_iter()
        .zip(messages)
        .enumerate()
        .map(|(index, (label, message))| (label.to_string(), message, active == Some(index)))
        .collect();
    super::setting_choices(title, detail, choices, palette)
}

fn check_badge<'a>(done: bool, palette: SemanticPalette) -> Element<'a, Message> {
    if done {
        badge("已完成", palette.green, palette.green_soft, palette)
    } else {
        badge("待完成", palette.muted, palette.pill, palette)
    }
}

pub(super) fn agents_page<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let agents = &ui.snapshot.agents;
    let wired = |agent: &AgentRow| agent.matches_gateway || agent.state == "configured";
    let step1_done = !ui.snapshot.providers.is_empty();
    let step2_done = agents.iter().any(wired);
    let done_count = usize::from(step1_done) + usize::from(step2_done);

    let mut content = column![].spacing(10).width(Length::Fill);

    if !ui.quick_start_hidden {
        let step_line = |number: &'static str,
                         title: &'static str,
                         body: &'static str,
                         action: Element<'a, Message>,
                         done: bool|
         -> Element<'a, Message> {
            row![
                container(
                    text(number)
                        .size(12.5)
                        .font(Font {
                            weight: iced::font::Weight::Semibold,
                            ..Font::DEFAULT
                        })
                        .color(color(palette.fg))
                )
                .width(Length::Fixed(24.0))
                .height(Length::Fixed(24.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(pill_style(palette, palette.pill, palette.fg)),
                column![
                    row![
                        text(title).size(13.0).color(color(palette.fg)),
                        check_badge(done, palette),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    text(body).size(11.5).color(color(palette.muted)),
                ]
                .spacing(2)
                .width(Length::Fill),
                action,
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into()
        };
        let quick = column![
            row![
                text("快速上手")
                    .size(13.5)
                    .font(Font {
                        weight: iced::font::Weight::Semibold,
                        ..Font::DEFAULT
                    })
                    .color(color(palette.fg)),
                text(format!("已完成 {done_count}/2"))
                    .size(11.5)
                    .color(color(palette.muted)),
                space::horizontal(),
                text_link("×", Some(Message::HideQuickStart), palette),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            divider_row(palette),
            step_line(
                "1",
                "添加模型来源",
                "你已经付费的订阅、一个供应商，或一个 API 密钥",
                primary_button("添加供应商", Message::Navigate(View::Providers), palette),
                step1_done,
            ),
            divider_row(palette),
            step_line(
                "2",
                "接入一个 agent",
                "在 Agent 里一键把它的模型指向 magpie",
                if step2_done {
                    text_link("查看", Some(Message::Navigate(View::Agents)), palette)
                } else {
                    text_link("去接入", Some(Message::Navigate(View::Agents)), palette)
                },
                step2_done,
            ),
            divider_row(palette),
            step_line(
                "3",
                "设置路由（可选）",
                "路由组把每个请求发给合适的模型，一个模型出错时交给下一个",
                secondary_button(
                    "路由组",
                    Some(Message::Navigate(View::Groups)),
                    false,
                    palette
                ),
                false,
            ),
        ]
        .spacing(10);
        content = content.push(card_section(quick, palette));
    }

    let mut shown: Vec<&AgentRow> = agents.iter().filter(|agent| wired(agent)).collect();
    if shown.is_empty()
        && let Some(first) = agents.first()
    {
        shown.push(first);
    }
    let rest: Vec<&AgentRow> = agents
        .iter()
        .filter(|agent| {
            !shown
                .iter()
                .any(|shown_agent| shown_agent.label == agent.label)
        })
        .collect();

    let agent_row = |agent: &AgentRow| -> Element<'a, Message> {
        let active = wired(agent);
        let line = if active {
            "Magpie 的模型在它自己的模型列表里".to_string()
        } else {
            "用它自己的设置".to_string()
        };
        let icon: Element<'a, Message> = if agent.matches_gateway {
            badge("✓", palette.green, palette.green_soft, palette)
        } else {
            container(
                text(agent.label.chars().next().unwrap_or('?').to_string())
                    .size(12.0)
                    .color(color(palette.accent)),
            )
            .width(Length::Fixed(24.0))
            .height(Length::Fixed(24.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(pill_style(palette, palette.accent_soft, palette.accent))
            .into()
        };
        row![
            icon,
            column![
                row![
                    text(agent.label.clone())
                        .size(13.0)
                        .color(color(palette.fg)),
                    if active {
                        Element::from(status_dot(palette.green, 7.0))
                    } else {
                        Element::from(status_dot(palette.faint, 7.0))
                    },
                ]
                .spacing(7)
                .align_y(Alignment::Center),
                text(line).size(11.5).color(color(palette.muted)),
            ]
            .spacing(2)
            .width(Length::Fill),
            text_link("详情 ›", None, palette),
            toggle_switch(active, Message::WireAgent(agent.label.clone()), palette),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .padding(Padding::from([7.0, 2.0]))
        .into()
    };

    let mut list = column![].spacing(0);
    for (index, agent) in shown.iter().enumerate() {
        if index > 0 {
            list = list.push(divider_row(palette));
        }
        list = list.push(agent_row(agent));
    }
    if !rest.is_empty() {
        list = list.push(divider_row(palette));
        let fold_label = format!("显示其余 {} 个", rest.len());
        list = list.push(
            row![
                container(chevron_row(
                    fold_label,
                    None,
                    Some(Message::ToggleAgentsRest),
                    ui.agents_show_rest,
                    palette,
                ))
                .width(Length::Fill),
                secondary_button("管理", None, false, palette),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
        if ui.agents_show_rest {
            for agent in rest {
                list = list.push(divider_row(palette));
                list = list.push(agent_row(agent));
            }
        }
    }
    content = content.push(card_section(list, palette));

    let plans = column![
        row![
            text("方案")
                .size(13.0)
                .font(Font {
                    weight: iced::font::Weight::Semibold,
                    ..Font::DEFAULT
                })
                .color(color(palette.fg)),
            space::horizontal(),
            secondary_button("＋ 保存当前", None, false, palette),
        ]
        .align_y(Alignment::Center),
        text("还没有 · 保存各 Agent 的设置和资源库的分配，之后一键切回")
            .size(11.5)
            .color(color(palette.muted)),
    ]
    .spacing(6);
    content = content.push(card_section(plans, palette));
    content.into()
}

pub(super) fn sessions_page<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let sessions = &ui.snapshot.sessions;
    let toolbar = row![
        search_bar(ui, "搜索会话", palette),
        space::horizontal(),
        secondary_button("⇅", None, false, palette),
        secondary_button("回收站", None, false, palette),
        secondary_button(
            "设置 ›",
            Some(Message::OpenSettings(SettingsTab::General)),
            false,
            palette
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let body: Element<'a, Message> = if sessions.is_empty() {
        container(
            column![
                text("还没有会话").size(13.5).color(color(palette.fg)),
                text("本机 Claude Code、Codex、Hermes、OpenCode 和 Pi 的会话按运行目录列在这里。")
                    .size(11.5)
                    .color(color(palette.muted)),
            ]
            .spacing(6)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .align_x(Alignment::Center)
        .padding(Padding::from([28.0, 12.0]))
        .into()
    } else {
        let mut list = column![].spacing(8);
        for session in sessions {
            list = list.push(
                row![
                    column![
                        text(session.agent.clone())
                            .size(12.5)
                            .color(color(palette.fg)),
                        text(session.preview.clone())
                            .size(11.5)
                            .color(color(palette.fg_2)),
                        text(format!(
                            "{} 行 · {}",
                            session.lines,
                            human_bytes(session.size_bytes)
                        ))
                        .size(10.5)
                        .color(color(palette.muted)),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    badge(session.path.clone(), palette.fg_2, palette.pill, palette),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .padding(Padding::from([6.0, 2.0])),
            );
        }
        card_section(list, palette)
    };
    column![toolbar, space::vertical().height(10.0), body]
        .width(Length::Fill)
        .into()
}

pub(super) fn library_page<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let empty = |title: &'static str, body: &'static str| -> Element<'a, Message> {
        card_section(
            column![
                text(title).size(13.0).color(color(palette.fg)),
                text(body).size(11.5).color(color(palette.muted)),
            ]
            .spacing(6),
            palette,
        )
    };
    let body: Element<'a, Message> = match ui.library_tab {
        0 => empty(
            "还没有指令",
            "随时写一条给所有 Agent 共用的指令，它会出现在每个 Agent 的指令列表里。",
        ),
        1 => empty(
            "还没有记忆",
            "Agent 写下的项目记忆会保存在这里，并在下次对话里带上。",
        ),
        2 => {
            let filters = ["MCP 路由", "资源库中", "发现"];
            let mut filter_row = row![].spacing(6).align_y(Alignment::Center);
            for (index, label) in filters.into_iter().enumerate() {
                filter_row = filter_row.push(if index == 0 {
                    button(text(label).size(12.0).color(color(palette.fg)))
                        .padding(Padding::from([5.0, 11.0]))
                        .style(move |_, _| button::Style {
                            background: Some(Background::Color(color(palette.card))),
                            text_color: color(palette.fg),
                            border: Border {
                                color: color(palette.line),
                                width: 1.0,
                                radius: 999.0.into(),
                            },
                            ..button::Style::default()
                        })
                } else {
                    button(text(label).size(12.0).color(color(palette.muted)))
                        .padding(Padding::from([5.0, 11.0]))
                        .style(move |_, status| {
                            let hovered =
                                matches!(status, button::Status::Hovered | button::Status::Pressed);
                            button::Style {
                                background: if hovered {
                                    Some(Background::Color(color(palette.pill)))
                                } else {
                                    None
                                },
                                text_color: color(palette.muted),
                                border: Border {
                                    radius: 999.0.into(),
                                    ..Border::default()
                                },
                                ..button::Style::default()
                            }
                        })
                });
            }
            let mut mcp = column![
                row![
                    container(text("⚙").size(13.0).color(color(palette.muted)))
                        .width(Length::Fixed(24.0))
                        .height(Length::Fixed(24.0))
                        .align_x(Alignment::Center)
                        .align_y(Alignment::Center)
                        .style(pill_style(palette, palette.pill, palette.muted)),
                    column![
                        text("MCP 路由").size(13.0).color(color(palette.fg)),
                        text("在一个地址上提供资源库里的全部服务器，供任何应用连接。")
                            .size(11.5)
                            .color(color(palette.muted)),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    toggle_switch(false, Message::Refresh, palette),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .padding(Padding::from([8.0, 0.0])),
                divider_row(palette),
                row![
                    container(text("⌁").size(14.0).color(color(palette.muted)))
                        .width(Length::Fixed(24.0))
                        .height(Length::Fixed(24.0))
                        .align_x(Alignment::Center)
                        .align_y(Alignment::Center)
                        .style(pill_style(palette, palette.pill, palette.muted)),
                    text("MCP 调用").size(12.5).color(color(palette.fg)),
                    space::horizontal(),
                    text("›").size(15.0).color(color(palette.muted)),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .padding(Padding::from([8.0, 0.0])),
            ]
            .spacing(0);
            if !ui.snapshot.mcp_servers.is_empty() {
                let mut list = column![].spacing(6);
                for (name, command, arg_count, has_env) in &ui.snapshot.mcp_servers {
                    list = list.push(
                        row![
                            column![
                                text(name.clone()).size(12.0).color(color(palette.fg)),
                                text(command.clone()).size(10.5).color(color(palette.muted)),
                            ]
                            .spacing(2)
                            .width(Length::Fill),
                            badge(
                                format!("{arg_count} 个参数"),
                                palette.fg_2,
                                palette.pill,
                                palette
                            ),
                            if *has_env {
                                badge("含环境变量", palette.amber, palette.amber_soft, palette)
                            } else {
                                badge("无环境变量", palette.fg_2, palette.pill, palette)
                            },
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    );
                }
                mcp = mcp.push(divider_row(palette)).push(list.padding(0));
            }
            column![filter_row, card_section(mcp, palette)]
                .spacing(10)
                .into()
        }
        _ => {
            if ui.snapshot.skills.is_empty() {
                empty(
                    "还没有技能",
                    "把常用流程写成技能，Agent 会在需要时按步骤执行。",
                )
            } else {
                let mut list = column![].spacing(6);
                for (name, description, _path) in &ui.snapshot.skills {
                    list = list.push(
                        column![
                            text(name.clone()).size(12.5).color(color(palette.fg)),
                            text(description.clone())
                                .size(11.0)
                                .color(color(palette.muted)),
                        ]
                        .spacing(2),
                    );
                }
                card_section(list, palette)
            }
        }
    };
    body
}

pub(super) fn artifacts_page<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let toolbar = row![
        secondary_button("导入分享链接", None, false, palette),
        secondary_button("分享服务器", None, false, palette),
        space::horizontal(),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let body: Element<'a, Message> = if ui.snapshot.artifacts.is_empty() {
        let chips = [
            "把这周的 git 提交做成一页带图表的周报",
            "把这个项目的架构画成一张图",
            "给我做一个能用的番茄钟小工具",
        ];
        let mut chip_events = column![].spacing(6);
        for chip in chips {
            chip_events = chip_events.push(
                container(
                    row![text(chip).size(11.5).color(color(palette.fg_2)),]
                        .padding(Padding::from([6.0, 12.0])),
                )
                .width(Length::Shrink)
                .style(pill_style(palette, palette.pill, palette.fg_2)),
            );
        }
        card_section(
            column![
                text("还没有 Artifact").size(14.0).font(Font {
                    weight: iced::font::Weight::Semibold,
                    ..Font::DEFAULT
                }).color(color(palette.fg)),
                text("让 Agent 把回答做成网页：报告、图表、原型或小工具。页面会保存在这里，每个版本都在，可以随时打开或分享。")
                    .size(11.5)
                    .color(color(palette.muted)),
                space::vertical().height(4.0),
                chip_events,
            ]
            .spacing(8)
            .align_x(Alignment::Start),
            palette,
        )
    } else {
        let mut list = column![].spacing(0);
        for (index, artifact) in ui.snapshot.artifacts.iter().enumerate() {
            if index > 0 {
                list = list.push(divider_row(palette));
            }
            list = list.push(
                row![
                    column![
                        text(artifact.path.clone())
                            .size(12.5)
                            .color(color(palette.fg)),
                        text(format!("{} 字节 · {}", artifact.bytes, artifact.coll))
                            .size(10.5)
                            .color(color(palette.muted)),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    badge(
                        format!("v{}", artifact.version),
                        palette.accent,
                        palette.accent_soft,
                        palette
                    ),
                    secondary_button("预览", None, false, palette),
                    secondary_button("导出", None, false, palette),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .padding(Padding::from([8.0, 2.0])),
            );
        }
        card_section(list, palette)
    };
    column![toolbar, space::vertical().height(10.0), body]
        .width(Length::Fill)
        .into()
}

fn provider_row<'a>(
    ui: &'a DesktopUiState,
    provider: &'a ProviderRow,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let active = provider.active;
    let host = provider.host.trim();
    let summary = if provider.models.is_empty() {
        if host.is_empty() {
            "未配置模型".to_string()
        } else {
            format!("{host} · 0 个模型")
        }
    } else if host.is_empty() {
        format!("{} 个模型", provider.models.len())
    } else {
        format!("{host} · {} 个模型", provider.models.len())
    };
    let key_text = if provider.key_masked.is_empty() {
        "未设置密钥".to_string()
    } else {
        provider.key_masked.clone()
    };
    let logo = {
        let brand_file = {
            let by_name = provider.icon.as_deref().map(normalize_icon_name);
            let id_lower = provider.id.to_ascii_lowercase();
            let by_id = match id_lower.as_str() {
                "deepseek" => Some("deepseek-color.svg".to_string()),
                "openai" => Some("openai.svg".to_string()),
                "anthropic" => Some("anthropic.svg".to_string()),
                "github" => Some("github.svg".to_string()),
                "google" | "gemini" => Some("google-color.svg".to_string()),
                "meta" => Some("meta-color.svg".to_string()),
                _ => None,
            };
            by_name
                .clone()
                .filter(|name| ui.icons.peek(name).is_some())
                .or(by_id.filter(|name| ui.icons.peek(name).is_some()))
                .or(by_name)
        };
        let icon = brand_file
            .as_deref()
            .and_then(|name| ui.icons.peek(name))
            .map(|handle| {
                let mut svg = svg::Svg::new(handle).width(24).height(24);
                if !brand_file
                    .as_deref()
                    .is_some_and(|name| name.contains("-color"))
                {
                    svg = svg.style(move |_, _| svg::Style {
                        color: Some(color(theme_fg_color(palette))),
                    });
                }
                svg
            });
        if let Some(icon) = icon {
            Element::from(
                container(icon)
                    .width(Length::Fixed(32.0))
                    .height(Length::Fixed(32.0))
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
            )
        } else {
            let initial = provider
                .name
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            Element::from(
                container(text(initial).size(13.0).color(color(palette.accent)))
                    .width(Length::Fixed(32.0))
                    .height(Length::Fixed(32.0))
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center)
                    .style(pill_style(palette, palette.accent_soft, palette.accent)),
            )
        }
    };
    container(
        row![
            logo,
            column![
                text(provider.name.clone())
                    .size(13.0)
                    .color(color(palette.fg)),
                text(summary).size(11.5).color(color(palette.muted)),
            ]
            .spacing(3)
            .width(Length::Fill),
            if active {
                Element::from(status_dot(palette.green, 7.0))
            } else {
                Element::from(status_dot(palette.faint, 7.0))
            },
            text(key_text)
                .size(11.0)
                .font(Font::MONOSPACE)
                .color(color(palette.muted)),
            toggle_switch(
                active,
                Message::ToggleProvider(provider.id.clone()),
                palette
            ),
            button(text("›").size(15.0).color(color(palette.muted)))
                .padding(Padding::from([2.0, 8.0]))
                .on_press(Message::EditProvider(provider.id.clone()))
                .style(|_, status| {
                    let hovered =
                        matches!(status, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: if hovered {
                            Some(Background::Color(color(palette.pill)))
                        } else {
                            None
                        },
                        border: Border {
                            radius: 6.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                }),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .padding(Padding::from([7.0, 14.0])),
    )
    .width(Length::Fill)
    .into()
}

pub(super) fn providers_page<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let rows = ui.filtered_providers();
    let active: Vec<&ProviderRow> = rows
        .iter()
        .copied()
        .filter(|provider| provider.active)
        .collect();
    let disabled: Vec<&ProviderRow> = rows
        .iter()
        .copied()
        .filter(|provider| !provider.active)
        .collect();

    let toolbar = row![
        space::horizontal(),
        search_bar(ui, "查找供应商", palette),
        secondary_button("选择", None, false, palette),
        secondary_button(
            "账号已打码",
            Some(Message::ToggleAccountsMasked),
            ui.accounts_masked,
            palette,
        ),
        primary_button("＋ 添加供应商", Message::AddProvider, palette),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut content = column![toolbar].spacing(10).width(Length::Fill);
    if let Some(editor) = provider_editor(ui, palette) {
        content = content.push(editor);
    }

    if !active.is_empty() {
        let mut list = column![].spacing(0);
        for (index, provider) in active.iter().enumerate() {
            if index > 0 {
                list = list.push(divider_row(palette));
            }
            list = list.push(provider_row(ui, provider, palette));
        }
        content = content.push(card_section(list, palette));
    } else if ui.snapshot.providers.is_empty() {
        content = content.push(card_section(
            empty_state(
                "还没有供应商",
                "添加一个供应商，或者导入已有账号的密钥。",
                palette,
            ),
            palette,
        ));
    } else if disabled.is_empty() {
        content = content.push(card_section(
            empty_state("没有匹配的供应商", "换一个关键词再找找。", palette),
            palette,
        ));
    }

    if !disabled.is_empty() {
        let label = format!("已关闭的供应商 {}", disabled.len());
        let mut group_col = column![chevron_row(
            label,
            None,
            Some(Message::ToggleDisabledProviders),
            ui.providers_show_disabled,
            palette,
        )]
        .spacing(0);
        if ui.providers_show_disabled {
            let mut list = column![].spacing(0);
            for (index, provider) in disabled.iter().enumerate() {
                if index > 0 {
                    list = list.push(divider_row(palette));
                }
                list = list.push(provider_row(ui, provider, palette));
            }
            group_col = group_col.push(card_section(list, palette));
        }
        content = content.push(group_col);
    }
    content.into()
}

pub(super) fn routing_page<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let toolbar = row![
        text("路由 ▾")
            .size(13.0)
            .font(Font {
                weight: iced::font::Weight::Semibold,
                ..Font::DEFAULT
            })
            .color(color(palette.fg)),
        text("实时 · 网关正在做的决定")
            .size(11.5)
            .color(color(palette.muted)),
        space::horizontal(),
        secondary_button(
            "设置 ›",
            Some(Message::OpenSettings(SettingsTab::General)),
            false,
            palette
        ),
        secondary_button(
            "账号 已打码",
            Some(Message::ToggleAccountsMasked),
            ui.accounts_masked,
            palette
        ),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let body: Element<'a, Message> = if ui.snapshot.routing_traces.is_empty() {
        card_section(
            empty_state(
                "还没有路由决定",
                "当请求经过网关时，这里会实时显示每一次路由选择。",
                palette,
            ),
            palette,
        )
    } else {
        let mut list = column![].spacing(0);
        for (index, trace) in ui.snapshot.routing_traces.iter().take(20).enumerate() {
            if index > 0 {
                list = list.push(divider_row(palette));
            }
            let status = trace
                .status
                .map_or_else(|| "等待中".to_string(), |s| s.to_string());
            list = list.push(
                row![
                    text(trace.model.clone())
                        .size(12.0)
                        .color(color(palette.fg)),
                    badge(trace.endpoint.clone(), palette.fg_2, palette.pill, palette),
                    space::horizontal(),
                    text(format!("{} · {} 令牌", trace.account, trace.total_tokens))
                        .size(11.0)
                        .color(color(palette.muted)),
                    badge(status, palette.fg_2, palette.pill, palette),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .padding(Padding::from([7.0, 2.0])),
            );
        }
        card_section(list, palette)
    };
    column![toolbar, space::vertical().height(10.0), body]
        .width(Length::Fill)
        .into()
}

pub(super) fn groups_page<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let groups = ui.filtered_groups();
    let settings = &ui.snapshot.settings;

    let toolbar = row![
        secondary_button("路由组市场", None, false, palette),
        secondary_button("导入", None, false, palette),
        secondary_button("智能创建", None, false, palette),
        space::horizontal(),
        primary_button("＋ 新建组", Message::AddGroup, palette),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut content = column![toolbar].spacing(10).width(Length::Fill);
    if let Some(editor) = group_editor(ui, palette) {
        content = content.push(editor);
    }

    if groups.is_empty() {
        content = content.push(card_section(
            column![
                text("还没有路由组").size(13.0).color(color(palette.fg)),
                text("两个供应商都提供的模型会自动成组；「新建组」可组合任意模型。")
                    .size(11.5)
                    .color(color(palette.muted)),
            ]
            .spacing(4),
            palette,
        ));
    } else {
        let mut list = column![].spacing(0);
        for (index, group) in groups.iter().enumerate() {
            if index > 0 {
                list = list.push(divider_row(palette));
            }
            let members = if group.members.is_empty() {
                "还没有成员".to_string()
            } else {
                group.members.join(" · ")
            };
            list = list.push(
                row![
                    column![
                        row![
                            text(group.name.clone()).size(13.0).color(color(palette.fg)),
                            text(group.id.clone())
                                .size(10.5)
                                .color(color(palette.muted)),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                        text(members).size(11.5).color(color(palette.muted)),
                    ]
                    .spacing(3)
                    .width(Length::Fill),
                    if group.disabled {
                        badge("已停用", palette.muted, palette.pill, palette)
                    } else {
                        badge("已启用", palette.green, palette.green_soft, palette)
                    },
                    secondary_button(
                        "编辑",
                        Some(Message::EditGroup(group.id.clone())),
                        false,
                        palette
                    ),
                    toggle_switch(
                        !group.disabled,
                        Message::ToggleGroup(group.id.clone()),
                        palette
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .padding(Padding::from([7.0, 2.0])),
            );
        }
        content = content.push(card_section(list, palette));
    }

    let suffix_modes = [
        ("off", "关闭"),
        ("custom", "自定义名称不带供应商"),
        ("on", "开启"),
    ];
    let suffix_active = suffix_modes
        .iter()
        .position(|(mode, _)| *mode == settings.group_names.as_str())
        .or(Some(0));
    let suffix_labels: Vec<&'static str> = suffix_modes.iter().map(|(_, label)| *label).collect();
    let suffix_messages: Vec<Message> = suffix_modes
        .iter()
        .map(|(mode, _)| Message::GroupSuffixChosen((*mode).to_string()))
        .collect();

    let first_token_values = [0_i64, 30, 60, 120];
    let first_token_labels = ["一直等", "30 秒", "1 分钟", "2 分钟"];
    let first_active = first_token_values
        .iter()
        .position(|value| *value == settings.group_first_token)
        .or(Some(0));

    let patience_values = [0_i64, 60, 120, 240];
    let patience_labels = ["关闭", "1 分钟", "2 分钟", "4 分钟"];
    let patience_active = patience_values
        .iter()
        .position(|value| *value == settings.group_patience)
        .or(Some(0));

    let exclude_options: Vec<String> = std::iter::once("排除供应商…".to_string())
        .chain(
            ui.snapshot
                .providers
                .iter()
                .map(|provider| provider.name.clone()),
        )
        .collect();

    let mut settings_card = column![].spacing(0);
    let auto_row = row![
        column![
            text("自动创建路由组").size(12.5).color(color(palette.fg)),
            text("两个及以上供应商都提供的模型会自动成组（auto/…）。关闭后只列出和提供你新建或改过的组。")
                .size(11.0)
                .color(color(palette.muted)),
        ]
        .spacing(2)
        .width(Length::Fill),
        toggle_switch(settings.group_auto, Message::GroupAutoToggled(!settings.group_auto), palette),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .padding(Padding::from([9.0, 0.0]));
    settings_card = settings_card.push(auto_row);
    settings_card = settings_card.push(divider_row(palette));
    settings_card = settings_card.push(
        row![
            column![
                text("不参与自动成组").size(12.0).color(color(palette.fg_2)),
                text("排除的供应商不参与自动成组，仍可手动加入路由组。")
                    .size(11.0)
                    .color(color(palette.muted)),
            ]
            .spacing(2)
            .width(Length::Fill),
            dropdown_pill(palette, &exclude_options, Some(0), |_| Message::Refresh),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .padding(Padding::from([9.0, 0.0])),
    );
    settings_card = settings_card.push(divider_row(palette));
    settings_card = settings_card.push(
        container(segmented_row(
            "Agent 列表里的名称",
            "Agent 的模型列表里，路由组名后面是否带供应商。这是所有路由组共用的一个设置，也决定模型名后面是否带供应商。",
            suffix_labels,
            suffix_active,
            suffix_messages,
            palette,
        ))
        .padding(Padding::from([9.0, 0.0])),
    );
    settings_card = settings_card.push(divider_row(palette));
    settings_card = settings_card.push(
        container(segmented_row(
            "被限流时",
            "仍有额度却被限流的账号按厂商要求休息，之后回到原位继续使用。",
            vec!["保持原位", "排到最后"],
            Some(if settings.group_sink { 1 } else { 0 }),
            vec![
                Message::GroupSinkChosen(false),
                Message::GroupSinkChosen(true),
            ],
            palette,
        ))
        .padding(Padding::from([9.0, 0.0])),
    );
    settings_card = settings_card.push(divider_row(palette));
    settings_card = settings_card.push(
        container(segmented_row(
            "迟迟不出字",
            "每个成员都会先等这么久再换下一个，避免刚开始生成就被切走。",
            first_token_labels.to_vec(),
            first_active,
            first_token_values
                .iter()
                .map(|value| Message::GroupFirstTokenChosen(*value))
                .collect(),
            palette,
        ))
        .padding(Padding::from([9.0, 0.0])),
    );
    settings_card = settings_card.push(divider_row(palette));
    settings_card = settings_card.push(
        container(segmented_row(
            "成员全都忙",
            "所有成员都在冷却时，最多等这么久再放弃。",
            patience_labels.to_vec(),
            patience_active,
            patience_values
                .iter()
                .map(|value| Message::GroupPatienceChosen(*value))
                .collect(),
            palette,
        ))
        .padding(Padding::from([9.0, 0.0])),
    );
    settings_card = settings_card.push(divider_row(palette));
    settings_card = settings_card.push(chevron_row(
        "高级",
        None,
        Some(Message::ToggleGroupsAdvanced),
        ui.groups_advanced_open,
        palette,
    ));
    if ui.groups_advanced_open {
        settings_card = settings_card.push(divider_row(palette));
        settings_card = settings_card.push(
            row![
                column![
                    text("冷却后恢复顺序").size(12.0).color(color(palette.fg_2)),
                    text("按每个供应商的恢复时间回到原来的顺序。")
                        .size(11.0)
                        .color(color(palette.muted)),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .padding(Padding::from([9.0, 0.0])),
        );
    }
    content = content.push(card_section(settings_card, palette));
    content.into()
}

pub(super) fn gateway_page<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let gateway = &ui.snapshot.gateway;
    let port = ui.snapshot.settings.port;
    let addr = gateway
        .addr
        .clone()
        .unwrap_or_else(|| format!("http://127.0.0.1:{port}"));
    let base = if addr.starts_with("http://") || addr.starts_with("https://") {
        addr.clone()
    } else {
        format!("http://{addr}")
    };
    let model_count: usize = ui
        .snapshot
        .providers
        .iter()
        .filter(|provider| provider.active)
        .map(|provider| provider.models.len())
        .sum();

    let mut status_card = column![
        row![
            if gateway.running {
                Element::from(status_dot(palette.green, 8.0))
            } else {
                Element::from(status_dot(palette.faint, 8.0))
            },
            text("网关")
                .size(14.0)
                .font(Font {
                    weight: iced::font::Weight::Semibold,
                    ..Font::DEFAULT
                })
                .color(color(palette.fg)),
            if gateway.running {
                badge("运行中", palette.green, palette.green_soft, palette)
            } else {
                badge("已停止", palette.muted, palette.pill, palette)
            },
            space::horizontal(),
            secondary_button("聊天页面", None, false, palette),
            secondary_button("重启网关", Some(Message::RestartGateway), false, palette),
        ]
        .spacing(9)
        .align_y(Alignment::Center),
        text(format!(
            "{model_count} 个模型 · 尚无 Agent 经由此路由 · 五种 API，一个地址"
        ))
        .size(11.5)
        .color(color(palette.muted)),
    ]
    .spacing(6);
    if let Some(error) = gateway.error.as_ref() {
        status_card = status_card.push(text(error.clone()).size(11.5).color(color(palette.red)));
    }
    status_card = status_card.push(divider_row(palette));
    let lan_labels = vec!["本机".to_string(), "局域网".to_string()];
    status_card = status_card.push(
        row![
            text("局域网共享").size(12.5).color(color(palette.fg)),
            segmented_control(
                &lan_labels,
                Some(usize::from(ui.snapshot.settings.lan)),
                move |index| Message::LanToggled(index == 1),
                palette,
            ),
            text(if ui.snapshot.settings.lan {
                format!("局域网 · {base}")
            } else {
                format!("本机 · {base}")
            })
            .size(11.5)
            .font(Font::MONOSPACE)
            .color(color(palette.muted)),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    );
    status_card = status_card.push(divider_row(palette));
    status_card = status_card.push(
        text("网关密钥给其他电脑、连到这台电脑的隧道（如 Cloudflare Tunnel）和网页用：打开「局域网共享」，或在设置里列出网页后，在这里添加。这台电脑上的 Agent 不需要密钥。")
            .size(11.0)
            .color(color(palette.muted)),
    );
    let mut content = column![card_section(status_card, palette)]
        .spacing(10)
        .width(Length::Fill);

    // Connect block: URL, gateway API key and the model list.
    let mut connect = column![
        row![
            text("接入")
                .size(13.0)
                .font(Font {
                    weight: iced::font::Weight::Semibold,
                    ..Font::DEFAULT
                })
                .color(color(palette.fg)),
            space::horizontal(),
            secondary_button("复制全部 ID", None, false, palette),
        ]
        .align_y(Alignment::Center),
        divider_row(palette),
        row![
            text("地址")
                .size(11.5)
                .color(color(palette.muted))
                .width(Length::Fixed(88.0)),
            text(format!("{base}/v1"))
                .size(12.0)
                .font(Font::MONOSPACE)
                .color(color(palette.fg)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        divider_row(palette),
        row![
            text("API 密钥")
                .size(11.5)
                .color(color(palette.muted))
                .width(Length::Fixed(88.0)),
            text("magpie")
                .size(12.0)
                .font(Font::MONOSPACE)
                .color(color(palette.fg)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(8);
    if model_count == 0 {
        connect = connect.push(divider_row(palette));
        connect = connect.push(
            text("还没有可用模型，先在供应商里打开一个。")
                .size(11.5)
                .color(color(palette.muted)),
        );
    } else {
        let mut models = column![].spacing(0);
        for provider in &ui.snapshot.providers {
            if !provider.active {
                continue;
            }
            for model in &provider.models {
                models = models.push(divider_row(palette));
                models = models.push(
                    row![
                        text(format!("{}/{}", provider.id, model))
                            .size(12.0)
                            .font(Font::MONOSPACE)
                            .color(color(palette.fg)),
                        space::horizontal(),
                        text(provider.name.clone())
                            .size(11.5)
                            .color(color(palette.muted)),
                    ]
                    .spacing(8)
                    .padding(Padding::from([7.0, 0.0])),
                );
            }
        }
        connect = connect.push(divider_row(palette));
        connect = connect.push(
            row![
                text("模型").size(11.5).color(color(palette.muted)),
                badge(
                    model_count.to_string(),
                    palette.accent,
                    palette.accent_soft,
                    palette
                ),
                space::horizontal(),
                text_link("对 agent", None, palette),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
        connect = connect.push(models);
    }
    content = content.push(card_section(connect, palette));

    content = content.push(card_section(
        column![
            text("最近调用")
                .size(13.0)
                .font(Font {
                    weight: iced::font::Weight::Semibold,
                    ..Font::DEFAULT
                })
                .color(color(palette.fg)),
            text("尚无调用记录 · 0 次请求 · 0 个令牌")
                .size(11.5)
                .color(color(palette.muted)),
        ]
        .spacing(4),
        palette,
    ));
    content.into()
}

pub(super) fn usage_page<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let usage = &ui.snapshot.usage;
    let range_labels = ["今天", "24 小时", "7 天", "30 天", "全部", "自定义"];
    let range_owned: Vec<String> = range_labels.iter().map(|s| (*s).to_string()).collect();
    let refresh_options = vec![
        "5 秒".to_string(),
        "10 秒".to_string(),
        "30 秒".to_string(),
        "关闭".to_string(),
    ];
    let toolbar = row![
        segmented_control(
            &range_owned,
            Some(ui.usage_range),
            Message::UsageRangeChosen,
            palette,
        ),
        space::horizontal(),
        secondary_button("刷新", Some(Message::Refresh), false, palette),
        dropdown_pill(palette, &refresh_options, Some(0), |_| Message::Refresh),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let is_empty = usage.requests == 0 && usage.recent.is_empty() && usage.buckets.is_empty();
    let body: Element<'a, Message> = if is_empty {
        container(
            column![
                text("今天没有调用").size(13.0).color(color(palette.fg)),
                text("这里统计经过 magpie 的调用，以及各 agent 自己会话文件里的调用。")
                    .size(11.5)
                    .color(color(palette.muted)),
            ]
            .spacing(6)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .align_x(Alignment::Center)
        .padding(Padding::from([30.0, 12.0]))
        .into()
    } else {
        let mut content = column![].spacing(10);
        let stats = row![
            metric_card(
                "请求",
                usage.requests.to_string(),
                "经过网关的调用",
                palette
            ),
            metric_card("令牌", usage.tokens.to_string(), "输入与输出合计", palette),
            metric_card("输入令牌", usage.prompt_tokens.to_string(), "", palette),
            metric_card("输出令牌", usage.completion_tokens.to_string(), "", palette),
            metric_card("估算费用", format!("${:.4}", usage.cost_usd), "", palette),
        ]
        .spacing(10);
        content = content.push(card_section(stats, palette));
        if !usage.buckets.is_empty() {
            let max_tokens = usage
                .buckets
                .iter()
                .map(|(_, tokens, _)| *tokens)
                .max()
                .unwrap_or(1)
                .max(1);
            let mut bars = column![].spacing(6);
            for (day, tokens, requests) in usage.buckets.iter().rev() {
                let pct = usage_bar_pct(*tokens, max_tokens);
                bars = bars.push(
                    row![
                        text(day.clone())
                            .size(11.0)
                            .width(Length::Fixed(104.0))
                            .color(color(palette.muted)),
                        badge(
                            format!("{pct}%"),
                            palette.accent,
                            palette.accent_soft,
                            palette
                        ),
                        text(format!("{tokens} 令牌 · {requests} 次请求"))
                            .size(10.5)
                            .color(color(palette.muted)),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
            }
            content = content.push(card_section(
                column![text("用量趋势").size(12.5).color(color(palette.fg)), bars].spacing(8),
                palette,
            ));
        }
        if !usage.recent.is_empty() {
            let mut list = column![].spacing(0);
            for (index, row_data) in usage.recent.iter().take(12).enumerate() {
                if index > 0 {
                    list = list.push(divider_row(palette));
                }
                list = list.push(
                    row![
                        text(
                            row_data
                                .model
                                .clone()
                                .unwrap_or_else(|| "未知模型".to_string())
                        )
                        .size(12.0)
                        .color(color(palette.fg)),
                        space::horizontal(),
                        text(format!(
                            "{} 令牌 · ${:.4}",
                            row_data.total_tokens, row_data.cost_usd
                        ))
                        .size(11.0)
                        .color(color(palette.muted)),
                        row_data.status.map_or_else(
                            || badge("—", palette.fg_2, palette.pill, palette),
                            |status| badge(status.to_string(), palette.fg_2, palette.pill, palette),
                        ),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .padding(Padding::from([6.0, 2.0])),
                );
            }
            content = content.push(card_section(
                column![text("最近请求").size(12.5).color(color(palette.fg)), list].spacing(8),
                palette,
            ));
        }
        content.into()
    };

    column![toolbar, space::vertical().height(10.0), body]
        .width(Length::Fill)
        .into()
}

pub(super) fn masking_page<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let masking = &ui.snapshot.masking;
    let mut hero = column![
        row![
            text("没让厂商看到的")
                .size(14.0)
                .font(Font {
                    weight: iced::font::Weight::Semibold,
                    ..Font::DEFAULT
                })
                .color(color(palette.fg)),
            space::horizontal(),
            text_link(
                "设置 › 隐私与安全",
                Some(Message::OpenSettings(SettingsTab::Privacy)),
                palette,
            ),
            secondary_button(
                if masking.masking_off {
                    "开启脱敏"
                } else {
                    "关闭脱敏"
                },
                Some(Message::MaskingFlagToggled("off", !masking.masking_off)),
                false,
                palette,
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        text("每个请求离开这台电脑前在本机脱敏，回复里再换回原样")
            .size(11.5)
            .color(color(palette.muted)),
        space::vertical().height(6.0),
        row![
            column![
                text("0")
                    .size(34.0)
                    .font(Font {
                        weight: iced::font::Weight::Semibold,
                        ..Font::DEFAULT
                    })
                    .color(color(palette.fg)),
                text("处已脱敏").size(11.5).color(color(palette.muted)),
                text("0 不同的值    0 请求")
                    .size(11.0)
                    .color(color(palette.muted)),
            ]
            .spacing(2),
            space::horizontal(),
            container(
                text("带着密钥、密码或个人信息的请求，一发出就会出现在这里")
                    .size(11.0)
                    .color(color(palette.muted))
            )
            .align_y(Alignment::Center)
            .padding(Padding::from([20.0, 0.0])),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(6);
    if masking.masking_off {
        hero = hero.push(text("脱敏已关闭").size(11.5).color(color(palette.amber)));
    }

    let demo = row![
        container(text("鹊").size(13.0).color(color(palette.accent)),)
            .width(Length::Fixed(30.0))
            .height(Length::Fixed(30.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(pill_style(palette, palette.accent_soft, palette.accent)),
        column![
            text("脱敏原理演示").size(13.0).color(color(palette.fg)),
            text("小鹊带你走一遍一条请求：密码在离开前换成编码，回信到了再在你的电脑上换回来")
                .size(11.5)
                .color(color(palette.muted)),
        ]
        .spacing(2)
        .width(Length::Fill),
        text("0:27").size(11.0).color(color(palette.muted)),
        text("›").size(15.0).color(color(palette.muted)),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let filter_labels = vec![
        "按请求".to_string(),
        "按值".to_string(),
        "● 实时".to_string(),
    ];
    let filter_row = row![
        segmented_control(
            &filter_labels,
            Some(ui.masking_tab),
            Message::SelectMaskingTab,
            palette,
        ),
        space::horizontal(),
        search_bar(ui, "查找脱敏过的词", palette),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let empty = container(
        text("还没有脱敏过任何内容")
            .size(11.5)
            .color(color(palette.muted)),
    )
    .width(Length::Fill)
    .align_x(Alignment::Center)
    .padding(Padding::from([38.0, 12.0]));

    column![
        card_section(hero, palette),
        space::vertical().height(10.0),
        card_section(demo, palette),
        space::vertical().height(10.0),
        filter_row,
        space::vertical().height(6.0),
        row![badge("全部 0", palette.fg, palette.sel, palette)],
        empty,
        muted("记录只存在这台电脑上，保留 30 天，不含原值", palette),
    ]
    .width(Length::Fill)
    .into()
}

pub(super) fn plugins_page<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let settings = &ui.snapshot.settings;
    let toolbar = row![
        text("国内镜像").size(12.0).color(color(palette.fg)),
        toggle_switch(
            settings.plugin_mirror,
            Message::PluginMirrorToggled(!settings.plugin_mirror),
            palette,
        ),
        space::horizontal(),
        search_bar(ui, "搜索插件和 npm...", palette),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let source_options = vec![
        "全部".to_string(),
        "npm".to_string(),
        "GitHub".to_string(),
        "本地".to_string(),
    ];
    let sort_options = vec!["最热".to_string(), "最新".to_string(), "名称".to_string()];
    let filter_row = row![
        badge("全部 0", palette.fg, palette.sel, palette),
        text("来源").size(11.5).color(color(palette.muted)),
        dropdown_pill(palette, &source_options, Some(0), |_| Message::Refresh),
        text("排序").size(11.5).color(color(palette.muted)),
        dropdown_pill(palette, &sort_options, Some(0), |_| Message::Refresh),
        space::horizontal(),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let install_row = row![
        text("已有想装的？").size(12.0).color(color(palette.fg)),
        text_input(
            "npm 包名、GitHub 仓库 (github:owner/repo) 或本机文件夹",
            &ui.install_draft,
        )
        .on_input(Message::InstallDraftChanged)
        .padding(Padding::from([7.0, 10.0]))
        .size(12.0)
        .width(Length::Fill)
        .style(text_input_style(palette)),
        secondary_button("安装", None, false, palette),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let warning_row = row![
        container(space::horizontal().width(Length::Fixed(1.0)))
            .width(Length::Fixed(1.0))
            .height(Length::Fixed(12.0))
            .style(move |_| container::Style {
                background: Some(Background::Color(color(palette.amber))),
                ..container::Style::default()
            }),
        text("插件是他人的代码，会拿到你的登录或看到你的请求：只安装你信任的。")
            .size(11.0)
            .color(color(palette.muted)),
        space::horizontal(),
        text_link("编写插件 ↗", None, palette),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut content = column![toolbar, filter_row, install_row, warning_row]
        .spacing(10)
        .width(Length::Fill);

    match ui.plugins_tab {
        0 => {
            content = content.push(card_section(
                column![
                    text("内置功能").size(12.5).color(color(palette.fg)),
                    text("网关、资源库、用量、脱敏与会话都由内置功能提供。")
                        .size(11.5)
                        .color(color(palette.muted)),
                ]
                .spacing(4),
                palette,
            ));
        }
        1 => {}
        _ => {
            if ui.snapshot.plugins.is_empty() {
                content = content.push(card_section(
                    empty_state(
                        "还没有安装插件",
                        "在上方输入 npm 包名或 GitHub 仓库即可安装。",
                        palette,
                    ),
                    palette,
                ));
            } else {
                let mut list = column![].spacing(0);
                for (index, plugin) in ui.snapshot.plugins.iter().enumerate() {
                    if index > 0 {
                        list = list.push(divider_row(palette));
                    }
                    list = list.push(
                        row![
                            container(text("P").size(12.0).color(color(palette.accent)))
                                .width(Length::Fixed(30.0))
                                .height(Length::Fixed(30.0))
                                .align_x(Alignment::Center)
                                .align_y(Alignment::Center)
                                .style(pill_style(palette, palette.accent_soft, palette.accent)),
                            column![
                                text(plugin.name.clone())
                                    .size(12.5)
                                    .color(color(palette.fg)),
                                text(format!("v{}", plugin.version))
                                    .size(11.0)
                                    .color(color(palette.muted)),
                            ]
                            .spacing(2)
                            .width(Length::Fill),
                            if plugin.gateway_hook {
                                Element::from(badge(
                                    "网关钩子",
                                    palette.green,
                                    palette.green_soft,
                                    palette,
                                ))
                            } else {
                                Element::from(badge("已加载", palette.fg_2, palette.pill, palette))
                            },
                            secondary_button(
                                "移除",
                                Some(Message::PluginRemove(plugin.name.clone())),
                                false,
                                palette,
                            ),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center)
                        .padding(Padding::from([7.0, 2.0])),
                    );
                }
                content = content.push(card_section(list, palette));
            }
        }
    }
    content.into()
}

pub(super) fn skydive_page<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let _ = ui;
    column![
        card_section(
            row![
                column![
                    text("把任务交给 magpie")
                        .size(14.0)
                        .color(color(palette.fg)),
                    text("拖进一个视频或网页，让它边看边说出下一步怎么点。")
                        .size(11.5)
                        .color(color(palette.muted)),
                ]
                .spacing(4)
                .width(Length::Fill),
                badge("已关闭", palette.muted, palette.pill, palette),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            palette,
        ),
        space::vertical().height(10.0),
        card_section(
            column![
                text("需要的权限").size(13.0).color(color(palette.fg)),
                permission_row(
                    "屏幕录制",
                    "用来观看你让它看的窗口。",
                    palette,
                    Language::Zh
                ),
                permission_row(
                    "辅助功能",
                    "用来在你允许时点击和输入。",
                    palette,
                    Language::Zh
                ),
                permission_row(
                    "麦克风",
                    "用来说话，或听视频里的声音。",
                    palette,
                    Language::Zh
                ),
                text("所有处理都在本机完成，画面和声音不会发到别处。")
                    .size(11.0)
                    .color(color(palette.muted)),
            ]
            .spacing(8),
            palette,
        ),
        space::vertical().height(10.0),
        card_section(
            column![
                row![
                    text("怎么用").size(13.0).color(color(palette.fg)),
                    space::horizontal(),
                    badge("平衡", palette.accent, palette.accent_soft, palette),
                ]
                .align_y(Alignment::Center),
                text("选好模型后，Skydive 会按你的要求观看、讲解或执行。")
                    .size(11.5)
                    .color(color(palette.muted)),
                secondary_button("高级", None, false, palette),
            ]
            .spacing(8),
            palette,
        ),
    ]
    .width(Length::Fill)
    .into()
}

pub(super) fn settings_page<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    match ui.settings_tab {
        SettingsTab::General => settings_general(ui, palette),
        SettingsTab::Allowances => settings_info(
            "额度",
            &[
                ("菜单栏额度", "在菜单栏和快捷面板里显示每个账号的剩余额度。"),
                ("货币", "额度与费用按所选货币显示。"),
                ("提醒渠道", "额度不足或恢复时通过通知提醒。"),
            ],
            palette,
        ),
        SettingsTab::Network => settings_network(ui, palette),
        SettingsTab::Models => settings_info(
            "模型",
            &[
                (
                    "供应商来源",
                    &format!(
                        "已配置 {} 个 · 已启用 {} 个",
                        ui.snapshot.providers.len(),
                        ui.snapshot.providers.iter().filter(|p| p.active).count()
                    ),
                ),
                ("路由组", &ui.snapshot.groups.len().to_string()),
                (
                    "重试策略",
                    &format!(
                        "最多重试 {} 次 · 状态码 {}",
                        ui.snapshot.settings.retry_count.unwrap_or(3),
                        ui.snapshot
                            .settings
                            .retry_codes
                            .as_deref()
                            .unwrap_or("429,5xx")
                    ),
                ),
            ],
            palette,
        ),
        SettingsTab::Privacy => settings_info(
            "隐私与安全",
            &[
                (
                    "脱敏",
                    if ui.snapshot.masking.masking_off {
                        "已关闭：请求会原样发给供应商。"
                    } else {
                        "已开启：密钥、密码与个人信息在离开本机前脱敏。"
                    },
                ),
                (
                    "网络与共享",
                    if ui.snapshot.settings.lan {
                        "局域网里的设备可以访问网关。"
                    } else {
                        "只在本机回环地址上监听。"
                    },
                ),
                (
                    "凭据",
                    "密钥只保存在本机配置文件里，界面只显示打码后的预览。",
                ),
            ],
            palette,
        ),
        SettingsTab::Observability => settings_info(
            "可观测性",
            &[
                ("当前网关", "实时显示网关状态、路由决定与最近调用。"),
                ("用量导出", "可以把用量记录导出为 CSV 文件。"),
            ],
            palette,
        ),
        SettingsTab::Sync => settings_info(
            "同步与备份",
            &[
                ("后端", "支持 WebDAV、S3 与 GitHub 同步。"),
                ("本地配置", &ui.snapshot.config_dir.clone()),
            ],
            palette,
        ),
        SettingsTab::Plugins => settings_info(
            "插件",
            &[
                ("已安装包", &ui.snapshot.plugins.len().to_string()),
                ("动态供应商", &ui.snapshot.dynamic_providers.to_string()),
                (
                    "插件宿主",
                    if ui.snapshot.gateway.host_running {
                        "运行中"
                    } else {
                        "按需启动"
                    },
                ),
            ],
            palette,
        ),
        SettingsTab::About => settings_about(ui, palette),
    }
}

fn setting_label_row<'a>(label: &'a str, palette: SemanticPalette) -> Element<'a, Message> {
    text(label)
        .size(12.5)
        .line_height(1.2)
        .color(color(palette.fg))
        .into()
}

fn settings_general<'a>(ui: &'a DesktopUiState, palette: SemanticPalette) -> Element<'a, Message> {
    let settings = &ui.snapshot.settings;
    let theme_labels = [
        "跟随系统".to_string(),
        "浅色".to_string(),
        "深色".to_string(),
    ];
    let theme_index = match settings.theme {
        ThemePreference::System => 0,
        ThemePreference::Light => 1,
        ThemePreference::Dark => 2,
    };
    let on_off = vec!["关闭".to_string(), "开启".to_string()];
    let sizes = [100_i64, 110, 115, 120, 125, 150];
    let size_labels: Vec<String> = sizes.iter().map(|s| format!("{s}%")).collect();
    let size_index = sizes
        .iter()
        .position(|s| *s == settings.text_size)
        .or(Some(2));
    let font_options = vec!["系统默认".to_string()];
    let selected_accent = if settings.accent.is_empty() {
        palette.accent
    } else {
        settings.accent.as_str()
    };

    let mut rows = column![].spacing(0);
    rows = push_row(
        rows,
        row![
            setting_label_row("外观", palette),
            space::horizontal(),
            segmented_control(
                &theme_labels,
                Some(theme_index),
                |index| {
                    let theme = match index {
                        0 => ThemePreference::System,
                        1 => ThemePreference::Light,
                        _ => ThemePreference::Dark,
                    };
                    Message::ThemeChosen(theme)
                },
                palette,
            ),
        ]
        .align_y(Alignment::Center),
    );
    rows = rows.push(divider_row(palette));

    rows = push_row(
        rows,
        row![
            setting_label_row("增加对比度", palette),
            space::horizontal(),
            segmented_control(
                &on_off,
                Some(usize::from(settings.contrast == "more")),
                |index| Message::ContrastToggled(index == 1),
                palette,
            ),
        ]
        .align_y(Alignment::Center),
    );
    rows = rows.push(divider_row(palette));

    rows = push_row(
        rows,
        row![
            setting_label_row("强调色", palette),
            space::horizontal(),
            accent_palette(
                &ACCENT_SWATCHES,
                selected_accent,
                |swatch| Message::AccentChosen(swatch.to_string()),
                palette,
            ),
        ]
        .align_y(Alignment::Center),
    );
    rows = rows.push(divider_row(palette));

    rows = push_row(
        rows,
        row![
            setting_label_row("背景图片", palette),
            space::horizontal(),
            text_link("选择文件夹", None, palette),
            text_link("选择图片", None, palette),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    );
    rows = rows.push(divider_row(palette));

    rows = push_row(
        rows,
        row![
            setting_label_row("色盲模式", palette),
            space::horizontal(),
            segmented_control(
                &on_off,
                Some(usize::from(settings.colorblind)),
                |index| Message::ColorblindToggled(index == 1),
                palette,
            ),
        ]
        .align_y(Alignment::Center),
    );
    rows = rows.push(divider_row(palette));

    rows = push_row(
        rows,
        row![
            setting_label_row("减弱动态效果", palette),
            space::horizontal(),
            segmented_control(
                &on_off,
                Some(usize::from(settings.reduce_motion)),
                |index| Message::ReduceMotionToggled(index == 1),
                palette,
            ),
        ]
        .align_y(Alignment::Center),
    );
    rows = rows.push(divider_row(palette));

    rows = push_row(
        rows,
        row![
            setting_label_row("加载时的喜鹊", palette),
            space::horizontal(),
            segmented_control(
                &on_off,
                Some(usize::from(!settings.no_bird)),
                |index| Message::BirdToggled(index == 1),
                palette,
            ),
        ]
        .align_y(Alignment::Center),
    );
    rows = rows.push(divider_row(palette));

    rows = push_row(
        rows,
        row![
            setting_label_row("智能路由已省", palette),
            space::horizontal(),
            segmented_control(
                &on_off,
                Some(usize::from(settings.savings_shown)),
                |index| Message::SavingsToggled(index == 1),
                palette,
            ),
        ]
        .align_y(Alignment::Center),
    );
    rows = rows.push(divider_row(palette));

    rows = push_row(
        rows,
        row![
            setting_label_row("文字大小", palette),
            space::horizontal(),
            segmented_control(
                &size_labels,
                size_index,
                move |index| Message::TextSizeChosen(sizes[index]),
                palette,
            ),
        ]
        .align_y(Alignment::Center),
    );
    rows = rows.push(divider_row(palette));

    // UI font row with preview.
    rows = push_row(
        rows,
        row![
            column![
                setting_label_row("界面字体", palette),
                text("无法读取已安装字体")
                    .size(10.5)
                    .color(color(palette.red)),
            ]
            .spacing(1),
            space::horizontal(),
            column![
                row![
                    dropdown_pill(palette, &font_options, Some(0), |_| Message::UiFontChosen(
                        "system".to_string()
                    )),
                    secondary_button("系统默认", None, false, palette),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                text("Aa 0123 · 中文").size(11.5).color(color(palette.fg_2)),
            ]
            .spacing(4),
        ]
        .align_y(Alignment::Center),
    );
    rows = rows.push(divider_row(palette));

    // Code font row with preview.
    rows = push_row(
        rows,
        row![
            column![
                setting_label_row("代码字体", palette),
                text("无法读取已安装字体")
                    .size(10.5)
                    .color(color(palette.red)),
            ]
            .spacing(1),
            space::horizontal(),
            column![
                row![
                    dropdown_pill(
                        palette,
                        &font_options,
                        Some(0),
                        |_| Message::CodeFontChosen("mono".to_string())
                    ),
                    secondary_button("系统默认", None, false, palette),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                text("Aa 0123 · 中文").size(11.5).color(color(palette.fg_2)),
            ]
            .spacing(4),
        ]
        .align_y(Alignment::Center),
    );

    let general_card = card_section(rows, palette);

    let lang_options = vec![
        "简体中文".to_string(),
        "English".to_string(),
        "繁體中文".to_string(),
        "日本語".to_string(),
        "Deutsch".to_string(),
        "한국어".to_string(),
    ];
    let lang_codes = ["zh", "en", "zh-TW", "ja", "de", "ko"];
    let lang_index = lang_codes
        .iter()
        .position(|code| *code == settings.language.as_str())
        .or(Some(0));
    let language_card = card_section(
        row![
            setting_label_row("语言", palette),
            space::horizontal(),
            dropdown_pill(palette, &lang_options, lang_index, move |index| {
                Message::LanguageChosen(lang_codes.get(index).copied().unwrap_or("zh").to_string())
            },),
        ]
        .align_y(Alignment::Center),
        palette,
    );

    let show_features = card_section(
        row![
            setting_label_row("显示哪些功能", palette),
            space::horizontal(),
            muted("全部", palette),
            text_link("修改", None, palette),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        palette,
    );
    let sidebar_pages = card_section(
        row![
            setting_label_row("侧边栏页面", palette),
            space::horizontal(),
            muted("全部显示", palette),
        ]
        .align_y(Alignment::Center),
        palette,
    );
    let tray_card = card_section(
        segmented_row(
            "点击托盘图标",
            "",
            vec!["打开快捷面板", "打开主窗口"],
            Some(if settings.tray == "window" { 1 } else { 0 }),
            vec![
                Message::TrayBehaviorChosen("panel".to_string()),
                Message::TrayBehaviorChosen("window".to_string()),
            ],
            palette,
        ),
        palette,
    );
    let dock_card = card_section(
        segmented_row(
            "程序坞图标",
            "",
            vec!["隐藏", "有窗口时显示", "始终显示"],
            Some(match settings.dock.as_str() {
                "off" => 0,
                "window" => 1,
                _ => 2,
            }),
            vec![
                Message::DockChosen("off".to_string()),
                Message::DockChosen("window".to_string()),
                Message::DockChosen("on".to_string()),
            ],
            palette,
        ),
        palette,
    );

    column![
        general_card,
        space::vertical().height(10.0),
        language_card,
        space::vertical().height(10.0),
        show_features,
        space::vertical().height(10.0),
        sidebar_pages,
        space::vertical().height(10.0),
        tray_card,
        space::vertical().height(10.0),
        dock_card,
    ]
    .width(Length::Fill)
    .into()
}

fn settings_network<'a>(ui: &'a DesktopUiState, palette: SemanticPalette) -> Element<'a, Message> {
    let settings = &ui.snapshot.settings;
    let port_valid = ui
        .port_draft
        .trim()
        .parse::<u16>()
        .is_ok_and(|port| port >= 1024);
    let mut rows = column![].spacing(0);
    rows = rows.push(
        container(
            row![
                column![
                    text("网关端口").size(12.5).color(color(palette.fg)),
                    text(format!(
                        "http://127.0.0.1:{} · 范围 1024–65535",
                        settings.port
                    ))
                    .size(11.0)
                    .color(color(palette.muted)),
                ]
                .spacing(2)
                .width(Length::Fill),
                text_input("13425", &ui.port_draft)
                    .on_input(Message::PortChanged)
                    .padding(Padding::from([7.0, 10.0]))
                    .size(12.5)
                    .width(Length::Fixed(130.0))
                    .style(text_input_style(palette)),
                primary_button("保存", Message::SavePort, palette),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([9.0, 2.0])),
    );
    if let Some(error) = ui.port_error.as_ref() {
        rows = rows.push(text(error.clone()).size(11.5).color(color(palette.red)));
    } else if !port_valid {
        rows = rows.push(
            text("请输入 1024 到 65535 之间的整数。")
                .size(11.5)
                .color(color(palette.red)),
        );
    }
    rows = rows.push(divider_row(palette));
    rows = rows.push(
        row![
            setting_label_row("局域网共享", palette),
            space::horizontal(),
            toggle_switch(settings.lan, Message::LanToggled(!settings.lan), palette),
        ]
        .align_y(Alignment::Center)
        .padding(Padding::from([9.0, 2.0])),
    );
    rows = rows.push(divider_row(palette));
    rows = rows.push(
        row![
            column![
                text("配置目录").size(12.5).color(color(palette.fg)),
                text(ui.snapshot.config_dir.clone())
                    .size(11.5)
                    .color(color(palette.muted)),
            ]
            .spacing(2)
            .width(Length::Fill),
            badge("已隔离", palette.green, palette.green_soft, palette),
        ]
        .align_y(Alignment::Center)
        .padding(Padding::from([9.0, 2.0])),
    );
    card_section(rows, palette)
}

fn settings_about<'a>(ui: &'a DesktopUiState, palette: SemanticPalette) -> Element<'a, Message> {
    let settings = &ui.snapshot.settings;
    let memory = ui
        .snapshot
        .memory
        .as_ref()
        .map(|sample| format!("{:.1} MiB", sample.rss_mib()))
        .unwrap_or_else(|| "—".to_string());
    column![
        card_section(
            column![
                row![
                    container(text("●").size(18.0).color(color(palette.accent)))
                        .padding(7)
                        .style(pill_style(palette, palette.accent_soft, palette.accent)),
                    column![
                        text("MagpieRS")
                            .size(18.0)
                            .font(Font {
                                weight: iced::font::Weight::Semibold,
                                ..Font::DEFAULT
                            })
                            .color(color(palette.fg)),
                        text(format!("版本 {}", env!("CARGO_PKG_VERSION")))
                            .size(12.0)
                            .color(color(palette.muted)),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    badge("原生", palette.accent, palette.accent_soft, palette),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                divider_row(palette),
                row![
                    metric_card("渲染", "iced 0.14", "tiny-skia · 纯 CPU", palette),
                    metric_card("内存", memory, "最近一次采样", palette),
                    metric_card("字体", "0 字节", "仅使用系统字体", palette),
                ]
                .spacing(10),
            ]
            .spacing(10),
            palette,
        ),
        space::vertical().height(10.0),
        card_section(
            column![
                row![
                    column![
                        text("配置目录").size(12.5).color(color(palette.fg)),
                        text(short_path(&ui.snapshot.config_dir))
                            .size(11.5)
                            .font(Font::MONOSPACE)
                            .color(color(palette.muted)),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    badge(
                        if ui.snapshot.config_dir.is_empty() {
                            "未设置"
                        } else {
                            "已隔离"
                        },
                        palette.green,
                        palette.green_soft,
                        palette,
                    ),
                ],
                divider_row(palette),
                row![
                    text("网关端口")
                        .size(12.5)
                        .color(color(palette.fg))
                        .width(Length::Fill),
                    text(settings.port.to_string())
                        .size(11.5)
                        .color(color(palette.muted)),
                ],
                divider_row(palette),
                row![
                    text("网关")
                        .size(12.5)
                        .color(color(palette.fg))
                        .width(Length::Fill),
                    text(if ui.snapshot.gateway.running {
                        ui.snapshot
                            .gateway
                            .addr
                            .clone()
                            .unwrap_or_else(|| "运行中".to_string())
                    } else {
                        "已停止".to_string()
                    })
                    .size(11.5)
                    .color(color(palette.muted)),
                ],
                divider_row(palette),
                row![
                    text("系统字体")
                        .size(12.5)
                        .color(color(palette.fg))
                        .width(Length::Fill),
                    text("SF Pro Text · PingFang SC · SF Mono / Menlo")
                        .size(11.5)
                        .color(color(palette.muted)),
                ],
            ]
            .spacing(8),
            palette,
        ),
    ]
    .width(Length::Fill)
    .into()
}

fn settings_info<'a>(
    title: &'a str,
    rows: &[(&'a str, &str)],
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let mut list = column![].spacing(0);
    list = list.push(
        container(text(title).size(13.5).color(color(palette.fg)))
            .padding(Padding::from([6.0, 2.0])),
    );
    for (label, value) in rows {
        list = list.push(divider_row(palette));
        list = list.push(
            row![
                text((*label).to_string())
                    .size(12.5)
                    .color(color(palette.fg))
                    .width(Length::Fill),
                text(value.to_string())
                    .size(11.5)
                    .color(color(palette.muted)),
            ]
            .align_y(Alignment::Center)
            .padding(Padding::from([9.0, 2.0])),
        );
    }
    card_section(list, palette)
}
