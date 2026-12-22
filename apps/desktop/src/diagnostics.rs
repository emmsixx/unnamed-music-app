use super::*;

use music_core::{DiagnosticEvent, DiagnosticLog};
use std::rc::Rc;

#[derive(Default)]
pub(super) struct LogCache(Option<Rc<LogRows>>);

struct LogRows {
    log: Arc<DiagnosticLog>,
    filter: String,
    visible: Vec<u32>,
}

impl LogCache {
    fn rows(&mut self, log: Arc<DiagnosticLog>, query: &str) -> Rc<LogRows> {
        let query = query.trim();
        if let Some(rows) = &self.0
            && Arc::ptr_eq(&log, &rows.log)
            && rows.filter.eq_ignore_ascii_case(query)
        {
            return rows.clone();
        }
        let rows = Rc::new(LogRows {
            visible: log.matching(query),
            filter: query.to_owned(),
            log,
        });
        self.0 = Some(rows.clone());
        rows
    }
}

impl Shell {
    pub(super) fn diagnostics(&mut self, layout: Layout, cx: &Context<Self>) -> Div {
        let log = self.client.diagnostics_snapshot();
        let events = self
            .logs
            .rows(log.clone(), &self.log_filter.read(cx).value());
        let version = log.raw().lines().next().unwrap_or_default().to_owned();
        let count = match events.visible.len() {
            1 => "1 event".to_owned(),
            n => format!("{n} events"),
        };
        let available = layout.content
            + if self.state.connected {
                0.
            } else {
                layout.rail
            };
        let compact = available < 780.;
        col()
            .gap_3()
            .w_full()
            .when(!self.state.connected, |el| {
                el.child(
                    row().child(
                        Button::new("back-login")
                            .ghost()
                            .label("Back to sign in")
                            .icon(Icon::new(Glyph::ArrowLeft))
                            .on_click(
                                cx.listener(|this, _, _, cx| this.navigate(Page::Library, cx)),
                            ),
                    ),
                )
            })
            .child(
                row()
                    .justify_between()
                    .child(row().gap_2().child(Self::heading("Diagnostics"))
                        .child(icon_button("refresh-diagnostics", "Refresh events", Glyph::RefreshCw)
                            .text_color(rgb(MUTED))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.scroll.diagnostics = UniformListScrollHandle::new();
                                cx.notify();
                            }))))
                    .child(div().w(px(if compact { 280. } else { 378. })).child(
                        Input::new(&self.log_filter)
                            .aria_label("Filter events")
                            .min_h(px(38.))
                            .rounded(px(12.))
                            .bg(rgb(HOVER))
                            .border_color(rgb(LINE))
                            .prefix(Icon::new(Glyph::Search).text_color(rgb(MUTED)))
                            .cleanable(true),
                    )),
            )
            .child(
                row().justify_between().gap_3()
                    .child(secondary(version).flex_1().min_w_0().truncate())
                    .child(secondary(count))
                    .child(
                        Button::new("copy-log")
                            .label(if self.copied { "Copied" } else { "Copy log" })
                            .tooltip("Copy all events without server addresses, credentials or track names")
                            .icon(Icon::new(Glyph::Copy))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(log.raw().to_owned()));
                                this.copied = true;
                                cx.notify();
                                cx.spawn(async move |shell, cx| {
                                    cx.background_executor().timer(Duration::from_secs(2)).await;
                                    let _ = shell.update(cx, |shell, cx| {
                                        shell.copied = false;
                                        cx.notify();
                                    });
                                })
                                .detach();
                            })),
                    ),
            )
            .child(log_row(None, compact, cx))
            .when(events.visible.is_empty(), |body| {
                body.child(secondary("No matching events."))
            })
            .child(Self::scrolling_rows(
                "events",
                events.visible.len(),
                &self.scroll.diagnostics,
                cx,
                move |_, index, cx| log_row(events.log.at(events.visible[index]), compact, cx),
            ))
    }
}

fn log_row(row_data: Option<&DiagnosticEvent>, compact: bool, cx: &App) -> Div {
    let is_header = row_data.is_none();
    let (timestamp, component, event, value) = match row_data {
        None => ("UTC".to_owned(), "Service", "Event", "Value"),
        Some(item) => (
            if compact {
                item.utc.replacen(' ', "\n", 1)
            } else {
                item.utc.clone()
            },
            item.service,
            item.title,
            item.value.as_str(),
        ),
    };
    let label = |text: &str| div().min_w_0().child(text.to_owned());
    row()
        .w_full()
        .pr(px(16.))
        .gap_3()
        .h(px(if is_header {
            28.
        } else if compact {
            52.
        } else {
            36.
        }))
        .flex_shrink_0()
        .border_b_1()
        .border_color(rgb(LINE))
        .text_size(px(13.))
        .when(is_header, |el| el.font_weight(FontWeight::SEMIBOLD))
        .child(
            label(&timestamp)
                .w(px(if compact { 98. } else { 184. }))
                .flex_shrink_0()
                .when(!is_header, |el| {
                    el.font_family(Theme::global(cx).mono_font_family.clone())
                        .text_size(px(12.))
                        .text_color(rgb(MUTED))
                }),
        )
        .when(compact, |el| {
            el.child(if is_header {
                label("Event and service").flex_1()
            } else {
                col()
                    .flex_1()
                    .min_w_0()
                    .child(label(event).truncate())
                    .child(secondary(component.to_owned()).truncate())
            })
        })
        .when(!compact, |el| {
            el.child(label(component).w(px(170.)).truncate())
                .child(label(event).flex_1().truncate())
        })
        .child(label(value).text_right().w(px(148.)).line_clamp(2))
}
