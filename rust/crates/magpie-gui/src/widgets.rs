//! Upstream 1:1 control library shared by every MagpieRS page.
//!
//! Each control mirrors the markup and CSS of `internal/gui/assets`:
//! sliding toggle switch, segmented control track/thumb, eight-dot accent
//! palette, rounded select pills, disclosure rows, and the magnifier search
//! pill. Pages reuse these helpers instead of recreating one-off controls.

use iced::widget::{button, column, container, pick_list, row, space, svg, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Font, Length, Padding, Shadow, Vector};

use crate::design_tokens::SemanticPalette;
use crate::desktop::Message;

fn color(hex: &str) -> Color {
    let hex = hex.trim_start_matches('#');
    if hex.len() != 6 {
        return Color::BLACK;
    }
    let parse = |range: std::ops::Range<usize>| u8::from_str_radix(&hex[range], 16).ok();
    match (parse(0..2), parse(2..4), parse(4..6)) {
        (Some(r), Some(g), Some(b)) => {
            Color::from_rgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
        }
        _ => Color::BLACK,
    }
}

fn alpha(color: Color, alpha: f32) -> Color {
    Color { a: alpha, ..color }
}

/// Upstream's accent presets plus the custom-colour slot: Default's
/// `#4f46e5`, `#2563eb` Blue, `#0d9488` Teal, `#16a34a` Green, `#ea580c`
/// Orange, `#db2777` Pink, `#52525b` Graphite, then `""` for Own/Custom.
pub const ACCENT_SWATCHES: [&str; 8] = [
    "#4f46e5", "#2563eb", "#0d9488", "#16a34a", "#ea580c", "#db2777", "#52525b", "",
];

pub(crate) const SEARCH_ICON: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><circle cx="7" cy="7" r="4.4"/><path d="M10.4 10.4 14 14"/></svg>"##;

/// Symmetric left/right padding that centers a fixed-width child block inside
/// its fixed-width container. Non-fixed lengths fall back to zero padding.
pub fn center_horizontal(container: Length, child: Length) -> Padding {
    match (container, child) {
        (Length::Fixed(outer), Length::Fixed(inner)) => {
            let side = ((outer - inner) / 2.0).max(0.0);
            Padding {
                top: 0.0,
                right: side,
                bottom: 0.0,
                left: side,
            }
        }
        _ => Padding::ZERO,
    }
}

/// Upstream-modeled sliding toggle: pill track with a white knob that
/// travels to the trailing edge when enabled. Clicking emits `on_toggle`.
pub fn toggle_switch<'a, M>(enabled: bool, on_toggle: M, palette: SemanticPalette) -> Element<'a, M>
where
    M: Clone + 'a,
{
    let knob = container(
        space::horizontal()
            .width(Length::Fixed(16.0))
            .height(Length::Fixed(16.0)),
    )
    .width(Length::Fixed(16.0))
    .height(Length::Fixed(16.0))
    .style(move |_| container::Style {
        background: Some(Background::Color(Color::WHITE)),
        border: Border {
            color: alpha(Color::BLACK, 0.12),
            width: 1.0,
            radius: 999.0.into(),
        },
        shadow: Shadow {
            color: alpha(Color::BLACK, 0.18),
            offset: Vector::new(0.0, 1.0),
            blur_radius: 2.0,
        },
        ..container::Style::default()
    });
    let track_fill = if enabled {
        color(palette.mark)
    } else {
        color(palette.line)
    };
    let track_edge = if enabled {
        color(palette.mark)
    } else {
        color(palette.line_2)
    };
    let track = container(knob)
        .width(Length::Fixed(36.0))
        .height(Length::Fixed(20.0))
        .padding(Padding::from([2.0, 2.0]))
        .align_x(if enabled {
            Alignment::End
        } else {
            Alignment::Start
        })
        .align_y(Alignment::Center)
        .style(move |_| container::Style {
            background: Some(Background::Color(track_fill)),
            border: Border {
                color: track_edge,
                width: 1.0,
                radius: 999.0.into(),
            },
            ..container::Style::default()
        });
    button(track)
        .width(Length::Fixed(36.0))
        .height(Length::Fixed(20.0))
        .padding(0)
        .on_press(on_toggle)
        .style(|_, _| button::Style {
            background: None,
            border: Border::default(),
            ..button::Style::default()
        })
        .into()
}

/// Eight-dot accent palette with a selection ring around the active swatch.
pub fn accent_palette(
    colors: &[&str; 8],
    selected: &str,
    on_pick: impl Fn(&str) -> crate::desktop::Message + 'static,
    palette: SemanticPalette,
) -> Element<'static, crate::desktop::Message> {
    let mut row_builder = row![].spacing(8).align_y(Alignment::Center);
    let preset_selected = colors
        .iter()
        .filter(|swatch| !swatch.is_empty())
        .any(|swatch| swatch.eq_ignore_ascii_case(selected));
    for (index, swatch) in colors.iter().copied().enumerate() {
        let is_custom_slot = swatch.is_empty();
        let is_selected = if is_custom_slot {
            !selected.is_empty() && !preset_selected
        } else if index == 0 {
            selected.is_empty() || swatch.eq_ignore_ascii_case(selected)
        } else {
            swatch.eq_ignore_ascii_case(selected)
        };
        let custom_filled = is_custom_slot && is_selected;
        let swatch_color = if custom_filled {
            color(selected)
        } else {
            color(swatch)
        };
        let inner: Element<'static, crate::desktop::Message> = if is_custom_slot && !custom_filled {
            container(
                text("+")
                    .size(12.0)
                    .line_height(1.0)
                    .color(color(palette.muted)),
            )
            .width(Length::Fixed(14.0))
            .height(Length::Fixed(14.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                background: Some(Background::Color(Color::TRANSPARENT)),
                border: Border {
                    color: color(palette.line),
                    width: 1.0,
                    radius: 999.0.into(),
                },
                ..container::Style::default()
            })
            .into()
        } else {
            container(
                space::horizontal()
                    .width(Length::Fixed(14.0))
                    .height(Length::Fixed(14.0)),
            )
            .width(Length::Fixed(14.0))
            .height(Length::Fixed(14.0))
            .style(move |_| container::Style {
                background: Some(Background::Color(swatch_color)),
                border: Border {
                    radius: 999.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            })
            .into()
        };
        let dot = container(inner)
            .width(Length::Fixed(22.0))
            .height(Length::Fixed(22.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                border: Border {
                    color: if is_selected {
                        color(palette.fg)
                    } else {
                        Color::TRANSPARENT
                    },
                    width: if is_selected { 2.0 } else { 0.0 },
                    radius: 999.0.into(),
                },
                ..container::Style::default()
            });
        let message = on_pick(swatch);
        row_builder = row_builder.push(
            button(dot)
                .padding(0)
                .width(Length::Fixed(24.0))
                .height(Length::Fixed(24.0))
                .on_press(message)
                .style(|_, _| button::Style {
                    background: None,
                    border: Border::default(),
                    ..button::Style::default()
                }),
        );
    }
    row_builder.into()
}

/// Rounded select pill that expands its option list when clicked and reports
/// the chosen index through `on_select`.
pub fn dropdown_pill<'a>(
    palette: SemanticPalette,
    options: &[String],
    selected: Option<usize>,
    on_select: impl Fn(usize) -> crate::desktop::Message + 'a,
) -> Element<'a, crate::desktop::Message> {
    let labels: Vec<String> = options.to_vec();
    let selected_label = selected
        .and_then(|index| options.get(index))
        .cloned()
        .or_else(|| options.first().cloned());
    let lookup = labels.clone();
    pick_list(labels, selected_label, move |value: String| {
        let index = lookup
            .iter()
            .position(|option| *option == value)
            .unwrap_or(0);
        on_select(index)
    })
    .width(Length::Shrink)
    .text_size(12.5)
    .padding(Padding::from([5.0, 11.0]))
    .style(move |_, _| pick_list::Style {
        text_color: color(palette.fg),
        placeholder_color: color(palette.muted),
        handle_color: color(palette.muted),
        background: Background::Color(color(palette.card)),
        border: Border {
            color: color(palette.line),
            width: 1.0,
            radius: 999.0.into(),
        },
    })
    .into()
}

/// Disclosure / chevron row used by collapsed provider groups and folded
/// advanced sections. `open` chooses the trailing chevron direction.
pub fn chevron_row<'a>(
    label: impl Into<String>,
    hint: Option<String>,
    message: Option<crate::desktop::Message>,
    open: bool,
    palette: SemanticPalette,
) -> Element<'a, crate::desktop::Message> {
    let label = label.into();
    let mut line = row![
        text(label)
            .size(12.5)
            .line_height(1.2)
            .color(color(palette.fg_2)),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if let Some(hint) = hint {
        line = line.push(text(hint).size(11.5).color(color(palette.muted)));
    }
    line = line.push(
        text(if open { "▾" } else { "›" })
            .size(12.0)
            .color(color(palette.muted)),
    );
    button(line)
        .width(Length::Fill)
        .padding(Padding::from([7.0, 8.0]))
        .on_press_maybe(message)
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: if hovered {
                    Some(Background::Color(color(palette.pill)))
                } else {
                    None
                },
                text_color: color(palette.fg_2),
                border: Border {
                    radius: 7.0.into(),
                    ..Border::default()
                },
                ..button::Style::default()
            }
        })
        .into()
}

/// Pill search input with the leading magnifier SVG from upstream.
pub fn search_input_pill<'a>(
    placeholder: &str,
    value: &str,
    on_input: impl Fn(String) -> crate::desktop::Message + 'a,
    palette: SemanticPalette,
) -> Element<'a, crate::desktop::Message> {
    let icon = svg::Svg::new(svg::Handle::from_memory(SEARCH_ICON))
        .width(14.0)
        .height(14.0)
        .style(move |_, _| svg::Style {
            color: Some(color(palette.muted)),
        });
    let field = text_input(placeholder, value)
        .on_input(on_input)
        .padding(Padding::from([0.0, 0.0]))
        .size(12.5)
        .width(Length::Fill)
        .style(move |_, _| text_input::Style {
            background: Background::Color(Color::TRANSPARENT),
            border: Border::default(),
            icon: color(palette.muted),
            placeholder: color(palette.muted),
            value: color(palette.fg),
            selection: color(palette.accent_soft),
        });
    container(
        row![icon, field]
            .spacing(6)
            .align_y(Alignment::Center)
            .padding(Padding::from([5.0, 10.0])),
    )
    .width(Length::Fixed(212.0))
    .style(move |_| container::Style {
        background: Some(Background::Color(color(palette.card))),
        border: Border {
            color: color(palette.line),
            width: 1.0,
            radius: 999.0.into(),
        },
        ..container::Style::default()
    })
    .into()
}

/// A segmented control track: mutually exclusive labels with a lifted thumb
/// for the active option.
pub fn segmented_control<'a>(
    options: &[String],
    active: Option<usize>,
    on_select: impl Fn(usize) -> crate::desktop::Message + 'a,
    palette: SemanticPalette,
) -> Element<'a, crate::desktop::Message> {
    let mut segments = row![].spacing(2).align_y(Alignment::Center);
    for (index, option) in options.iter().enumerate() {
        let selected = active == Some(index);
        let label = text(option.clone())
            .size(12.0)
            .line_height(1.15)
            .color(color(if selected { palette.fg } else { palette.muted }));
        let segment = button(container(label).padding(Padding::from([4.0, 10.0])))
            .padding(0)
            .on_press(on_select(index))
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: if selected {
                        Some(Background::Color(color(palette.seg_thumb)))
                    } else if hovered {
                        Some(Background::Color(color(palette.pill)))
                    } else {
                        None
                    },
                    text_color: color(if selected { palette.fg } else { palette.muted }),
                    border: Border {
                        color: if selected {
                            color(palette.line)
                        } else {
                            Color::TRANSPARENT
                        },
                        width: if selected { 1.0 } else { 0.0 },
                        radius: 6.0.into(),
                    },
                    shadow: if selected {
                        Shadow {
                            color: alpha(Color::BLACK, 0.08),
                            offset: Vector::new(0.0, 1.0),
                            blur_radius: 1.5,
                        }
                    } else {
                        Shadow::default()
                    },
                    ..button::Style::default()
                }
            });
        segments = segments.push(segment);
    }
    container(segments)
        .padding(2)
        .style(move |_| container::Style {
            background: Some(Background::Color(color(palette.seg_track))),
            border: Border {
                color: color(palette.line_2),
                width: 1.0,
                radius: 8.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

/// A section title + subtitle row used above settings and page blocks.
pub fn setting_row<'a>(
    title: impl Into<String>,
    subtitle: impl Into<String>,
    control: Element<'a, crate::desktop::Message>,
    palette: SemanticPalette,
) -> Element<'a, crate::desktop::Message> {
    let subtitle = subtitle.into();
    let mut who = column![
        text(title.into())
            .size(13.0)
            .line_height(1.2)
            .color(color(palette.fg)),
    ]
    .spacing(2);
    if !subtitle.is_empty() {
        who = who.push(
            text(subtitle)
                .size(11.5)
                .line_height(1.3)
                .color(color(palette.muted)),
        );
    }
    container(
        row![
            container(who).width(Length::Fill),
            container(control).width(Length::Shrink),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(Padding::from([8.0, 2.0]))
    .into()
}

/// Small status dot used for provider health and gateway state.
pub fn status_dot<'a>(color_hex: &'static str, size: f32) -> Element<'a, crate::desktop::Message> {
    container(
        container(
            space::horizontal()
                .width(Length::Fixed(size))
                .height(Length::Fixed(size)),
        )
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_| container::Style {
            background: Some(Background::Color(color(color_hex))),
            border: Border {
                radius: 999.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        }),
    )
    .width(Length::Fixed(size + 2.0))
    .height(Length::Fixed(size + 2.0))
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .into()
}

/// Chapter text helper reused for page section labels.
pub fn section_caption<'a>(
    label: impl Into<String>,
    palette: SemanticPalette,
) -> Element<'a, crate::desktop::Message> {
    text(label.into())
        .size(11.0)
        .line_height(1.4)
        .font(Font {
            weight: iced::font::Weight::Semibold,
            ..Font::DEFAULT
        })
        .color(color(palette.muted))
        .into()
}

/// Geometry and scrim settings of an upstream `#modal .dialog`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModalSpec {
    /// Preferred dialog width in logical pixels.
    pub width: f32,
    /// Maximum dialog width.
    pub max_width: f32,
    /// Corner radius (upstream: 14px).
    pub radius: f32,
    /// Scrim opacity (upstream: rgba(0, 0, 0, .28)).
    pub scrim_alpha: f32,
    /// Extra top padding for the macOS drag strip.
    pub top_padding: f32,
}

impl ModalSpec {
    /// Standard 600px dialog (`#modal .dialog`).
    pub fn standard() -> Self {
        Self {
            width: 600.0,
            max_width: 600.0,
            radius: 14.0,
            scrim_alpha: 0.28,
            top_padding: 50.0,
        }
    }

    /// Roomier provider editor (`min(max(600px, 56vw), 880px)` at 1180px).
    pub fn roomy() -> Self {
        Self {
            width: 660.8,
            max_width: 880.0,
            radius: 14.0,
            scrim_alpha: 0.28,
            top_padding: 50.0,
        }
    }
}

/// Render an upstream-style modal overlay: translucent scrim, 14px rounded
/// card with hairline border and layered drop shadow, centered under the
/// macOS drag strip.
///
/// The returned element fills the window and is meant to be placed over the
/// page with `iced::widget::stack!`.
pub fn modal_overlay<'a>(
    spec: &ModalSpec,
    body: impl FnOnce() -> Element<'a, Message>,
    palette: SemanticPalette,
) -> Element<'a, Message> {
    let radius = spec.radius;
    let card = container(
        container(body())
            .max_width(spec.max_width)
            .width(Length::Fixed(spec.width)),
    )
    .width(Length::Shrink)
    .style(move |_| container::Style {
        background: Some(Background::Color(color(palette.card))),
        border: Border {
            color: color(palette.line),
            width: 1.0,
            radius: radius.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.32),
            offset: Vector::new(0.0, 24.0),
            blur_radius: 60.0,
        },
        ..container::Style::default()
    });
    let ambient = container(card).style(move |_| container::Style {
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.12),
            offset: Vector::new(0.0, 2.0),
            blur_radius: 8.0,
        },
        ..container::Style::default()
    });
    let scrim_alpha = spec.scrim_alpha;
    container(ambient)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .padding(Padding {
            top: spec.top_padding,
            right: 24.0,
            bottom: 28.0,
            left: 24.0,
        })
        .style(move |_| container::Style {
            background: Some(Background::Color(Color::from_rgba(
                0.0,
                0.0,
                0.0,
                scrim_alpha,
            ))),
            ..container::Style::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_swatches_cover_upstream_presets_and_custom_slot() {
        let mut seen = std::collections::BTreeSet::new();
        for swatch in &ACCENT_SWATCHES[..7] {
            assert!(seen.insert(*swatch));
        }
        assert_eq!(seen.len(), 7);
        assert!(ACCENT_SWATCHES[0].eq_ignore_ascii_case("#4f46e5"));
        assert!(ACCENT_SWATCHES[7].is_empty());
    }

    #[test]
    fn color_parser_handles_upstream_hex_values() {
        assert_eq!(super::color("#ffffff"), Color::WHITE);
        assert_eq!(super::color("nope"), Color::BLACK);
    }
}
