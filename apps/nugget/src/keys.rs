//! AI providers settings: one card per key, grouped by the providers that share
//! it (OpenAI text and images, for example).

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::{Select, SelectState};
use nugget_ai::{AiConfig, ProviderConfig};
use nugget_platform::SecretStore;

use crate::components::{pill, provider_badge, status_dot};
use crate::settings::PreferredList;
use crate::theme::AppTheme;

struct ProviderRow {
    key_name: String,
    provider_id: String,
    name: String,
    vendor: &'static str,
    tags: Vec<&'static str>,
    input: Entity<InputState>,
    connected: bool,
    editing: bool,
    masked: Option<String>,
}

pub struct KeysPanel {
    rows: Vec<ProviderRow>,
    secrets: Arc<dyn SecretStore>,
    /// Preferred-model selects owned by the app; rendered above the key cards.
    text_model_select: Entity<SelectState<PreferredList>>,
    image_model_select: Entity<SelectState<PreferredList>>,
    voice_model_select: Entity<SelectState<PreferredList>>,
    message: Option<String>,
}

impl KeysPanel {
    pub fn new(
        config: AiConfig,
        secrets: Arc<dyn SecretStore>,
        text_model_select: Entity<SelectState<PreferredList>>,
        image_model_select: Entity<SelectState<PreferredList>>,
        voice_model_select: Entity<SelectState<PreferredList>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut grouped: BTreeMap<String, Vec<(String, ProviderConfig)>> = BTreeMap::new();
        for (id, provider) in &config.providers {
            grouped
                .entry(provider.key_name.clone())
                .or_default()
                .push((id.clone(), provider.clone()));
        }

        let mut rows: Vec<ProviderRow> = grouped
            .into_iter()
            .map(|(key_name, providers)| {
                let primary = providers
                    .iter()
                    .find(|(_, provider)| provider.kind.is_text())
                    .or_else(|| {
                        providers
                            .iter()
                            .find(|(_, provider)| provider.kind.is_voice())
                    })
                    .unwrap_or(&providers[0]);
                let provider_id = primary.0.clone();
                let name = primary.1.name.clone();
                let mut tags = Vec::new();
                for (_, provider) in &providers {
                    let tag = match provider.kind.role() {
                        nugget_ai::ModelRole::Text => "Text",
                        nugget_ai::ModelRole::Image => "Images",
                        nugget_ai::ModelRole::Voice => "Voice",
                    };
                    if !tags.contains(&tag) {
                        tags.push(tag);
                    }
                }
                let secret = secrets.get(&key_name).ok();
                let connected = secret.is_some();
                let masked = secret.as_deref().map(mask_key);
                let vendor = vendor_for(&provider_id);
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .masked(true)
                        .placeholder(format!("Paste the {name} key"))
                });
                ProviderRow {
                    key_name,
                    provider_id,
                    name,
                    vendor,
                    tags,
                    input,
                    connected,
                    editing: false,
                    masked,
                }
            })
            .collect();
        rows.sort_by_key(|row| provider_rank(&row.provider_id));

        Self {
            rows,
            secrets,
            text_model_select,
            image_model_select,
            voice_model_select,
            message: None,
        }
    }

    fn connected_count(&self) -> usize {
        self.rows.iter().filter(|row| row.connected).count()
    }

    fn save(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get_mut(ix) else {
            return;
        };
        let value = row.input.read(cx).text().to_string().trim().to_string();
        if value.is_empty() {
            self.message = Some("Paste a key first.".into());
            cx.notify();
            return;
        }
        match self.secrets.set(&row.key_name, &value) {
            Ok(()) => {
                row.connected = true;
                row.masked = Some(mask_key(&value));
                row.editing = false;
                row.input
                    .update(cx, |input, cx| input.set_value("", window, cx));
                self.message = Some(format!("Saved the {} key.", row.name));
            }
            Err(err) => self.message = Some(format!("Couldn't save: {err}")),
        }
        cx.notify();
    }

    fn remove(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get_mut(ix) else {
            return;
        };
        match self.secrets.delete(&row.key_name) {
            Ok(()) => {
                row.connected = false;
                row.masked = None;
                row.editing = false;
                self.message = Some(format!("Removed the {} key.", row.name));
            }
            Err(err) => self.message = Some(format!("Couldn't remove: {err}")),
        }
        cx.notify();
    }

    fn begin_edit(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get_mut(ix) else {
            return;
        };
        row.editing = true;
        row.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.message = None;
        cx.notify();
    }

    fn cancel_edit(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get_mut(ix) else {
            return;
        };
        row.editing = false;
        self.message = None;
        cx.notify();
    }

    fn row(
        &self,
        ix: usize,
        row: &ProviderRow,
        theme: AppTheme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut tags = div().flex().items_center().gap(px(5.));
        for tag in &row.tags {
            tags = tags.child(pill(
                *tag,
                if *tag == "Images" {
                    theme.elevated_bg
                } else if *tag == "Voice" {
                    theme.success_soft
                } else {
                    theme.accent_soft
                },
                theme.text_muted,
            ));
        }

        let key_line = if row.connected {
            format!("Key {} · saved", row.masked.as_deref().unwrap_or("••••"))
        } else {
            "No key yet".to_string()
        };

        let status_color = if row.connected {
            theme.success
        } else {
            theme.text_muted
        };
        let status = div()
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(px(11.5))
            .text_color(status_color)
            .child(status_dot(status_color))
            .child(if row.connected {
                "Connected"
            } else {
                "Not connected"
            });

        let editing_actions = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(button(
                ("cancel-key", ix),
                "Cancel",
                false,
                theme,
                cx,
                move |this, _, cx| this.cancel_edit(ix, cx),
            ))
            .child(button(
                ("save-key", ix),
                "Save",
                true,
                theme,
                cx,
                move |this, window, cx| this.save(ix, window, cx),
            ));

        let idle_actions = if row.connected {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(button(
                    ("replace-key", ix),
                    "Replace key",
                    false,
                    theme,
                    cx,
                    move |this, window, cx| this.begin_edit(ix, window, cx),
                ))
                .child(button(
                    ("remove-key", ix),
                    "Remove",
                    false,
                    theme,
                    cx,
                    move |this, _, cx| this.remove(ix, cx),
                ))
        } else {
            div().child(button(
                ("add-key", ix),
                "Add API key",
                true,
                theme,
                cx,
                move |this, window, cx| this.begin_edit(ix, window, cx),
            ))
        };

        let mut top = div()
            .flex()
            .items_center()
            .gap(px(14.))
            .p(px(14.))
            .child(provider_badge(&row.provider_id, 44., theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(14.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(row.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(theme.text_muted)
                                    .child(row.vendor),
                            )
                            .child(tags),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.text_muted)
                            .child(key_line),
                    ),
            )
            .child(status);
        if !row.editing {
            top = top.child(idle_actions);
        }

        let mut card = div()
            .flex()
            .flex_col()
            .rounded(px(12.))
            .border_1()
            .border_color(if row.editing {
                theme.accent
            } else {
                theme.border
            })
            .bg(theme.elevated_bg)
            .child(top);

        if row.editing {
            let fields = div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .px(px(14.))
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme.text_muted)
                        .child("API key"),
                )
                .child(
                    Input::new(&row.input)
                        .w_full()
                        .bg(theme.field_bg)
                        .border_1()
                        .border_color(theme.border)
                        .rounded(px(8.))
                        .text_size(px(12.5)),
                );

            let expanded = div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .px(px(14.))
                .pb(px(4.))
                .child(fields);

            card = card.child(expanded).child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(14.))
                    .pb(px(14.))
                    .child({
                        let url = key_url(&row.provider_id);
                        div()
                            .id(("get-key", ix))
                            .text_size(px(12.))
                            .text_color(theme.accent)
                            .underline()
                            .cursor_pointer()
                            .on_click(cx.listener(
                                move |_this: &mut KeysPanel,
                                      _: &ClickEvent,
                                      _window: &mut Window,
                                      cx: &mut Context<KeysPanel>| {
                                    cx.open_url(url)
                                },
                            ))
                            .child(format!("Get a key from {}", row.vendor))
                    })
                    .child(editing_actions),
            );
        }

        card.into_any_element()
    }
}

fn button(
    id: (&'static str, usize),
    label: &'static str,
    primary: bool,
    theme: AppTheme,
    cx: &mut Context<KeysPanel>,
    on_click: impl Fn(&mut KeysPanel, &mut Window, &mut Context<KeysPanel>) + 'static,
) -> AnyElement {
    let mut button = div()
        .id(id)
        .px(px(10.))
        .py(px(5.))
        .rounded(px(7.))
        .text_size(px(12.))
        .cursor_pointer()
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| on_click(this, window, cx)));
    if primary {
        button = button.bg(theme.primary_bg).text_color(theme.primary_text);
    } else {
        button = button
            .border_1()
            .border_color(theme.border)
            .text_color(theme.text)
            .hover(|this| this.bg(theme.hover_bg));
    }
    button.child(label).into_any_element()
}

fn preferred_row(
    label: &'static str,
    description: &'static str,
    select: &Entity<SelectState<PreferredList>>,
    theme: AppTheme,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(div().text_size(px(12.5)).child(label))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(theme.text_muted)
                        .child(description),
                ),
        )
        .child(
            div().w(px(280.)).h(px(32.)).child(
                Select::new(select)
                    .w(px(280.))
                    .placeholder("Choose a model")
                    .search_placeholder("Search models"),
            ),
        )
        .into_any_element()
}

/// Where the author can create an API key for a provider.
fn key_url(provider_id: &str) -> &'static str {
    match provider_id {
        "claude" => "https://console.anthropic.com/settings/keys",
        "openai" | "openai_images" => "https://platform.openai.com/api-keys",
        "deepseek" => "https://platform.deepseek.com/api_keys",
        "gemini" => "https://aistudio.google.com/app/apikey",
        "mistral" => "https://console.mistral.ai/api-keys/",
        "flux" => "https://dashboard.bfl.ai/",
        "elevenlabs" => "https://elevenlabs.io/app/settings/api-keys",
        "gemini_voice" => "https://aistudio.google.com/app/apikey",
        _ => "https://platform.openai.com/api-keys",
    }
}

fn vendor_for(provider_id: &str) -> &'static str {
    match provider_id {
        "claude" => "Anthropic",
        "openai" | "openai_images" => "OpenAI",
        "deepseek" => "DeepSeek",
        "gemini" => "Google",
        "mistral" => "Mistral AI",
        "flux" => "Black Forest Labs",
        "elevenlabs" => "ElevenLabs",
        "gemini_voice" => "Google",
        _ => "",
    }
}

fn provider_rank(provider_id: &str) -> u8 {
    match provider_id {
        "claude" => 0,
        "openai" | "openai_images" => 1,
        "deepseek" => 2,
        "gemini" => 3,
        "mistral" => 4,
        "flux" => 5,
        "gemini_voice" => 6,
        "elevenlabs" => 7,
        _ => 8,
    }
}

fn mask_key(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    if chars.len() <= 8 {
        "••••".into()
    } else {
        format!(
            "{}…{}",
            chars[..5].iter().collect::<String>(),
            chars[chars.len() - 4..].iter().collect::<String>()
        )
    }
}

impl Render for KeysPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.global::<AppTheme>();

        let header = div()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(24.))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .font_family(theme.display_font())
                            .text_size(px(30.))
                            .child("AI Providers"),
                    )
                    .child(
                        div()
                            .max_w(px(620.))
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .text_color(theme.text_muted)
                            .child(
                                "Add a key for each provider you want to use. Keys are saved on this \
                                 Mac, never in your project files, and are only sent to that provider.",
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(999.))
                    .bg(theme.success_soft)
                    .text_size(px(11.5))
                    .text_color(theme.success)
                    .child(status_dot(theme.success))
                    .child(format!(
                        "{} of {} connected",
                        self.connected_count(),
                        self.rows.len()
                    )),
            );

        let preferred = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(12.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.elevated_bg)
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Preferred models"),
            )
            .child(
                div()
                    .max_w(px(620.))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .text_color(theme.text_muted)
                    .child(
                        "Choose the provider and model Nugget should use for each kind of AI \
                         work. The assistant header and each cover can still change the \
                         provider for their own session.",
                    ),
            )
            .child(preferred_row(
                "Text",
                nugget_ai::ModelRole::Text.description(),
                &self.text_model_select,
                theme,
            ))
            .child(preferred_row(
                "Image",
                nugget_ai::ModelRole::Image.description(),
                &self.image_model_select,
                theme,
            ))
            .child(preferred_row(
                "Voice",
                "Read aloud. Voices, narrator and prices are under Read aloud.",
                &self.voice_model_select,
                theme,
            ));

        let mut list = div().flex().flex_col().gap(px(10.));
        if let Some(message) = &self.message {
            list = list.child(
                div()
                    .text_size(px(12.5))
                    .text_color(theme.accent)
                    .child(message.clone()),
            );
        }
        for (index, row) in self.rows.iter().enumerate() {
            list = list.child(self.row(index, row, theme, cx));
        }

        let footer = div()
            .text_size(px(11.5))
            .line_height(px(17.))
            .text_color(theme.text_faint)
            .child(
                "Connect the providers you want to use. You can write without any provider; \
                 the assistant stays hidden until one is connected.",
            );

        div()
            .id("keys-panel")
            .size_full()
            .flex()
            .flex_col()
            .gap(px(18.))
            .p(px(32.))
            .overflow_y_scroll()
            .text_color(theme.text)
            .child(header)
            .child(preferred)
            .child(list)
            .child(footer)
    }
}
