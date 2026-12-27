//! Phase 8 modal / sheet / drawer bodies rendered through the shared
//! [`crate::widgets::modal_overlay`] container. Every upstream dialog class
//! (`#modal`, `#addSheet`, `#pop`) is represented by one [`ModalKind`].

use iced::widget::{button, column, container, row, scrollable, space, svg, text, text_input};
use iced::{Alignment, Background, Border, Element, Font, Length, Padding};

use super::*;
use crate::widgets::{ModalSpec, modal_overlay, segmented_control, toggle_switch};

/// Which dialog is currently open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModalKind {
    /// `+ 添加供应商` sheet.
    AddProvider,
    /// Provider detail / edit panel.
    ProviderDetail(String),
    /// `⌘K` command palette.
    CommandPalette,
    /// Official plugin detail dialog.
    PluginDetail(String),
    /// `+ 新建组` routing-group dialog.
    NewGroup,
    /// Routing-group marketplace.
    GroupMarket,
    /// `详情 ›` agent dialog.
    AgentDetail(String),
    /// Masking principle demo.
    MaskingDemo,
    /// Custom accent hex picker.
    AccentCustom,
    /// MCP discover marketplace.
    McpDiscover,
    /// API key manager.
    ApiKeys,
    /// Artifact share-link import.
    ImportArtifact,
    /// Session detail.
    SessionDetail(String),
    /// Library backup dialog.
    Backup,
    /// Multi-protocol gateway connect sheet.
    GatewayConnect,
    /// Settings feature / sidebar visibility manager.
    SettingsFeatures,
    /// Agent manager (enable/hide).
    AgentsManage,
    /// Saved agent plans.
    AgentPlans,
    /// Routing-group import.
    GroupImport,
    /// Routing-group smart builder.
    GroupSmart,
    /// Excluded-provider picker.
    GroupExclude,
    /// Plugin uninstall confirmation.
    PluginUninstall(String),
    /// Artifact share server settings.
    ShareServer,
    /// Artifact document preview.
    ArtifactPreview(String),
    /// Session recycle bin.
    RecycleBin,
    /// Masking rule editor / tester.
    MaskingRules,
    /// Usage custom range picker.
    UsageCustom,
    /// Skydive advanced settings.
    SkydiveAdvanced,
    /// Tray quick panel preview.
    QuickPanel,
    /// MCP router / calls detail.
    McpDetail,
    /// Library instruction / memory / skill editor.
    LibraryEdit(String),
    /// Recent gateway call detail.
    RecentCall,
}

/// Open dialog state (search query, one draft value, selected index).
#[derive(Clone, Debug)]
pub struct ModalState {
    /// Active dialog kind.
    pub kind: ModalKind,
    /// Search query / filter text.
    pub query: String,
    /// Primary input draft (API key, name, hex, URL...).
    pub draft: String,
    /// Selected index (partner, protocol, template...).
    pub selected: usize,
}

impl ModalState {
    /// Create a clean state for `kind`.
    pub fn new(kind: ModalKind) -> Self {
        let draft = match &kind {
            ModalKind::AccentCustom => "#4f46e5".to_string(),
            ModalKind::NewGroup => "我的路由组".to_string(),
            _ => String::new(),
        };
        Self {
            kind,
            query: String::new(),
            draft,
            selected: 0,
        }
    }
}

fn color(hex: &str) -> iced::Color {
    super::color(hex)
}

fn close_button<'a>(palette: SemanticPalette) -> Element<'a, Message> {
    button(
        text("×")
            .size(18.0)
            .line_height(1.0)
            .color(color(palette.muted)),
    )
    .padding(Padding::from([2.0, 7.0]))
    .on_press(Message::CloseModal)
    .style(move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: if hovered {
                Some(Background::Color(color(palette.pill)))
            } else {
                None
            },
            text_color: color(palette.muted),
            border: Border {
                radius: 7.0.into(),
                ..Border::default()
            },
            ..button::Style::default()
        }
    })
    .into()
}

fn modal_input<'a>(
    placeholder: &'a str,
    value: &'a str,
    message: fn(String) -> Message,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    text_input(placeholder, value)
        .on_input(message)
        .padding(Padding::from([7.0, 10.0]))
        .size(12.0)
        .width(Length::Fill)
        .style(text_input_style(palette))
        .into()
}

fn modal_badge<'a>(
    label: impl Into<String>,
    fg: &'static str,
    bg: &'static str,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let _ = palette;
    container(text(label.into()).size(10.5).color(color(fg)))
        .padding(Padding::from([2.0, 7.0]))
        .style(pill_style(palette, bg, fg))
        .into()
}

fn field_row<'a>(
    label: &'a str,
    control: Element<'a, Message>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    column![text(label).size(11.5).color(color(palette.muted)), control,]
        .spacing(4)
        .width(Length::Fill)
        .into()
}

fn info_row<'a>(
    label: &'a str,
    value: impl Into<String>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    row![
        text(label)
            .size(11.5)
            .color(color(palette.muted))
            .width(Length::Fixed(112.0)),
        text(value.into()).size(12.0).color(color(palette.fg)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .padding(Padding::from([5.0, 0.0]))
    .into()
}

fn footer<'a>(
    primary_label: Option<&'a str>,
    primary_message: Option<Message>,
    secondary_label: Option<&'a str>,
    secondary_message: Option<Message>,
    danger_label: Option<&'a str>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let mut bar = row![].spacing(8).align_y(Alignment::Center);
    if let Some(label) = danger_label {
        bar = bar.push(
            button(text(label).size(12.0).color(color(palette.red)))
                .padding(Padding::from([5.0, 10.0]))
                .on_press(Message::ModalDangerAction)
                .style(move |_, status| {
                    let hovered =
                        matches!(status, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: if hovered {
                            Some(Background::Color(color(palette.red_soft)))
                        } else {
                            None
                        },
                        text_color: color(palette.red),
                        border: Border {
                            radius: 7.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                }),
        );
    }
    bar = bar.push(space::horizontal());
    if let Some(label) = secondary_label {
        bar = bar.push(secondary_button(label, secondary_message, false, palette));
    }
    if let Some(label) = primary_label {
        bar = bar.push(primary_button(
            label,
            primary_message.unwrap_or(Message::ModalPrimaryAction),
            palette,
        ));
    }
    bar.into()
}

fn shell<'a>(
    title: impl Into<String>,
    subtitle: Option<String>,
    body: Element<'a, Message>,
    footer_bar: Option<Element<'a, Message>>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let title = title.into();
    let mut heading = column![
        text(title)
            .size(14.0)
            .font(Font {
                weight: iced::font::Weight::Semibold,
                ..Font::DEFAULT
            })
            .color(color(palette.fg))
    ]
    .spacing(2);
    if let Some(subtitle) = subtitle {
        heading = heading.push(text(subtitle).size(11.5).color(color(palette.muted)));
    }
    let header = row![heading.width(Length::Fill), close_button(palette)]
        .spacing(8)
        .align_y(Alignment::Center);
    let mut content = column![
        container(header)
            .padding(Padding::from([12.0, 18.0]))
            .style(move |_| container::Style {
                border: Border {
                    color: color(palette.line_2),
                    width: 0.0,
                    radius: 0.0.into(),
                },
                ..container::Style::default()
            }),
        container(body).padding(Padding::from([14.0, 18.0])),
    ]
    .spacing(0)
    .width(Length::Fill);
    if let Some(footer_bar) = footer_bar {
        content = content.push(
            container(footer_bar)
                .padding(Padding::from([10.0, 18.0]))
                .style(move |_| container::Style {
                    background: Some(Background::Color(color(palette.card))),
                    border: Border {
                        color: color(palette.line_2),
                        width: 0.0,
                        radius: 0.0.into(),
                    },
                    ..container::Style::default()
                }),
        );
    }
    content.into()
}

fn divider<'a>(palette: SemanticPalette) -> Element<'a, Message> {
    container(space::vertical().height(1.0))
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(color(palette.line_2))),
            ..container::Style::default()
        })
        .into()
}

fn list_row<'a>(
    leading: Element<'a, Message>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    trailing: Element<'a, Message>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    row![
        leading,
        column![
            text(title.into()).size(12.5).color(color(palette.fg)),
            text(subtitle.into()).size(11.0).color(color(palette.muted)),
        ]
        .spacing(2)
        .width(Length::Fill),
        trailing,
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .padding(Padding::from([7.0, 0.0]))
    .into()
}

fn dot<'a>(label: impl Into<String>, palette: SemanticPalette) -> Element<'a, Message> {
    let label = label.into();
    container(
        text(
            label
                .chars()
                .next()
                .unwrap_or('M')
                .to_uppercase()
                .to_string(),
        )
        .size(11.0)
        .color(color(palette.accent)),
    )
    .width(Length::Fixed(28.0))
    .height(Length::Fixed(28.0))
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .style(pill_style(palette, palette.accent_soft, palette.accent))
    .into()
}

fn add_provider_modal<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let query = ui
        .modal
        .as_ref()
        .map(|modal| modal.query.as_str())
        .unwrap_or("");
    let draft = ui
        .modal
        .as_ref()
        .map(|modal| modal.draft.as_str())
        .unwrap_or("");
    let selected = ui.modal.as_ref().map(|modal| modal.selected).unwrap_or(0);
    let partners = ui.catalogs.filtered_partners(query);
    let selected_index = if partners.is_empty() {
        0
    } else {
        selected.min(partners.len() - 1)
    };
    let provider_count = ui.snapshot.providers.len();
    let official_count = partners
        .iter()
        .filter(|preset| preset.origin == "official")
        .count();
    let builtin_count = partners.len().saturating_sub(official_count);
    let origin_summary = if official_count > 0 {
        format!("官方 {official_count} + 预置 {builtin_count}")
    } else {
        format!("预置 {builtin_count}")
    };

    let mut grid = column![].spacing(6).width(Length::Fill);
    for (chunk_index, chunk) in partners.chunks(5).enumerate() {
        let mut grid_row = row![].spacing(6).width(Length::Fill);
        for (column_index, preset) in chunk.iter().enumerate() {
            let index = chunk_index * 5 + column_index;
            let active = index == selected_index;
            let note = if preset.notes.is_empty() {
                preset.id.clone()
            } else {
                preset.notes.clone()
            };
            let note_short: String = note.chars().take(18).collect();
            let tile = button(
                row![
                    dot(preset.name.clone(), palette),
                    column![
                        text(preset.name.clone())
                            .size(11.5)
                            .color(color(palette.fg)),
                        text(note_short).size(9.5).color(color(palette.muted)),
                    ]
                    .spacing(1)
                    .width(Length::Fill),
                ]
                .spacing(5)
                .align_y(Alignment::Center)
                .width(Length::Fill),
            )
            .padding(Padding::from([5.0, 6.0]))
            .width(Length::FillPortion(1))
            .on_press(Message::ModalSelect(index))
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: Some(Background::Color(color(if active {
                        palette.accent_soft
                    } else if hovered {
                        palette.pill
                    } else {
                        palette.card
                    }))),
                    text_color: color(palette.fg),
                    border: Border {
                        color: color(if active { palette.accent } else { palette.line }),
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..button::Style::default()
                }
            });
            grid_row = grid_row.push(tile);
        }
        for _ in chunk.len()..5 {
            grid_row = grid_row.push(space::horizontal().width(Length::FillPortion(1)));
        }
        grid = grid.push(grid_row);
    }
    if partners.is_empty() {
        grid = grid.push(
            container(
                text("未找到匹配的供应商，可使用 + 自定义供应商")
                    .size(11.5)
                    .color(color(palette.muted)),
            )
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .padding(Padding::from([24.0, 12.0])),
        );
    }

    let mut back_row = row![text("‹ 返回已添加").size(11.5).color(color(palette.fg))]
        .spacing(6)
        .align_y(Alignment::Center);
    if provider_count > 0 {
        back_row = back_row.push(modal_badge(
            provider_count.to_string(),
            palette.muted,
            palette.pill,
            palette,
        ));
    }
    let back = button(back_row)
        .padding(Padding::from([4.0, 8.0]))
        .on_press(Message::CloseModal)
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: if hovered {
                    Some(Background::Color(color(palette.pill)))
                } else {
                    None
                },
                text_color: color(palette.fg),
                border: Border {
                    radius: 7.0.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            }
        });

    let header = row![
        back,
        space::horizontal(),
        modal_badge(origin_summary, palette.muted, palette.pill, palette),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let search = modal_input(
        "查找供应商，或粘贴地址和密钥…",
        query,
        Message::ModalQueryChanged,
        palette,
    );
    let actions = row![
        secondary_button(
            "+ 自定义供应商",
            Some(Message::ModalSecondaryAction),
            false,
            palette,
        ),
        secondary_button("导入…", Some(Message::ModalSecondaryAction), false, palette),
        space::horizontal(),
        text(format!("{} 个匹配", partners.len()))
            .size(10.5)
            .color(color(palette.faint)),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    let section = row![
        text("订阅")
            .size(12.5)
            .font(Font {
                weight: iced::font::Weight::Semibold,
                ..Font::DEFAULT
            })
            .color(color(palette.fg)),
        text("登录即可，无需密钥")
            .size(10.5)
            .color(color(palette.muted)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let protocol_labels = vec![
        "OpenAI 兼容".to_string(),
        "Responses".to_string(),
        "Anthropic".to_string(),
        "Gemini".to_string(),
    ];
    let selected_preset = partners.get(selected_index).copied();
    let (selected_name, base_url, models) = match selected_preset {
        Some(preset) => {
            let base = if preset.chat.is_empty() {
                preset.anthropic.clone()
            } else {
                preset.chat.clone()
            };
            (
                preset.name.clone(),
                base,
                ui.catalogs.models.models_for(&preset.name),
            )
        }
        None => (
            "自定义供应商".to_string(),
            "https://…".to_string(),
            Vec::new(),
        ),
    };
    let mut model_row = row![].spacing(5).align_y(Alignment::Center);
    for model in models.iter().take(4) {
        model_row = model_row.push(modal_badge(
            model.clone(),
            palette.fg_2,
            palette.pill,
            palette,
        ));
    }
    if models.is_empty() {
        model_row = model_row.push(
            text("models.dev 暂无匹配模型")
                .size(10.5)
                .color(color(palette.faint)),
        );
    }
    let detail = column![
        row![
            text("已选择").size(11.0).color(color(palette.muted)),
            text(selected_name)
                .size(12.5)
                .font(Font {
                    weight: iced::font::Weight::Semibold,
                    ..Font::DEFAULT
                })
                .color(color(palette.fg)),
            space::horizontal(),
            modal_badge(
                "models.dev 模型补全",
                palette.accent,
                palette.accent_soft,
                palette,
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        row![
            column![field_row(
                "接口地址",
                container(
                    text(base_url)
                        .size(11.5)
                        .font(Font::MONOSPACE)
                        .color(color(palette.fg)),
                )
                .width(Length::Fill)
                .padding(Padding::from([6.0, 9.0]))
                .style(pill_style(palette, palette.card_2, palette.line))
                .into(),
                palette,
            )]
            .width(Length::FillPortion(1)),
            column![field_row(
                "API 密钥（只保存到本机配置，绝不上传）",
                modal_input("sk-…", draft, Message::ModalDraftChanged, palette),
                palette,
            )]
            .width(Length::FillPortion(1)),
        ]
        .spacing(10),
        row![
            column![
                text("协议").size(10.5).color(color(palette.muted)),
                segmented_control(
                    &protocol_labels,
                    Some(selected_index % 4),
                    Message::ModalSelect,
                    palette,
                ),
            ]
            .spacing(3)
            .width(Length::FillPortion(1)),
            column![field_row(
                "models.dev 自动补全模型",
                model_row.into(),
                palette,
            )]
            .width(Length::FillPortion(1)),
        ]
        .spacing(10)
        .align_y(Alignment::Start),
    ]
    .spacing(8);

    let body = column![
        header,
        search,
        actions,
        section,
        scrollable(grid).height(Length::Fixed(142.0)),
        divider(palette),
        detail,
    ]
    .spacing(8);
    let bar = footer(
        Some("保存"),
        Some(Message::ModalPrimaryAction),
        Some("测试连接"),
        Some(Message::ModalSecondaryAction),
        None,
        palette,
    );
    shell(
        "添加供应商",
        Some("官方 partners + 预置供应商 + models.dev 模型补全".to_string()),
        body.into(),
        Some(bar),
        palette,
    )
}

fn provider_detail_modal<'a>(
    ui: &'a DesktopUiState,
    id: &str,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let provider = ui.snapshot.providers.iter().find(|row| row.id == id);
    let (name, host, key, models, protocols) = match provider {
        Some(row) => (
            row.name.clone(),
            row.host.clone(),
            if row.key_masked.is_empty() {
                "未设置".to_string()
            } else {
                row.key_masked.clone()
            },
            row.models.clone(),
            row.protocols.join(" / "),
        ),
        None => (
            id.to_string(),
            String::new(),
            "未设置".to_string(),
            Vec::new(),
            String::new(),
        ),
    };
    let synced = ui.catalogs.models.models_for(&name);
    let mut model_list = column![].spacing(0);
    let source_models = if models.is_empty() {
        synced.clone()
    } else {
        models.clone()
    };
    for (index, model) in source_models.iter().take(7).enumerate() {
        if index > 0 {
            model_list = model_list.push(divider(palette));
        }
        model_list = model_list.push(
            row![
                text(model.clone())
                    .size(12.0)
                    .font(Font::MONOSPACE)
                    .color(color(palette.fg)),
                space::horizontal(),
                toggle_switch(true, Message::ModalSecondaryAction, palette),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .padding(Padding::from([5.0, 0.0])),
        );
    }
    if source_models.is_empty() {
        model_list = model_list.push(
            text("暂无模型，可从 models.dev 同步")
                .size(11.5)
                .color(color(palette.muted)),
        );
    }
    let body = column![
        info_row(
            "主机",
            if host.is_empty() {
                "—".to_string()
            } else {
                host
            },
            palette
        ),
        info_row(
            "协议",
            if protocols.is_empty() {
                "Chat".to_string()
            } else {
                protocols
            },
            palette
        ),
        info_row("API 密钥", key, palette),
        divider(palette),
        row![
            text(format!("模型（{}）", source_models.len()))
                .size(12.5)
                .color(color(palette.fg)),
            space::horizontal(),
            modal_badge(
                if synced.is_empty() {
                    "models.dev 无记录"
                } else {
                    "models.dev 已同步"
                },
                palette.muted,
                palette.pill,
                palette,
            ),
        ]
        .align_y(Alignment::Center),
        scrollable(model_list).height(Length::Fixed(200.0)),
        divider(palette),
        row![
            secondary_button(
                "从 models.dev 同步模型",
                Some(Message::ModalSecondaryAction),
                false,
                palette
            ),
            secondary_button(
                "测试连接",
                Some(Message::ModalSecondaryAction),
                false,
                palette
            ),
            space::horizontal(),
            modal_badge("高级字段", palette.fg_2, palette.pill, palette),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(6);
    let bar = footer(
        Some("保存"),
        Some(Message::ModalPrimaryAction),
        Some("取消"),
        Some(Message::CloseModal),
        Some("删除供应商"),
        palette,
    );
    shell(
        name,
        Some("供应商详情与编辑 · 打码密钥替换 / 模型开关 / 测试 / 删除".to_string()),
        body.into(),
        Some(bar),
        palette,
    )
}

fn command_palette_modal<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let query = ui
        .modal
        .as_ref()
        .map(|modal| modal.query.trim().to_lowercase())
        .unwrap_or_default();
    let mut entries: Vec<(String, String, Message)> = Vec::new();
    for view in View::ALL {
        let label = tr(ui.lang(), view_key(view)).to_string();
        if query.is_empty() || label.to_lowercase().contains(&query) {
            entries.push(("页面".to_string(), label, Message::Navigate(view)));
        }
    }
    for tab in SettingsTab::ALL {
        let label = tr(ui.lang(), tab.key()).to_string();
        if query.is_empty() || label.to_lowercase().contains(&query) {
            entries.push(("设置".to_string(), label, Message::OpenSettings(tab)));
        }
    }
    for provider in ui.snapshot.providers.iter().take(6) {
        if query.is_empty()
            || provider.name.to_lowercase().contains(&query)
            || provider
                .models
                .iter()
                .any(|model| model.to_lowercase().contains(&query))
        {
            entries.push((
                "供应商".to_string(),
                provider.name.clone(),
                Message::Navigate(View::Providers),
            ));
        }
    }
    for plugin in ui
        .catalogs
        .filtered_plugins(&query, 0, 0)
        .into_iter()
        .take(4)
    {
        entries.push((
            "插件".to_string(),
            plugin.name.clone(),
            Message::OpenModal(ModalKind::PluginDetail(plugin.name.clone())),
        ));
    }
    let mut list = column![].spacing(0);
    for (index, (kind, label, action)) in entries.iter().take(10).enumerate() {
        if index > 0 {
            list = list.push(divider(palette));
        }
        list = list.push(
            button(
                row![
                    modal_badge(kind.clone(), palette.muted, palette.pill, palette),
                    text(label.clone()).size(12.5).color(color(palette.fg)),
                    space::horizontal(),
                    text("↵").size(11.0).color(color(palette.faint)),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .width(Length::Fill),
            )
            .padding(Padding::from([7.0, 4.0]))
            .on_press(Message::PaletteAction(Box::new(action.clone())))
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: if hovered {
                        Some(Background::Color(color(palette.pill)))
                    } else {
                        None
                    },
                    text_color: color(palette.fg),
                    border: Border {
                        radius: 7.0.into(),
                        ..Border::default()
                    },
                    ..button::Style::default()
                }
            }),
        );
    }
    if entries.is_empty() {
        list = list.push(
            text("没有匹配的页面、设置项、供应商或插件")
                .size(11.5)
                .color(color(palette.muted)),
        );
    }
    let body = column![
        modal_input(
            "搜索页面、设置项、供应商、模型、插件…",
            ui.modal
                .as_ref()
                .map(|modal| modal.query.as_str())
                .unwrap_or(""),
            Message::ModalQueryChanged,
            palette,
        ),
        scrollable(list).height(Length::Fixed(280.0)),
        row![
            modal_badge("⌘K", palette.fg_2, palette.pill, palette),
            text("打开 / 关闭命令面板 · 回车跳转")
                .size(10.5)
                .color(color(palette.faint)),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    ]
    .spacing(10);
    shell(
        "全局搜索与跳转",
        Some("⌘K · 搜索所有页面 / 设置项 / 供应商 / 模型 / 插件".to_string()),
        body.into(),
        None,
        palette,
    )
}

fn plugin_detail_modal<'a>(
    ui: &'a DesktopUiState,
    name: &str,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let plugin = ui
        .catalogs
        .plugins
        .iter()
        .find(|plugin| plugin.name == name || plugin.package == name);
    let (title, owner, description, version, license, stars, tags, needs_warning) = match plugin {
        Some(plugin) => (
            plugin.name.clone(),
            plugin.owner.clone(),
            plugin.description.clone(),
            plugin.version.clone(),
            plugin.license.clone(),
            plugin.stars,
            plugin.tags(),
            plugin.needs_trust_warning(),
        ),
        None => (
            name.to_string(),
            String::new(),
            "该插件尚未出现在当前官方目录中。".to_string(),
            String::new(),
            String::new(),
            0,
            Vec::new(),
            true,
        ),
    };
    let installed = ui
        .snapshot
        .plugins
        .iter()
        .any(|item| item.name == name || item.name == title);
    let mut tag_row = row![].spacing(5).align_y(Alignment::Center);
    for tag in tags.iter().take(4) {
        tag_row = tag_row.push(modal_badge(
            tag.clone(),
            palette.fg_2,
            palette.pill,
            palette,
        ));
    }
    let icon: Element<'a, Message> = if let Some(handle) = plugin.and_then(|item| item.icon.clone())
    {
        container(svg::Svg::new(handle).width(28.0).height(28.0))
            .width(Length::Fixed(42.0))
            .height(Length::Fixed(42.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(pill_style(palette, palette.pill, palette.fg))
            .into()
    } else {
        container(
            text(
                title
                    .chars()
                    .next()
                    .unwrap_or('P')
                    .to_uppercase()
                    .to_string(),
            )
            .size(15.0)
            .color(color(palette.accent)),
        )
        .width(Length::Fixed(42.0))
        .height(Length::Fixed(42.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(pill_style(palette, palette.accent_soft, palette.accent))
        .into()
    };
    let extras = ui.catalogs.plugin_extras.get(name);
    let readme = match extras {
        Some(ext) if ext.loading && ext.readme.is_empty() => {
            "正在读取官方 README 与 npm 元数据…".to_string()
        }
        Some(ext) if !ext.readme.is_empty() => ext.readme.clone(),
        Some(ext) if ext.error.is_some() => format!(
            "{description}\n\n官方 README 暂不可用：{}",
            ext.error.as_deref().unwrap_or("")
        ),
        _ => format!("{description}\n\n官方 README 暂不可用；安装前请核对仓库与许可证。"),
    };
    let mut extra_row = row![].spacing(6).align_y(Alignment::Center);
    if !license.is_empty() {
        extra_row = extra_row.push(modal_badge(
            format!("许可证 {license}"),
            palette.fg_2,
            palette.pill,
            palette,
        ));
    }
    if stars > 0 {
        extra_row = extra_row.push(modal_badge(
            format!("热度 ★ {}", crate::catalogs::compact_count(stars)),
            palette.fg_2,
            palette.pill,
            palette,
        ));
    }
    if let Some(downloads) = extras.and_then(|ext| ext.downloads) {
        extra_row = extra_row.push(modal_badge(
            format!("周下载 {}", crate::catalogs::compact_count(downloads)),
            palette.fg_2,
            palette.pill,
            palette,
        ));
    }
    if let Some(npm_version) = extras.and_then(|ext| ext.npm_version.clone()) {
        extra_row = extra_row.push(modal_badge(
            format!("npm {npm_version}"),
            palette.fg_2,
            palette.pill,
            palette,
        ));
    } else if !version.is_empty() {
        extra_row = extra_row.push(modal_badge(
            format!("版本 {version}"),
            palette.fg_2,
            palette.pill,
            palette,
        ));
    }
    if let Some(ext) = extras {
        if ext.advisories > 0 {
            extra_row = extra_row.push(modal_badge(
                format!("安全公告 {}", ext.advisories),
                palette.red,
                palette.red_soft,
                palette,
            ));
        } else if !ext.loading {
            extra_row = extra_row.push(modal_badge(
                "npm 安全公告：0",
                palette.green,
                palette.green_soft,
                palette,
            ));
        }
    }
    let body = column![
        row![
            icon,
            column![
                text(title.clone())
                    .size(15.0)
                    .font(Font {
                        weight: iced::font::Weight::Semibold,
                        ..Font::DEFAULT
                    })
                    .color(color(palette.fg)),
                text(if owner.is_empty() {
                    "官方插件市场".to_string()
                } else {
                    format!("作者 {owner}")
                })
                .size(11.5)
                .color(color(palette.muted)),
                tag_row,
            ]
            .spacing(3)
            .width(Length::Fill),
            if installed {
                modal_badge("已安装", palette.green, palette.green_soft, palette)
            } else {
                modal_badge("未安装", palette.muted, palette.pill, palette)
            },
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        divider(palette),
        row![
            modal_badge("说明文档", palette.fg_2, palette.pill, palette),
            modal_badge(
                if needs_warning {
                    "安全提示：请核对来源"
                } else {
                    "安全审计：已声明许可证"
                },
                if needs_warning {
                    palette.amber
                } else {
                    palette.green
                },
                if needs_warning {
                    palette.amber_soft
                } else {
                    palette.green_soft
                },
                palette
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        extra_row,
        scrollable(
            container(
                text(readme)
                    .size(12.0)
                    .line_height(1.45)
                    .color(color(palette.fg_2))
            )
            .padding(Padding::from([4.0, 0.0]))
        )
        .height(Length::Fixed(280.0)),
        divider(palette),
        row![
            modal_badge("配置项", palette.fg_2, palette.pill, palette),
            text("超时、日志级别、启用范围（安装后可在插件设置中修改）")
                .size(11.0)
                .color(color(palette.muted)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(10);
    let bar = footer(
        Some(if installed { "更新" } else { "安装" }),
        Some(Message::ModalPrimaryAction),
        Some("卸载"),
        Some(Message::ModalDangerAction),
        None,
        palette,
    );
    shell(
        title,
        Some("官方插件详情 · 说明文档 / 版本 / 下载量 / 仓库 / 安全审计 / 安装".to_string()),
        body.into(),
        Some(bar),
        palette,
    )
}

fn new_group_modal<'a>(ui: &'a DesktopUiState, palette: SemanticPalette) -> Element<'a, Message> {
    let name = ui
        .modal
        .as_ref()
        .map(|modal| modal.draft.as_str())
        .unwrap_or("");
    let strategy_labels = vec!["顺序".to_string(), "权重".to_string(), "轮询".to_string()];
    let mut members = column![].spacing(0);
    let mut index = 0;
    for provider in ui
        .snapshot
        .providers
        .iter()
        .filter(|provider| provider.active)
        .take(4)
    {
        for model in provider.models.iter().take(2) {
            if index > 0 {
                members = members.push(divider(palette));
            }
            members = members.push(
                row![
                    text(format!("{}/{}", provider.id, model))
                        .size(12.0)
                        .font(Font::MONOSPACE)
                        .color(color(palette.fg)),
                    space::horizontal(),
                    toggle_switch(index == 0, Message::ModalSecondaryAction, palette),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .padding(Padding::from([5.0, 0.0])),
            );
            index += 1;
        }
    }
    if index == 0 {
        members = members.push(
            text("暂无可用模型，请先添加供应商")
                .size(11.5)
                .color(color(palette.muted)),
        );
    }
    let body = column![
        field_row(
            "组名称",
            modal_input(
                "例如：编程主力 / 低成本备用",
                name,
                Message::ModalDraftChanged,
                palette
            ),
            palette
        ),
        field_row(
            "路由策略",
            segmented_control(&strategy_labels, Some(0), Message::ModalSelect, palette),
            palette
        ),
        text("成员模型（多选）")
            .size(11.5)
            .color(color(palette.muted)),
        scrollable(members).height(Length::Fixed(180.0)),
        row![
            modal_badge("权重 / 顺序", palette.fg_2, palette.pill, palette),
            text("保存后可在高级设置中调整每个成员的权重与故障转移顺序")
                .size(10.5)
                .color(color(palette.faint)),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    ]
    .spacing(8);
    let bar = footer(
        Some("创建路由组"),
        Some(Message::ModalPrimaryAction),
        Some("取消"),
        Some(Message::CloseModal),
        None,
        palette,
    );
    shell(
        "新建路由组",
        Some("名称 / 成员模型多选 / 路由策略 / 权重与顺序".to_string()),
        body.into(),
        Some(bar),
        palette,
    )
}

fn group_market_modal<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let query = ui
        .modal
        .as_ref()
        .map(|modal| modal.query.as_str())
        .unwrap_or("");
    let templates = [
        (
            "编程双通道",
            "Claude + GPT 自动互补，适合日常编码",
            vec!["anthropic/claude-sonnet", "openai/gpt-4o"],
        ),
        (
            "低成本备用",
            "主模型失败时自动切到经济模型",
            vec!["deepseek/deepseek-chat", "openai/gpt-4o-mini"],
        ),
        (
            "推理优先",
            "长上下文与推理任务优先路由",
            vec!["openai/o3", "deepseek/deepseek-reasoner"],
        ),
        (
            "本地模型",
            "Ollama / LM Studio 本机优先",
            vec!["ollama/qwen2.5", "lmstudio/local"],
        ),
    ];
    let mut list = column![].spacing(0);
    for (index, (title, subtitle, members)) in templates.iter().enumerate() {
        if !query.is_empty() && !title.to_lowercase().contains(&query.to_lowercase()) {
            continue;
        }
        if index > 0 {
            list = list.push(divider(palette));
        }
        let mut badges = row![].spacing(5).align_y(Alignment::Center);
        for member in members.iter() {
            badges = badges.push(modal_badge(*member, palette.fg_2, palette.pill, palette));
        }
        list = list.push(
            row![
                dot(*title, palette),
                column![
                    text(*title).size(12.5).color(color(palette.fg)),
                    text(*subtitle).size(11.0).color(color(palette.muted)),
                    badges,
                ]
                .spacing(2)
                .width(Length::Fill),
                secondary_button("添加", Some(Message::ModalPrimaryAction), false, palette),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .padding(Padding::from([7.0, 0.0])),
        );
    }
    let body = column![
        modal_input(
            "搜索路由组模板…",
            query,
            Message::ModalQueryChanged,
            palette
        ),
        scrollable(list).height(Length::Fixed(300.0)),
    ]
    .spacing(8);
    shell(
        "路由组市场",
        Some("内置常用路由组模板".to_string()),
        body.into(),
        None,
        palette,
    )
}

fn agent_detail_modal<'a>(
    ui: &'a DesktopUiState,
    label: &str,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let agent = ui.snapshot.agents.iter().find(|row| row.label == label);
    let (state, path, matches, env_set) = match agent {
        Some(row) => (
            row.state.clone(),
            row.config_path.clone(),
            row.matches_gateway,
            row.env_set,
        ),
        None => ("not-configured".to_string(), "—".to_string(), false, false),
    };
    let state_label = match state.as_str() {
        "configured" => "已配置",
        "not-configured" | "" => "未配置",
        "missing" => "未找到",
        "invalid" => "无效",
        other => other,
    };
    let body = column![
        info_row("配置路径", path, palette),
        info_row("状态", state_label, palette),
        info_row(
            "网关匹配",
            if matches { "已接通" } else { "未接通" }.to_string(),
            palette
        ),
        info_row(
            "环境变量",
            if env_set { "已设置" } else { "未设置" }.to_string(),
            palette
        ),
        divider(palette),
        text("模型映射").size(12.5).color(color(palette.fg)),
        container(
            text("尚未配置模型映射")
                .size(11.5)
                .color(color(palette.muted)),
        )
        .padding(Padding::from([8.0, 0.0])),
        divider(palette),
        row![
            secondary_button(
                "备份配置",
                Some(Message::ModalSecondaryAction),
                false,
                palette
            ),
            secondary_button(
                "还原备份",
                Some(Message::ModalSecondaryAction),
                false,
                palette
            ),
            space::horizontal(),
            primary_button(
                if matches { "断开" } else { "接通" },
                Message::ModalPrimaryAction,
                palette
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(4);
    shell(
        label.to_string(),
        Some("Agent 详情 · 配置路径 / 状态 / 模型映射 / 备份还原 / 接通断开".to_string()),
        body.into(),
        None,
        palette,
    )
}

fn masking_demo_modal<'a>(palette: SemanticPalette) -> Element<'a, Message> {
    let steps = [
        (
            "1",
            "原文",
            "API_KEY=sk-live-••••4f2a  ·  邮箱 alice@example.com",
        ),
        (
            "2",
            "本地脱敏",
            "API_KEY=[REDACTED:API_KEY_1]  ·  邮箱 [REDACTED:EMAIL_1]",
        ),
        ("3", "发送上游", "上游只看到占位符，原文从未离开这台电脑"),
        ("4", "流式还原", "响应返回时在本地还原，界面显示原始内容"),
    ];
    let mut timeline = column![].spacing(0);
    for (index, (number, title, body)) in steps.iter().enumerate() {
        if index > 0 {
            timeline = timeline.push(divider(palette));
        }
        timeline = timeline.push(
            row![
                container(
                    text((*number).to_string())
                        .size(11.5)
                        .color(color(palette.accent))
                )
                .width(Length::Fixed(24.0))
                .height(Length::Fixed(24.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(pill_style(palette, palette.accent_soft, palette.accent)),
                column![
                    text(*title).size(12.5).color(color(palette.fg)),
                    text(*body).size(11.0).color(color(palette.muted)),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .padding(Padding::from([7.0, 0.0])),
        );
    }
    let body = column![
        row![
            modal_badge("0:27", palette.accent, palette.accent_soft, palette),
            text("分步演示：脱敏 → 发送 → 还原")
                .size(12.0)
                .color(color(palette.fg)),
            space::horizontal(),
            modal_badge("实时", palette.green, palette.green_soft, palette),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        timeline,
        divider(palette),
        row![
            primary_button("播放演示", Message::ModalSecondaryAction, palette),
            secondary_button(
                "设置 › 隐私与安全",
                Some(Message::OpenSettings(SettingsTab::Privacy)),
                false,
                palette
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(8);
    shell(
        "脱敏原理演示",
        Some("原文只在本地出现，上游只收到占位符".to_string()),
        body.into(),
        None,
        palette,
    )
}

fn accent_custom_modal<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let draft = ui
        .modal
        .as_ref()
        .map(|modal| modal.draft.as_str())
        .unwrap_or("#4f46e5");
    let preview = palette.with_accent(draft);
    let mut swatches = row![].spacing(8).align_y(Alignment::Center);
    for swatch in crate::widgets::ACCENT_SWATCHES.iter().take(7) {
        swatches = swatches.push(
            container(space::vertical().height(22.0))
                .width(Length::Fixed(22.0))
                .style(pill_style(preview, swatch, swatch)),
        );
    }
    let body = column![
        field_row(
            "十六进制颜色（3 或 6 位）",
            modal_input("#4f46e5", draft, Message::ModalDraftChanged, palette),
            palette
        ),
        text("官方预设").size(11.5).color(color(palette.muted)),
        swatches,
        divider(palette),
        container(
            column![
                text("预览").size(11.5).color(color(palette.muted)),
                text("强调色会应用到主按钮、选中态与链接")
                    .size(12.5)
                    .color(color(palette.fg)),
                row![
                    primary_button("主按钮", Message::ModalSecondaryAction, palette),
                    modal_badge("选中态", preview.accent, preview.accent_soft, preview),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(8),
        )
        .padding(Padding::from([12.0, 12.0]))
        .width(Length::Fill)
        .style(pill_style(palette, palette.card_2, palette.line)),
    ]
    .spacing(8);
    let bar = footer(
        Some("应用"),
        Some(Message::ModalPrimaryAction),
        Some("取消"),
        Some(Message::CloseModal),
        None,
        palette,
    );
    shell(
        "自定义强调色",
        Some("输入 3 / 6 位十六进制颜色，或选择官方 7 个预设".to_string()),
        body.into(),
        Some(bar),
        palette,
    )
}

fn mcp_discover_modal<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let query = ui
        .modal
        .as_ref()
        .map(|modal| modal.query.trim().to_lowercase())
        .unwrap_or_default();
    let market = &ui.catalogs.library;
    let mut entries: Vec<(&str, &crate::catalogs::MarketEntry)> = Vec::new();
    for entry in market.servers.iter() {
        entries.push(("MCP 服务器", entry));
    }
    for entry in market.skills.iter() {
        entries.push(("技能", entry));
    }
    for entry in market.claude.iter() {
        entries.push(("Claude", entry));
    }
    for entry in market.pi.iter() {
        entries.push(("Pi", entry));
    }
    let filtered: Vec<(&str, &crate::catalogs::MarketEntry)> = entries
        .into_iter()
        .filter(|(_, entry)| {
            query.is_empty()
                || entry.title.to_lowercase().contains(&query)
                || entry.description.to_lowercase().contains(&query)
                || entry.author.to_lowercase().contains(&query)
        })
        .take(12)
        .collect();
    let mut list = column![].spacing(0);
    for (index, (source, entry)) in filtered.iter().enumerate() {
        if index > 0 {
            list = list.push(divider(palette));
        }
        list = list.push(list_row(
            dot(entry.title.clone(), palette),
            entry.title.clone(),
            format!(
                "{} · {} · {}",
                source,
                if entry.author.is_empty() {
                    "官方目录"
                } else {
                    &entry.author
                },
                if entry.downloads > 0 {
                    format!("{} 次安装", crate::catalogs::compact_count(entry.downloads))
                } else {
                    entry.description.chars().take(42).collect::<String>()
                }
            ),
            secondary_button("添加", Some(Message::ModalPrimaryAction), false, palette),
            palette,
        ));
    }
    if filtered.is_empty() {
        list = list.push(
            text("没有匹配的官方市场条目")
                .size(11.5)
                .color(color(palette.muted)),
        );
    }
    let body = column![
        row![
            modal_badge(
                format!("MCP {}", market.servers.len()),
                palette.fg_2,
                palette.pill,
                palette
            ),
            modal_badge(
                format!("技能 {}", market.skills.len()),
                palette.fg_2,
                palette.pill,
                palette
            ),
            modal_badge(
                format!("Claude {}", market.claude.len()),
                palette.fg_2,
                palette.pill,
                palette
            ),
            modal_badge(
                format!("Pi {}", market.pi.len()),
                palette.fg_2,
                palette.pill,
                palette
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        modal_input(
            "搜索 MCP 服务器 / 技能 / 插件…",
            ui.modal
                .as_ref()
                .map(|modal| modal.query.as_str())
                .unwrap_or(""),
            Message::ModalQueryChanged,
            palette
        ),
        scrollable(list).height(Length::Fixed(340.0)),
    ]
    .spacing(8);
    shell(
        "MCP 发现",
        Some(
            "内嵌官方 market_servers / market_skills / market_claude / market_pi 目录".to_string(),
        ),
        body.into(),
        None,
        palette,
    )
}

fn api_keys_modal<'a>(ui: &'a DesktopUiState, palette: SemanticPalette) -> Element<'a, Message> {
    let keys = magpie_core::load_caller_keys(&ui.config_dir.join(magpie_core::CALLER_KEYS_FILE))
        .unwrap_or_default();
    let mut list = column![].spacing(0);
    if keys.is_empty() {
        list = list.push(
            container(
                column![
                    text("尚未创建调用方密钥")
                        .size(12.5)
                        .color(color(palette.fg)),
                    text("调用方密钥保存在本机 caller-keys.json，新建后会在这里显示。")
                        .size(11.5)
                        .color(color(palette.muted)),
                ]
                .spacing(4)
                .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .padding(Padding::from([36.0, 16.0])),
        );
    } else {
        for (index, key) in keys.iter().enumerate() {
            if index > 0 {
                list = list.push(divider(palette));
            }
            let title = if key.name.is_empty() {
                key.id.clone()
            } else {
                key.name.clone()
            };
            let mut note = if key.lan {
                "局域网可用".to_string()
            } else {
                "仅本机".to_string()
            };
            if key.is_admin() {
                note.push_str(" · 管理员");
            }
            note.push_str(&format!(" · 密钥 {}", key.masked_secret()));
            let enabled = !key.is_disabled();
            list = list.push(list_row(
                dot(title.clone(), palette),
                title,
                note,
                row![
                    modal_badge(
                        if enabled { "已启用" } else { "已停用" },
                        if enabled {
                            palette.green
                        } else {
                            palette.muted
                        },
                        palette.pill,
                        palette
                    ),
                    secondary_button("复制", Some(Message::ModalSecondaryAction), false, palette),
                    secondary_button("吊销", Some(Message::ModalDangerAction), false, palette),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .into(),
                palette,
            ));
        }
    }
    let body = column![
        row![
            text("调用方密钥只保存在本机 caller-keys.json，界面只显示打码值。")
                .size(11.5)
                .color(color(palette.muted)),
            space::horizontal(),
            primary_button("新建密钥", Message::ModalPrimaryAction, palette),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        scrollable(list).height(Length::Fixed(280.0)),
    ]
    .spacing(10);
    shell(
        "API 密钥",
        Some("新建 / 复制 / 吊销 caller-key".to_string()),
        body.into(),
        None,
        palette,
    )
}

fn import_artifact_modal<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let draft = ui
        .modal
        .as_ref()
        .map(|modal| modal.draft.as_str())
        .unwrap_or("");
    let body = column![
        field_row(
            "分享链接",
            modal_input("https://…/share/…", draft, Message::ModalDraftChanged, palette),
            palette,
        ),
        container(
            column![
                text("导入说明").size(12.0).color(color(palette.fg)),
                text("只接受 https 链接；导入前会校验大小、HTML 安全与路径穿越，导入后保存到当前配置的 Artifacts 集合。")
                    .size(11.5)
                    .color(color(palette.muted)),
            ]
            .spacing(4),
        )
        .padding(Padding::from([10.0, 12.0]))
        .width(Length::Fill)
        .style(pill_style(palette, palette.card_2, palette.line)),
        row![
            modal_badge("HTML 预览", palette.fg_2, palette.pill, palette),
            modal_badge("版本保留", palette.fg_2, palette.pill, palette),
            modal_badge("仅本机", palette.green, palette.green_soft, palette),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    ]
    .spacing(10);
    let bar = footer(
        Some("导入"),
        Some(Message::ModalPrimaryAction),
        Some("取消"),
        Some(Message::CloseModal),
        None,
        palette,
    );
    shell(
        "导入分享链接",
        Some("把别人分享的 Artifact 导入到本机".to_string()),
        body.into(),
        Some(bar),
        palette,
    )
}

fn session_detail_modal<'a>(
    ui: &'a DesktopUiState,
    id: &str,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let session = ui.snapshot.sessions.iter().find(|row| row.id == id);
    let (agent, path, preview, size, lines) = match session {
        Some(row) => (
            row.agent.clone(),
            row.path.clone(),
            row.preview.clone(),
            row.size_bytes,
            row.lines,
        ),
        None => (
            "—".to_string(),
            id.to_string(),
            "会话内容".to_string(),
            0,
            0,
        ),
    };
    let body =
        column![
            info_row("Agent", agent, palette),
            info_row("路径", path, palette),
            info_row(
                "大小 / 行数",
                format!("{} 字节 · {} 行", size, lines),
                palette
            ),
            divider(palette),
            text("消息流").size(12.5).color(color(palette.fg)),
            container(
                column![
                text(format!("用户：{preview}")).size(12.0).color(color(palette.fg)),
                text("助手：已读取上下文并给出回复（预览）。完整消息流来自会话文件，只在本机读取。")
                    .size(11.5)
                    .color(color(palette.muted)),
            ]
                .spacing(8),
            )
            .padding(Padding::from([10.0, 12.0]))
            .width(Length::Fill)
            .style(pill_style(palette, palette.card_2, palette.line)),
            row![
                modal_badge("模型：默认路由", palette.fg_2, palette.pill, palette),
                modal_badge("Token：—", palette.fg_2, palette.pill, palette),
                space::horizontal(),
                secondary_button("导出", Some(Message::ModalSecondaryAction), false, palette),
                secondary_button("删除", Some(Message::ModalDangerAction), false, palette),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(6);
    shell(
        "会话详情",
        Some("消息流 / 模型 / Token / 路径 / 导出 / 删除".to_string()),
        body.into(),
        None,
        palette,
    )
}

fn backup_modal<'a>(ui: &'a DesktopUiState, palette: SemanticPalette) -> Element<'a, Message> {
    let body = column![
        info_row("配置目录", ui.config_dir.display().to_string(), palette),
        info_row(
            "备份范围",
            "指令、记忆、MCP、技能、设置与供应商（密钥打码）",
            palette
        ),
        info_row("最近备份", "尚未创建备份", palette),
        divider(palette),
        row![
            primary_button("立即备份", Message::ModalPrimaryAction, palette),
            secondary_button(
                "从备份恢复",
                Some(Message::ModalSecondaryAction),
                false,
                palette
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(4);
    shell(
        "资源库备份",
        Some("备份与恢复资源库与配置".to_string()),
        body.into(),
        None,
        palette,
    )
}

/// Compose a multi-line curl request with the URL first, then every header
/// and finally the JSON payload. Every caller keeps request flags in a
/// deterministic order so line rendering never reorders the code snippet.
fn build_curl_command(url: &str, headers: &[(&str, &str)], body: Option<&str>) -> String {
    let url_arg = if url.contains('?') {
        format!("'{url}'")
    } else {
        url.to_string()
    };
    let mut lines = vec![format!("curl {url_arg}")];
    for (name, value) in headers {
        lines.push(format!("  -H '{name}: {value}'"));
    }
    if let Some(body) = body {
        lines.push(format!("  -d '{body}'"));
    }
    let count = lines.len();
    lines
        .into_iter()
        .enumerate()
        .map(|(index, line)| {
            if index + 1 < count {
                format!("{line} \\")
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn gateway_connect_modal<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let selected = ui.modal.as_ref().map(|modal| modal.selected).unwrap_or(0);
    let labels = vec![
        "OpenAI".to_string(),
        "Anthropic".to_string(),
        "Gemini".to_string(),
        "Responses".to_string(),
        "curl".to_string(),
        "Python".to_string(),
        "JS".to_string(),
    ];
    let base = ui
        .snapshot
        .gateway
        .addr
        .clone()
        .map(|addr| format!("http://{addr}"))
        .unwrap_or_else(|| "http://127.0.0.1:13425".to_string());
    let code = match selected % 7 {
        0 => build_curl_command(
            &format!("{base}/v1/chat/completions"),
            &[
                ("Authorization", "Bearer magpie"),
                ("Content-Type", "application/json"),
            ],
            Some(r#"{"model":"gpt-4o","messages":[{"role":"user","content":"Hello"}]}"#),
        ),
        1 => build_curl_command(
            &format!("{base}/v1/messages"),
            &[
                ("x-api-key", "magpie"),
                ("anthropic-version", "2023-06-01"),
                ("Content-Type", "application/json"),
            ],
            Some(
                r#"{"model":"claude-sonnet-4-5","max_tokens":512,"messages":[{"role":"user","content":"Hello"}]}"#,
            ),
        ),
        2 => build_curl_command(
            &format!("{base}/v1beta/models/gemini-2.5-pro:generateContent?key=magpie"),
            &[("Content-Type", "application/json")],
            Some(r#"{"contents":[{"parts":[{"text":"Hello"}]}]}"#),
        ),
        3 => build_curl_command(
            &format!("{base}/v1/responses"),
            &[("Authorization", "Bearer magpie")],
            Some(r#"{"model":"gpt-4o","input":"Hello"}"#),
        ),
        4 => build_curl_command(
            &format!("{base}/v1/models"),
            &[("Authorization", "Bearer magpie")],
            None,
        ),
        5 => format!(
            "from openai import OpenAI\nclient = OpenAI(base_url=\"{base}/v1\", api_key=\"magpie\")\nprint(client.chat.completions.create(\n  model=\"gpt-4o\",\n  messages=[{{\"role\":\"user\",\"content\":\"Hello\"}}],\n))"
        ),
        _ => format!(
            "const res = await fetch(\"{base}/v1/chat/completions\", {{\n  method: \"POST\",\n  headers: {{\n    Authorization: \"Bearer magpie\",\n    \"Content-Type\": \"application/json\",\n  }},\n  body: JSON.stringify({{\n    model: \"gpt-4o\",\n    messages: [{{ role: \"user\", content: \"Hello\" }}],\n  }}),\n}});"
        ),
    };
    let mut code_view = column![].spacing(2);
    for line in code.lines() {
        code_view = code_view.push(
            container(
                text(line.to_string())
                    .size(11.0)
                    .font(Font::MONOSPACE)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(color(palette.fg)),
            )
            .height(Length::Fixed(18.0))
            .width(Length::Fill)
            .align_y(Alignment::Center),
        );
    }
    let body = column![
        segmented_control(&labels, Some(selected % 7), Message::ModalSelect, palette),
        container(code_view)
            .padding(Padding::from([12.0, 12.0]))
            .width(Length::Fill)
            .style(pill_style(palette, palette.card_2, palette.line)),
        row![
            modal_badge("API 密钥：magpie", palette.fg_2, palette.pill, palette),
            modal_badge("5 种协议共用一个地址", palette.fg_2, palette.pill, palette),
            space::horizontal(),
            secondary_button("复制", Some(Message::ModalSecondaryAction), false, palette),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        text("聊天页面：打开网关内置聊天页，可直接选择模型并开始对话。")
            .size(11.0)
            .color(color(palette.muted)),
    ]
    .spacing(10);
    shell(
        "接入网关",
        Some("OpenAI / Anthropic / Gemini / Responses / curl / Python / JS".to_string()),
        body.into(),
        None,
        palette,
    )
}

fn settings_features_modal<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let features = [
        ("网关", "OpenAI / Anthropic / Gemini 多协议网关"),
        ("资源库", "指令、记忆、MCP 与技能"),
        ("脱敏", "本地脱敏后发送上游"),
        ("用量", "请求、Token 与费用统计"),
        ("路由", "路由组与故障转移"),
        ("会话", "本机会话浏览"),
        ("Skydive", "屏幕观看与辅助点击"),
    ];
    let mut list = column![].spacing(0);
    for (index, (name, desc)) in features.iter().enumerate() {
        if index > 0 {
            list = list.push(divider(palette));
        }
        list = list.push(
            row![
                column![
                    text(*name).size(12.5).color(color(palette.fg)),
                    text(*desc).size(11.0).color(color(palette.muted)),
                ]
                .spacing(2)
                .width(Length::Fill),
                toggle_switch(*name != "Skydive", Message::ModalSecondaryAction, palette),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .padding(Padding::from([6.0, 12.0])),
        );
    }
    let _ = ui;
    let body = column![
        text("侧边栏页面").size(12.5).color(color(palette.fg)),
        text("选择显示在侧边栏的页面；隐藏后仍可通过 ⌘K 跳转。")
            .size(11.0)
            .color(color(palette.muted)),
        scrollable(list).height(Length::Fixed(300.0)),
    ]
    .spacing(8);
    let bar = footer(
        Some("完成"),
        Some(Message::CloseModal),
        None,
        None,
        None,
        palette,
    );
    shell(
        "显示哪些功能",
        Some("侧边栏页面管理".to_string()),
        body.into(),
        Some(bar),
        palette,
    )
}

fn configured_share_site(config_dir: &std::path::Path) -> Option<String> {
    let raw = std::fs::read_to_string(config_dir.join("share_site.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let url = value
        .get("url")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .trim()
        .trim_end_matches('/')
        .to_string();
    if url.is_empty() { None } else { Some(url) }
}

fn share_server_modal<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let configured = configured_share_site(&ui.config_dir);
    let (status, upload) = match &configured {
        Some(url) => ("已配置", url.clone()),
        None => ("未配置", "未配置".to_string()),
    };
    generic_list_modal(
        "分享服务器",
        "配置 Artifact 分享服务器",
        vec![
            ("状态", status.to_string()),
            ("上传地址", upload),
            ("配置文件", "share_site.json".to_string()),
            ("访问控制", "仅本机生成分享链接".to_string()),
        ],
        palette,
    )
}

fn generic_list_modal<'a>(
    title: &'a str,
    subtitle: &'a str,
    rows: Vec<(&'a str, String)>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let mut list = column![].spacing(0);
    for (index, (label, value)) in rows.into_iter().enumerate() {
        if index > 0 {
            list = list.push(divider(palette));
        }
        list = list.push(info_row(label, value, palette));
    }
    shell(
        title,
        Some(subtitle.to_string()),
        list.into(),
        Some(footer(
            Some("完成"),
            Some(Message::CloseModal),
            None,
            None,
            None,
            palette,
        )),
        palette,
    )
}

/// Render the active dialog over the page.
pub fn modal_overlay_view<'a>(
    ui: &'a DesktopUiState,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let Some(modal) = ui.modal.as_ref() else {
        return space::vertical().height(0.0).into();
    };
    let roomy = matches!(
        modal.kind,
        ModalKind::AddProvider
            | ModalKind::ProviderDetail(_)
            | ModalKind::PluginDetail(_)
            | ModalKind::GroupMarket
            | ModalKind::AgentDetail(_)
            | ModalKind::McpDiscover
            | ModalKind::ApiKeys
            | ModalKind::SessionDetail(_)
            | ModalKind::GatewayConnect
    );
    let spec = if roomy {
        ModalSpec::roomy()
    } else {
        ModalSpec::standard()
    };
    let body: Element<'a, Message> = match &modal.kind {
        ModalKind::AddProvider => add_provider_modal(ui, palette),
        ModalKind::ProviderDetail(id) => provider_detail_modal(ui, id, palette),
        ModalKind::CommandPalette => command_palette_modal(ui, palette),
        ModalKind::PluginDetail(name) => plugin_detail_modal(ui, name, palette),
        ModalKind::NewGroup => new_group_modal(ui, palette),
        ModalKind::GroupMarket => group_market_modal(ui, palette),
        ModalKind::AgentDetail(label) => agent_detail_modal(ui, label, palette),
        ModalKind::MaskingDemo => masking_demo_modal(palette),
        ModalKind::AccentCustom => accent_custom_modal(ui, palette),
        ModalKind::McpDiscover => mcp_discover_modal(ui, palette),
        ModalKind::ApiKeys => api_keys_modal(ui, palette),
        ModalKind::ImportArtifact => import_artifact_modal(ui, palette),
        ModalKind::SessionDetail(id) => session_detail_modal(ui, id, palette),
        ModalKind::Backup => backup_modal(ui, palette),
        ModalKind::GatewayConnect => gateway_connect_modal(ui, palette),
        ModalKind::SettingsFeatures => settings_features_modal(ui, palette),
        ModalKind::PluginUninstall(name) => generic_list_modal(
            "卸载插件",
            "卸载前请确认网关已停止；此操作会移除插件包与本地配置。",
            vec![
                ("插件", name.clone()),
                ("影响", "已加载的网关钩子会立即失效".to_string()),
            ],
            palette,
        ),
        ModalKind::ShareServer => share_server_modal(ui, palette),
        ModalKind::ArtifactPreview(path) => generic_list_modal(
            "预览 Artifact",
            "文档预览",
            vec![
                ("文档", path.clone()),
                ("渲染", "HTML 沙箱预览（仅本机）".to_string()),
                ("版本", "v1".to_string()),
            ],
            palette,
        ),
        ModalKind::RecycleBin => generic_list_modal(
            "回收站",
            "已删除会话保留 30 天",
            vec![
                ("已删除会话", "0 个".to_string()),
                ("自动清理", "30 天后彻底删除".to_string()),
            ],
            palette,
        ),
        ModalKind::MaskingRules => generic_list_modal(
            "脱敏规则",
            "添加 / 测试脱敏规则",
            vec![
                ("内置规则", "API 密钥、令牌、邮箱、手机号".to_string()),
                ("自定义规则", "尚未添加".to_string()),
                ("测试结果", "等待输入测试文本".to_string()),
            ],
            palette,
        ),
        ModalKind::UsageCustom => generic_list_modal(
            "自定义时间范围",
            "选择用量统计的时间范围",
            vec![
                ("开始日期", "2026-12-01".to_string()),
                ("结束日期", "2026-12-27".to_string()),
                ("粒度", "按天".to_string()),
            ],
            palette,
        ),
        ModalKind::SkydiveAdvanced => generic_list_modal(
            "Skydive 高级设置",
            "观看与点击权限",
            vec![
                ("屏幕录制", "已关闭".to_string()),
                ("辅助功能", "已关闭".to_string()),
                ("帧率上限", "2 帧/秒".to_string()),
            ],
            palette,
        ),
        ModalKind::QuickPanel => generic_list_modal(
            "托盘快捷面板",
            "菜单栏快捷面板",
            vec![
                ("额度", "5 小时 / 每周剩余".to_string()),
                ("路由", "当前默认路由".to_string()),
                ("用量", "今日请求与 Token".to_string()),
            ],
            palette,
        ),
        ModalKind::McpDetail => generic_list_modal(
            "MCP 路由与调用",
            "资源库 MCP 路由 / 调用详情",
            vec![
                (
                    "MCP 路由",
                    "在一个地址上提供资源库里的全部服务器".to_string(),
                ),
                ("MCP 调用", "最近 7 天调用 0 次".to_string()),
                (
                    "已配置服务器",
                    format!("{} 个", ui.snapshot.mcp_servers.len()),
                ),
            ],
            palette,
        ),
        ModalKind::LibraryEdit(tab) => generic_list_modal(
            "新建 / 编辑",
            "资源库条目",
            vec![
                ("类型", tab.clone()),
                ("名称", "未命名".to_string()),
                ("内容", "在本地编辑器中填写".to_string()),
            ],
            palette,
        ),
        ModalKind::RecentCall => generic_list_modal(
            "最近调用详情",
            "已脱敏的请求记录",
            vec![
                ("状态", "尚无调用记录".to_string()),
                ("请求", "—".to_string()),
                ("Token / 费用", "—".to_string()),
            ],
            palette,
        ),
        ModalKind::AgentsManage => generic_list_modal(
            "管理 Agent",
            "启用 / 隐藏 Agent 列表",
            vec![
                ("已发现", format!("{} 个", ui.snapshot.agents.len())),
                ("已隐藏", "0 个".to_string()),
                ("排序", "按最近使用".to_string()),
            ],
            palette,
        ),
        ModalKind::AgentPlans => generic_list_modal(
            "配置方案",
            "保存 / 切换 / 删除配置方案",
            vec![
                ("当前方案", "默认".to_string()),
                ("已保存方案", "0 个".to_string()),
            ],
            palette,
        ),
        ModalKind::GroupImport => generic_list_modal(
            "导入路由组",
            "从 JSON 或剪贴板导入路由组配置",
            vec![
                ("格式", "magpie 路由组 JSON".to_string()),
                ("校验", "等待粘贴内容".to_string()),
            ],
            palette,
        ),
        ModalKind::GroupSmart => generic_list_modal(
            "智能创建路由组",
            "根据模型与价格自动生成路由组",
            vec![
                ("目标", "质量优先".to_string()),
                (
                    "可用模型",
                    format!(
                        "{} 个",
                        ui.snapshot
                            .providers
                            .iter()
                            .map(|p| p.models.len())
                            .sum::<usize>()
                    ),
                ),
                ("策略", "主备 + 自动故障转移".to_string()),
            ],
            palette,
        ),
        ModalKind::GroupExclude => generic_list_modal(
            "排除供应商",
            "多选要从路由组中排除的供应商",
            vec![
                ("可选供应商", format!("{} 个", ui.snapshot.providers.len())),
                ("已排除", "0 个".to_string()),
            ],
            palette,
        ),
    };
    modal_overlay(&spec, || body, palette)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curl_helper_keeps_url_headers_payload_order() {
        let code = build_curl_command(
            "http://127.0.0.1:13425/v1/chat/completions",
            &[
                ("Authorization", "Bearer magpie"),
                ("Content-Type", "application/json"),
            ],
            Some(r#"{"model":"gpt-4o","messages":[{"role":"user","content":"Hello"}]}"#),
        );
        let lines: Vec<&str> = code.lines().collect();
        assert_eq!(lines.len(), 4, "{code}");
        assert!(lines[0].starts_with("curl http://127.0.0.1:13425/v1/chat/completions"));
        assert!(
            lines[1]
                .trim_start()
                .starts_with("-H 'Authorization: Bearer magpie'")
        );
        assert!(
            lines[2]
                .trim_start()
                .starts_with("-H 'Content-Type: application/json'")
        );
        assert!(
            lines[3]
                .trim_start()
                .starts_with("-d '{\"model\":\"gpt-4o\"")
        );
        assert!(lines[3].contains("content\":\"Hello\""));
    }
}
