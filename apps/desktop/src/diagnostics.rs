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
    pub(super) fn diagnostics(
        &mut self,
        layout: Layout,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let log = self.client.diagnostics_snapshot();
        let events = self
            .logs
            .rows(log.clone(), &self.log_filter.read(cx).value());
        let version = log.raw().lines().next().unwrap_or_default().to_owned();
        let total = events.visible.len();
        let count = match total {
            1 => "1 event".to_owned(),
            n => format!("{n} events"),
        };
        let compact = layout.content < 780.;
        let s = cx.scheme();
        let filter = search_field(
            &self.log_filter,
            "Filter events",
            row()
                .size(px(40.))
                .justify_center()
                .child(Symbol::Search.el(24.).text_color(s.on_surface_variant)),
            window,
            cx,
        )
        .ml_auto()
        .flex_1()
        .min_w(px(200.))
        .max_w(px(400.));
        let copy = Button::new(
            "copy-log",
            Emphasis::Tonal,
            if self.copied { "Copied" } else { "Copy log" },
        )
        .icon(if self.copied {
            Symbol::Check
        } else {
            Symbol::Copy
        })
        .tooltip("Copy all events without server addresses, credentials or track names")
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
        }));
        col()
            .gap_4()
            .w_full()
            .child(
                Self::page_bar()
                    .when(!self.state.connected, |bar| {
                        bar.child(
                            Button::icon_only("back-login", Symbol::Back, "Back to sign in")
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.navigate(Page::Library, cx)),
                                ),
                        )
                    })
                    .child(Self::heading("Diagnostics"))
                    .child(
                        Button::icon_only("refresh-diagnostics", Symbol::Refresh, "Refresh events")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.scroll.diagnostics = UniformListScrollHandle::new();
                                cx.notify();
                            })),
                    )
                    .child(filter),
            )
            .child(
                row()
                    .gap_4()
                    .flex_shrink_0()
                    .child(supporting(version, cx).flex_1().min_w_0().truncate())
                    .child(supporting(count, cx).tabular())
                    .child(copy),
            )
            .when(total == 0, |body| {
                body.child(empty(
                    Symbol::Search,
                    "No matching events",
                    "Try a service name or part of an event.",
                    cx,
                ))
            })
            .when(total > 0, |body| {
                body.child(Self::scrolling_rows(
                    "events",
                    total,
                    &self.scroll.diagnostics,
                    cx,
                    move |_, index, cx| {
                        let item = log_row(events.log.at(events.visible[index]), compact, cx);
                        div()
                            .w_full()
                            .h(px(if compact { 64. } else { 48. } + SEGMENT_GAP))
                            .pb(px(SEGMENT_GAP))
                            .child(rounded(item, segment(index == 0, index + 1 == total, 0.)))
                    },
                ))
            })
    }
}

fn log_row(event: Option<&DiagnosticEvent>, compact: bool, cx: &App) -> Div {
    let s = cx.scheme();
    let (container, ink) = item_color(&s, false);
    let item = row()
        .size_full()
        .px_4()
        .gap_4()
        .bg(container)
        .text_color(ink);
    let Some(event) = event else { return item };
    let time = div()
        .flex_shrink_0()
        .w(px(if compact { 84. } else { 184. }))
        .whitespace_nowrap()
        .tabular()
        .text_color(s.on_surface_variant)
        .when(compact, |el| el.type_style(Type::BodySmall))
        .child(if compact {
            event.utc.replacen(' ', "\n", 1)
        } else {
            event.utc.clone()
        });
    let title = div().truncate().child(event.title);
    let service = supporting(event.service, cx).truncate();
    let item = item.child(time);
    let item = if compact {
        item.child(col().flex_1().min_w_0().child(title).child(service))
    } else {
        item.child(service.w(px(160.)).flex_shrink_0())
            .child(title.flex_1().min_w_0())
    };
    item.child(
        div()
            .w(px(148.))
            .flex_shrink_0()
            .text_right()
            .tabular()
            .line_clamp(2)
            .text_ellipsis()
            .child(event.value.clone()),
    )
}
