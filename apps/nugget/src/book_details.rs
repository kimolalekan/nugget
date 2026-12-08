//! Book details › Publishing: ISBNs, imprint, edition and credits for the
//! copyright page, or draft details for a screenplay's title page.

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Subscription, Window, div, px,
};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use nugget_core::{Publishing, normalize_isbn};

use crate::app::NuggetApp;
use crate::theme::AppTheme;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum DetailsTab {
    #[default]
    Book,
    Publishing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PubField {
    Subtitle,
    IsbnPaperback,
    IsbnHardcover,
    IsbnEbook,
    Publisher,
    Year,
    Edition,
    Rights,
    CoverCredit,
    EditorCredit,
    IllustratorCredit,
    Draft,
    BasedOn,
    Contact,
    Registration,
}

impl PubField {
    const ALL: [PubField; 15] = [
        PubField::Subtitle,
        PubField::IsbnPaperback,
        PubField::IsbnHardcover,
        PubField::IsbnEbook,
        PubField::Publisher,
        PubField::Year,
        PubField::Edition,
        PubField::Rights,
        PubField::CoverCredit,
        PubField::EditorCredit,
        PubField::IllustratorCredit,
        PubField::Draft,
        PubField::BasedOn,
        PubField::Contact,
        PubField::Registration,
    ];

    fn label(self) -> &'static str {
        match self {
            PubField::Subtitle => "SUBTITLE",
            PubField::IsbnPaperback => "PAPERBACK",
            PubField::IsbnHardcover => "HARDCOVER",
            PubField::IsbnEbook => "EBOOK",
            PubField::Publisher => "PUBLISHER OR IMPRINT",
            PubField::Year => "YEAR",
            PubField::Edition => "EDITION",
            PubField::Rights => "RIGHTS LINE",
            PubField::CoverCredit => "COVER DESIGN",
            PubField::EditorCredit => "EDITOR",
            PubField::IllustratorCredit => "ILLUSTRATOR",
            PubField::Draft => "DRAFT",
            PubField::BasedOn => "BASED ON",
            PubField::Contact => "CONTACT",
            PubField::Registration => "REGISTRATION",
        }
    }

    fn placeholder(self) -> &'static str {
        match self {
            PubField::Subtitle => "Optional",
            PubField::IsbnPaperback | PubField::IsbnHardcover | PubField::IsbnEbook => "978-…",
            PubField::Publisher => "Independently published",
            PubField::Year => "This year",
            PubField::Edition => "First edition",
            PubField::Rights => "All rights reserved.",
            PubField::CoverCredit | PubField::EditorCredit | PubField::IllustratorCredit => "Name",
            PubField::Draft => "First draft, 7 Dec 2026",
            PubField::BasedOn => "Based on the novel by…",
            PubField::Contact => "Name · email · phone",
            PubField::Registration => "WGA registration number",
        }
    }
}

/// The Publishing tab's inputs and any problems found on Save.
pub(crate) struct PublishingForm {
    inputs: Vec<(PubField, Entity<InputState>)>,
    pub errors: Vec<(PubField, String)>,
    _subscriptions: Vec<Subscription>,
}

impl PublishingForm {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<NuggetApp>) -> Self {
        let mut inputs = Vec::new();
        let mut subscriptions = Vec::new();
        for field in PubField::ALL {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(field.placeholder()));
            // Enter saves, as on the Book tab.
            subscriptions.push(cx.subscribe(
                &input,
                |app: &mut NuggetApp, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) && app.book_details_open {
                        app.commit_book_details(cx);
                    }
                },
            ));
            inputs.push((field, input));
        }
        Self {
            inputs,
            errors: Vec::new(),
            _subscriptions: subscriptions,
        }
    }

    fn input(&self, field: PubField) -> &Entity<InputState> {
        &self
            .inputs
            .iter()
            .find(|(f, _)| *f == field)
            .expect("every field has an input")
            .1
    }

    fn text(&self, field: PubField, cx: &Context<NuggetApp>) -> String {
        self.input(field)
            .read(cx)
            .text()
            .to_string()
            .trim()
            .to_string()
    }
}

impl NuggetApp {
    /// Fills the Publishing tab from the book.
    pub(crate) fn fill_publishing_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.project.as_ref() else {
            return;
        };
        let book = &project.book;
        let p = &book.publishing;
        let values = [
            (PubField::Subtitle, book.subtitle.clone()),
            (PubField::IsbnPaperback, book.isbn.clone()),
            (PubField::IsbnHardcover, p.isbn_hardcover.clone()),
            (PubField::IsbnEbook, p.isbn_ebook.clone()),
            (PubField::Publisher, p.publisher.clone()),
            (
                PubField::Year,
                p.year.map(|year| year.to_string()).unwrap_or_default(),
            ),
            (PubField::Edition, p.edition.clone()),
            (PubField::Rights, p.rights.clone()),
            (PubField::CoverCredit, p.cover_credit.clone()),
            (PubField::EditorCredit, p.editor_credit.clone()),
            (PubField::IllustratorCredit, p.illustrator_credit.clone()),
            (PubField::Draft, p.draft.clone()),
            (PubField::BasedOn, p.based_on.clone()),
            (PubField::Contact, p.contact.clone()),
            (PubField::Registration, p.registration.clone()),
        ];
        for (field, value) in values {
            let input = self.publishing_form.input(field).clone();
            input.update(cx, |input, cx| input.set_value(value, window, cx));
        }
        self.publishing_form.errors.clear();
    }

    /// Reads and checks the Publishing tab. ISBNs are validated and stored as
    /// 13 digits; problems are listed by field.
    pub(crate) fn read_publishing_form(
        &mut self,
        cx: &Context<Self>,
    ) -> Option<(String, String, Publishing)> {
        let form = &self.publishing_form;
        let mut errors = Vec::new();
        let mut isbn = |field: PubField| -> String {
            match normalize_isbn(&form.text(field, cx)) {
                Ok(value) => value.unwrap_or_default(),
                Err(err) => {
                    errors.push((field, err.to_string()));
                    String::new()
                }
            }
        };
        let paperback = isbn(PubField::IsbnPaperback);
        let hardcover = isbn(PubField::IsbnHardcover);
        let ebook = isbn(PubField::IsbnEbook);
        let year_text = form.text(PubField::Year, cx);
        let year = if year_text.is_empty() {
            None
        } else {
            match year_text.parse::<i32>() {
                Ok(year) if (1450..=2200).contains(&year) => Some(year),
                _ => {
                    errors.push((PubField::Year, "Enter a year like 2026.".into()));
                    None
                }
            }
        };
        let publishing = Publishing {
            isbn_hardcover: hardcover,
            isbn_ebook: ebook,
            publisher: form.text(PubField::Publisher, cx),
            year,
            edition: form.text(PubField::Edition, cx),
            rights: form.text(PubField::Rights, cx),
            cover_credit: form.text(PubField::CoverCredit, cx),
            editor_credit: form.text(PubField::EditorCredit, cx),
            illustrator_credit: form.text(PubField::IllustratorCredit, cx),
            draft: form.text(PubField::Draft, cx),
            based_on: form.text(PubField::BasedOn, cx),
            contact: form.text(PubField::Contact, cx),
            registration: form.text(PubField::Registration, cx),
        };
        let subtitle = form.text(PubField::Subtitle, cx);
        self.publishing_form.errors = errors;
        if self.publishing_form.errors.is_empty() {
            Some((subtitle, paperback, publishing))
        } else {
            None
        }
    }
}

/// The two tabs at the top of Book details.
pub(crate) fn details_tabs(
    app: &NuggetApp,
    screenplay: bool,
    cx: &mut Context<NuggetApp>,
) -> AnyElement {
    let theme = app.theme;
    let tab =
        |id: &'static str, label: &'static str, which: DetailsTab, cx: &mut Context<NuggetApp>| {
            let active = app.book_details_tab == which;
            let mut button = div()
                .id(id)
                .px(px(12.))
                .py(px(5.))
                .rounded(px(6.))
                .text_size(px(12.5))
                .cursor_pointer()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.book_details_tab = which;
                    cx.notify();
                }))
                .child(label);
            button = if active {
                button.bg(theme.selected_bg).text_color(theme.text)
            } else {
                button.text_color(theme.text_muted)
            };
            button
        };
    div()
        .flex()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(8.))
        .bg(theme.elevated_bg)
        .child(tab("details-tab-book", "Book", DetailsTab::Book, cx))
        .child(tab(
            "details-tab-publishing",
            if screenplay { "Draft" } else { "Publishing" },
            DetailsTab::Publishing,
            cx,
        ))
        .into_any_element()
}

fn field(form: &PublishingForm, field: PubField, theme: AppTheme) -> AnyElement {
    let error = form
        .errors
        .iter()
        .find(|(f, _)| *f == field)
        .map(|(_, message)| message.clone());
    let mut column = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_faint)
                .child(field.label()),
        )
        .child(
            Input::new(form.input(field))
                .w_full()
                .bg(theme.field_bg)
                .border_1()
                .border_color(if error.is_some() {
                    theme.danger
                } else {
                    theme.border
                })
                .rounded(px(8.))
                .text_size(px(13.)),
        );
    if let Some(error) = error {
        column = column.child(
            div()
                .text_size(px(11.))
                .text_color(theme.danger)
                .child(error),
        );
    }
    column.into_any_element()
}

fn row(children: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .gap(px(10.))
        .children(children)
        .into_any_element()
}

fn group(title: &'static str, theme: AppTheme) -> AnyElement {
    div()
        .pt(px(4.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.text)
        .child(title)
        .into_any_element()
}

/// The Publishing (or Draft) tab.
pub(crate) fn publishing_tab(app: &NuggetApp, screenplay: bool) -> AnyElement {
    let theme = app.theme;
    let form = &app.publishing_form;
    let hint = |text: &'static str| {
        div()
            .text_size(px(11.))
            .line_height(px(15.))
            .text_color(theme.text_faint)
            .child(text)
            .into_any_element()
    };
    let mut content = div().flex().flex_col().gap(px(10.));
    if screenplay {
        content = content
            .child(hint("Shown on the title page."))
            .child(field(form, PubField::Draft, theme))
            .child(field(form, PubField::BasedOn, theme))
            .child(field(form, PubField::Contact, theme))
            .child(field(form, PubField::Registration, theme));
        return content.into_any_element();
    }
    content
        .child(hint("Used on the copyright page, in ebook metadata and for the back-cover barcode."))
        .child(field(form, PubField::Subtitle, theme))
        .child(group("ISBN", theme))
        .child(row(vec![
            field(form, PubField::IsbnPaperback, theme),
            field(form, PubField::IsbnHardcover, theme),
            field(form, PubField::IsbnEbook, theme),
        ]))
        .child(hint(
            "Each format needs its own ISBN. Leave the paperback empty if your printer gives you a free one (Amazon KDP does).",
        ))
        .child(row(vec![
            field(form, PubField::Publisher, theme),
            field(form, PubField::Year, theme),
        ]))
        .child(row(vec![
            field(form, PubField::Edition, theme),
            field(form, PubField::Rights, theme),
        ]))
        .child(group("Credits (optional)", theme))
        .child(row(vec![
            field(form, PubField::CoverCredit, theme),
            field(form, PubField::EditorCredit, theme),
            field(form, PubField::IllustratorCredit, theme),
        ]))
        .into_any_element()
}

impl NuggetApp {
    /// Adds a front or back matter page in its conventional place: front
    /// pages before the main text, back pages at the end.
    pub(crate) fn add_matter_page(
        &mut self,
        page: nugget_core::MatterPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use nugget_core::{MatterPage, NodeKind};
        let Some(project) = self.project.as_mut() else {
            return;
        };
        let node = page.node(&project.template.id);
        let nodes = &project.book.nodes;
        let order = |p: MatterPage| {
            MatterPage::FRONT
                .iter()
                .chain(MatterPage::BACK.iter())
                .position(|x| *x == p)
                .unwrap_or(usize::MAX)
        };
        let rank = order(page);
        let index = if page.is_front() {
            // After the front pages that come before it.
            nodes
                .iter()
                .take_while(|n| {
                    n.kind == NodeKind::Front
                        && MatterPage::of(n).is_none_or(|other| order(other) < rank)
                })
                .count()
        } else {
            // Before the first back page that comes after it, else at the end.
            nodes
                .iter()
                .position(|n| {
                    n.kind == NodeKind::Back
                        && MatterPage::of(n).is_some_and(|other| order(other) > rank)
                })
                .unwrap_or(nodes.len())
        };
        match project.add_node(None, Some(index), node) {
            Ok(id) => {
                self.matter_picker_open = false;
                self.open_node(id, window, cx);
            }
            Err(err) => self.status = format!("Couldn't add the page: {err}").into(),
        }
        cx.notify();
    }
}

/// The picker listing every front and back page not yet in the book.
pub(crate) fn matter_picker(app: &NuggetApp, cx: &mut Context<NuggetApp>) -> Option<AnyElement> {
    use nugget_core::MatterPage;
    if !app.matter_picker_open {
        return None;
    }
    let project = app.project.as_ref()?;
    let theme = app.theme;
    let template = project.template.id.clone();
    let present: Vec<MatterPage> = project
        .outline()
        .into_iter()
        .filter_map(|(_, node)| MatterPage::of(node))
        .collect();
    let column = |title: &'static str, pages: &[MatterPage], cx: &mut Context<NuggetApp>| {
        let mut list = div().flex_1().flex().flex_col().gap(px(2.)).child(
            div()
                .pb(px(4.))
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_faint)
                .child(title),
        );
        for page in pages.iter().copied() {
            let added = present.contains(&page);
            let mut row = div()
                .id(("matter-pick", page as usize))
                .px(px(8.))
                .py(px(5.))
                .rounded(px(6.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(if added { theme.text_faint } else { theme.text })
                        .child(if added {
                            format!("{} · added", page.title(&template))
                        } else {
                            page.title(&template).to_string()
                        }),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(theme.text_muted)
                        .child(page.hint()),
                );
            if !added {
                row =
                    row.cursor_pointer()
                        .hover(|this| this.bg(theme.hover_bg))
                        .on_click(cx.listener(move |app, _, window, cx| {
                            app.add_matter_page(page, window, cx)
                        }));
            }
            list = list.child(row);
        }
        list
    };
    let panel = div()
        .id("matter-picker")
        .occlude()
        .w(px(520.))
        .p(px(18.))
        .rounded(px(12.))
        .bg(theme.card_bg)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .gap(px(12.))
        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
        .child(
            div()
                .font_family(theme.display_font())
                .text_size(px(20.))
                .font_weight(FontWeight::BOLD)
                .child("Add a page"),
        )
        .child(
            div()
                .flex()
                .gap(px(16.))
                .child(column("FRONT MATTER", &MatterPage::FRONT, cx))
                .child(column("BACK MATTER", &MatterPage::BACK, cx)),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(theme.text_faint)
                .child("Title page, copyright and contents are switched on or off in Export."),
        );
    Some(
        div()
            .id("matter-backdrop")
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(gpui::rgba(0x00000055))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|app, _, _, cx| {
                app.matter_picker_open = false;
                cx.notify();
            }))
            .child(panel)
            .into_any_element(),
    )
}

impl NuggetApp {
    /// Switches a generated page (title page, copyright…) for the open book.
    pub(crate) fn toggle_book_page(
        &mut self,
        page: nugget_core::GeneratedPage,
        cx: &mut Context<Self>,
    ) {
        if let Some(project) = self.project.as_mut() {
            let on = !project.book.pages.get(page);
            project.book.pages.set(page, on);
            if let Err(err) = project.save() {
                self.status = format!("Couldn't save: {err}").into();
            }
        }
        cx.notify();
    }
}

/// Generated pages as small toggles in the Export dialog.
pub(crate) fn generated_pages_row(app: &NuggetApp, cx: &mut Context<NuggetApp>) -> AnyElement {
    use nugget_core::GeneratedPage;
    let theme = app.theme;
    let Some(project) = app.project.as_ref() else {
        return div().into_any_element();
    };
    let pages: Vec<GeneratedPage> = match project.template.id.as_str() {
        "screenplay" | nugget_core::AUDIO_VIDEO => vec![GeneratedPage::TitlePage],
        "poem" => {
            let mut all = GeneratedPage::FRONT.to_vec();
            all.push(GeneratedPage::FirstLinesIndex);
            all
        }
        _ => GeneratedPage::FRONT.to_vec(),
    };
    let mut row = div().flex().flex_wrap().gap(px(6.));
    for page in pages {
        let on = project.book.pages.get(page);
        let mut chip = div()
            .id(("export-page", page as usize))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(7.))
            .border_1()
            .text_size(px(12.))
            .cursor_pointer()
            .on_click(cx.listener(move |app, _, _, cx| app.toggle_book_page(page, cx)))
            .child(format!("{} {}", if on { "✓" } else { "＋" }, page.label()));
        chip = if on {
            chip.bg(theme.accent_soft)
                .border_color(theme.accent)
                .text_color(theme.text)
        } else {
            chip.border_color(theme.border)
                .text_color(theme.text_muted)
                .hover(|this| this.bg(theme.hover_bg))
        };
        row = row.child(chip);
    }
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_faint)
                .child("GENERATED PAGES"),
        )
        .child(row)
        .into_any_element()
}
