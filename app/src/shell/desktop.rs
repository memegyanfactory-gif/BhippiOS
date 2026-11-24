//! The desktop widgets: Now working on, ARR, Weather, Today, Recent projects.

use bhippi_protocol::{Chat, ChatStatus, Project};
use bhippi_services::{IconKind, ReportSource};
use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px, rgba};

use super::{Shell, glass};

/// Width of one widget column.
const COLUMN: f32 = 300.;

impl Shell {
    pub(super) fn render_widgets(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let _ = window;
        div()
            .absolute()
            .top(px(62.))
            .left(px(40.))
            .flex()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .w(px(COLUMN))
                    .child(self.render_now_working(cx))
                    .child(self.render_today()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .w(px(COLUMN))
                    .child(self.render_arr(cx))
                    .child(self.render_weather())
                    .child(self.render_recent(cx)),
            )
            .into_any_element()
    }

    fn render_now_working(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let workspace = self.workspace.read(cx);
        let mut chats: Vec<&Chat> = workspace.chats().iter().collect();
        // Busy and blocked chats first, then whatever was touched most recently.
        chats.sort_by_key(|c| (busy_rank(c.status), std::cmp::Reverse(c.updated_at)));
        let rows: Vec<(String, String, String, ChatStatus, String)> = chats
            .into_iter()
            .take(4)
            .map(|c| {
                let project = workspace
                    .projects()
                    .iter()
                    .find(|p| p.id == c.project_id)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                (
                    c.id.clone(),
                    c.display_name().to_string(),
                    project,
                    c.status,
                    c.project_id.clone(),
                )
            })
            .collect();

        let mut list = div().flex().flex_col().gap_1();
        if rows.is_empty() {
            list = list.child(
                div().text_size(px(13.)).text_color(glass::muted()).child("Nothing running yet."),
            );
        }
        for (chat_id, name, project, status, project_id) in rows {
            list = list.child(
                div()
                    .id(SharedString::from(format!("now-{chat_id}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .mx(px(-8.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xffffff14)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let chat = chat_id.clone();
                        this.workspace.update(cx, |w, cx| {
                            w.open_chat(&chat, crate::workspace::OpenMode::Replace, window, cx)
                        });
                        let _ = &project_id;
                        this.open_window(cx);
                    }))
                    .child(dot(status))
                    .child(div().font_weight(FontWeight::MEDIUM).child(name))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(glass::muted())
                            .child(project),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(status_tint(status))
                            .child(status.label()),
                    ),
            );
        }
        card("Now working on").child(list)
    }

    fn render_today(&self) -> impl IntoElement {
        let t = &self.today;
        let stat = |value: String, label: &'static str| {
            div()
                .flex()
                .flex_col()
                .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).child(value))
                .child(div().text_size(px(12.)).text_color(glass::muted()).child(label))
        };
        card("Today").child(
            div()
                .flex()
                .justify_between()
                .child(stat(t.chats.to_string(), "chats"))
                .child(stat(t.messages.to_string(), "messages"))
                .child(stat(compact(t.tokens), "tokens"))
                .child(stat(format!("${:.2}", t.cost_usd), "cost")),
        )
    }

    fn render_arr(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let body = if let Some(input) = &self.arr_input {
            div()
                .px_2()
                .py_1()
                .rounded(px(6.))
                .bg(rgba(0xffffff14))
                .border_1()
                .border_color(glass::edge())
                .child(input.clone())
                .into_any_element()
        } else {
            match &self.arr {
                Some(value) => div()
                    .text_size(px(28.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(value.clone())
                    .into_any_element(),
                None => div()
                    .text_size(px(13.))
                    .text_color(glass::muted())
                    .child("Click to enter Watchfiwn's ARR")
                    .into_any_element(),
            }
        };
        div()
            .id("arr-widget")
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| {
                if this.arr_input.is_none() {
                    this.start_arr_edit(window, cx);
                }
            }))
            .child(
                card("ARR · Watchfiwn").child(body).child(
                    div()
                        .text_size(px(11.))
                        .text_color(glass::faint())
                        .child("Entered by hand until Watchfiwn is connected"),
                ),
            )
    }

    fn render_weather(&self) -> impl IntoElement {
        let report = match self.weather_report() {
            None => {
                return card("Weather").child(
                    div()
                        .text_size(px(13.))
                        .text_color(glass::muted())
                        .child("Checking the weather…"),
                );
            }
            Some(Err(message)) => {
                return card("Weather").child(
                    div()
                        .text_size(px(13.))
                        .text_color(glass::muted())
                        .child(format!("Weather is unavailable right now. {message}")),
                );
            }
            Some(Ok(report)) => report,
        };
        let w = &report.weather;
        let place = match &report.source {
            ReportSource::Device => "Current location".to_string(),
            _ => report.place_name.clone(),
        };
        let note = match &report.source {
            ReportSource::CityFallback(_) => Some("Location is off, so this is your chosen city."),
            _ => None,
        };
        card("Weather")
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().text_size(px(34.)).child(icon_glyph(w.icon, w.is_day)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(28.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("{:.0}°", w.temperature_c)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(glass::muted())
                                    .child(format!("{} · {place}", w.condition)),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .text_size(px(12.))
                    .text_color(glass::muted())
                    .child(format!("H {:.0}°  L {:.0}°", w.high_c, w.low_c))
                    .child(format!("Feels {:.0}°", w.apparent_c))
                    .when_some(w.next_change.as_ref(), |row, change| {
                        row.child(div().text_color(glass::text()).child(change.text.clone()))
                    }),
            )
            .when_some(note, |c, note| {
                c.child(div().text_size(px(11.)).text_color(glass::faint()).child(note))
            })
    }

    fn render_recent(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let workspace = self.workspace.read(cx);
        let last_used = |p: &Project| {
            workspace
                .chats()
                .iter()
                .filter(|c| c.project_id == p.id)
                .map(|c| c.updated_at)
                .max()
                .unwrap_or(p.created_at)
        };
        let mut projects: Vec<&Project> = workspace.projects().iter().collect();
        projects.sort_by_key(|p| std::cmp::Reverse(last_used(p)));
        let projects: Vec<(String, String)> =
            projects.into_iter().take(5).map(|p| (p.id.clone(), p.name.clone())).collect();

        let mut list = div().flex().flex_col().gap_1();
        for (id, name) in projects {
            list = list.child(
                div()
                    .id(SharedString::from(format!("recent-{id}")))
                    .px_2()
                    .py_1()
                    .mx(px(-8.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgba(0xffffff14)))
                    .child(name)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.open_project(&id, window, cx)),
                    ),
            );
        }
        let new_project = match &self.new_project_input {
            Some(input) => div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded(px(6.))
                        .bg(rgba(0xffffff14))
                        .border_1()
                        .border_color(glass::edge())
                        .child(input.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(glass::faint())
                        .child(format!("Created in {}", self.projects_root.display())),
                )
                .into_any_element(),
            None => div()
                .id("new-project")
                .px_2()
                .py_1()
                .mx(px(-8.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(glass::muted())
                .hover(|s| s.bg(rgba(0xffffff14)))
                .child("+ New project")
                .on_click(cx.listener(|this, _, window, cx| this.start_new_project(window, cx)))
                .into_any_element(),
        };
        card("Recent projects").child(list).child(new_project)
    }
}

/// A frosted card with a small title.
fn card(title: &'static str) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_4()
        .rounded(px(14.))
        .bg(glass::card())
        .border_1()
        .border_color(glass::edge())
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(glass::muted())
                .child(title.to_uppercase()),
        )
}

fn busy_rank(status: ChatStatus) -> u8 {
    match status {
        ChatStatus::Waiting => 0,
        ChatStatus::Running => 1,
        ChatStatus::Queued => 2,
        ChatStatus::Error => 3,
        ChatStatus::Done | ChatStatus::Idle => 4,
    }
}

fn status_tint(status: ChatStatus) -> gpui::Rgba {
    match status {
        ChatStatus::Waiting => rgba(0xffcf70ff),
        ChatStatus::Running => rgba(0x8fe3d9ff),
        ChatStatus::Error => rgba(0xff8a80ff),
        ChatStatus::Done => rgba(0x9be7a8ff),
        ChatStatus::Queued | ChatStatus::Idle => glass::faint(),
    }
}

fn dot(status: ChatStatus) -> impl IntoElement {
    div().flex_none().size(px(7.)).rounded_full().bg(status_tint(status))
}

fn compact(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{:.1}k", n as f64 / 1e3),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}

/// A simple glyph for a weather condition (Segoe UI Emoji has all of these).
pub(super) fn icon_glyph(icon: IconKind, is_day: bool) -> &'static str {
    match icon {
        IconKind::Clear if is_day => "☀",
        IconKind::Clear => "☾",
        IconKind::PartlyCloudy => "⛅",
        IconKind::Cloudy => "☁",
        IconKind::Fog => "🌫",
        IconKind::Drizzle | IconKind::Rain => "🌧",
        IconKind::Snow => "❄",
        IconKind::Thunder => "⛈",
    }
}
