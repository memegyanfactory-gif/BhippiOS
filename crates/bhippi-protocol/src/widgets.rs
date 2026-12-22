//! Live widgets inside a chat (docs/chat-widgets-plan.md): a timer, an
//! editable table and a checklist. The host owns one versioned record per
//! chat and widget id; the AI's tools and the cards' buttons change it with
//! the same [`WidgetCommand`], so both always agree.
//!
//! Everything here is plain data from a fixed catalog: no markup, no
//! expressions, no paths. Sizes are bounded before anything is stored.

use serde::{Deserialize, Serialize};

use crate::stopwatch::Stopwatch;

/// The most rows, columns, items and characters a widget may hold.
pub const MAX_ROWS: usize = 200;
pub const MAX_COLUMNS: usize = 8;
pub const MAX_ITEMS: usize = 100;
pub const MAX_TEXT: usize = 200;
/// The most widgets one chat may hold.
pub const MAX_PER_CHAT: usize = 32;

/// One live widget's state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Widget {
    Timer(Timer),
    Table(Table),
    Checklist(Checklist),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timer {
    #[serde(default)]
    pub title: String,
    #[serde(flatten)]
    pub watch: Stopwatch,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Table {
    #[serde(default)]
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
    /// The column the rows are sorted by, and whether descending.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<(usize, bool)>,
    #[serde(default)]
    pub next_id: u32,
}

/// A table row. `id` stays the same while rows are sorted and edited.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub id: u32,
    pub cells: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checklist {
    #[serde(default)]
    pub title: String,
    pub items: Vec<Item>,
    #[serde(default)]
    pub next_id: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: u32,
    pub text: String,
    pub done: bool,
}

/// A change to a widget, from the AI or a button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum WidgetCommand {
    Start,
    Stop,
    Reset,
    Lap,
    /// Leaves lap `lap` (from 1) out of the average, or puts it back.
    ExcludeLap {
        lap: usize,
        excluded: bool,
    },
    AddRow {
        cells: Vec<String>,
    },
    EditCell {
        row: u32,
        column: usize,
        value: String,
    },
    DeleteRow {
        row: u32,
    },
    Sort {
        column: usize,
        descending: bool,
    },
    AddItem {
        text: String,
    },
    SetDone {
        item: u32,
        done: bool,
    },
    RemoveItem {
        item: u32,
    },
}

impl WidgetCommand {
    /// Short past-tense words for what it did, for the tool's answer.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Start => "started",
            Self::Stop => "stopped",
            Self::Reset => "reset",
            Self::Lap => "lap recorded",
            Self::ExcludeLap { .. } => "lap updated",
            Self::AddRow { .. } => "row added",
            Self::EditCell { .. } => "cell edited",
            Self::DeleteRow { .. } => "row deleted",
            Self::Sort { .. } => "sorted",
            Self::AddItem { .. } => "item added",
            Self::SetDone { .. } => "item updated",
            Self::RemoveItem { .. } => "item removed",
        }
    }
}

/// Trims `text` to [`MAX_TEXT`] characters on one line.
pub fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TEXT).collect()
}

impl Widget {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Timer(_) => "timer",
            Self::Table(_) => "table",
            Self::Checklist(_) => "checklist",
        }
    }

    pub fn title(&self) -> &str {
        match self {
            Self::Timer(t) => &t.title,
            Self::Table(t) => &t.title,
            Self::Checklist(c) => &c.title,
        }
    }

    pub fn timer(title: &str) -> Self {
        Self::Timer(Timer { title: clean(title), watch: Stopwatch::default() })
    }

    pub fn table(title: &str, columns: &[String], rows: &[Vec<String>]) -> Result<Self, String> {
        if columns.is_empty() || columns.len() > MAX_COLUMNS {
            return Err(format!("A table needs 1 to {MAX_COLUMNS} columns."));
        }
        let mut table = Table {
            title: clean(title),
            columns: columns.iter().map(|c| clean(c)).collect(),
            ..Table::default()
        };
        for cells in rows {
            table.add_row(cells)?;
        }
        Ok(Self::Table(table))
    }

    pub fn checklist(title: &str, items: &[String]) -> Result<Self, String> {
        let mut list = Checklist { title: clean(title), ..Checklist::default() };
        for text in items {
            list.add(text)?;
        }
        Ok(Self::Checklist(list))
    }

    /// Applies `command` at host time `now_ms`; an error leaves it unchanged.
    pub fn apply(&mut self, command: &WidgetCommand, now_ms: u64) -> Result<(), String> {
        use WidgetCommand as C;
        match (self, command) {
            (Self::Timer(t), C::Start) => {
                t.watch.start(now_ms);
                t.watch.track_laps(now_ms);
            }
            (Self::Timer(t), C::Stop) => t.watch.stop(now_ms),
            (Self::Timer(t), C::Reset) => t.watch.reset(),
            (Self::Timer(t), C::Lap) => {
                t.watch.record_lap(now_ms).ok_or("Start the timer before recording a lap.")?;
            }
            (Self::Timer(t), C::ExcludeLap { lap, excluded }) => {
                t.watch.set_excluded(*lap, *excluded).ok_or("No such lap.")?;
            }
            (Self::Table(t), C::AddRow { cells }) => t.add_row(cells)?,
            (Self::Table(t), C::EditCell { row, column, value }) => {
                if *column >= t.columns.len() {
                    return Err("No such column.".into());
                }
                let row = t.rows.iter_mut().find(|r| r.id == *row).ok_or("No such row.")?;
                row.cells[*column] = clean(value);
                t.resort();
            }
            (Self::Table(t), C::DeleteRow { row }) => {
                let before = t.rows.len();
                t.rows.retain(|r| r.id != *row);
                if t.rows.len() == before {
                    return Err("No such row.".into());
                }
            }
            (Self::Table(t), C::Sort { column, descending }) => {
                if *column >= t.columns.len() {
                    return Err("No such column.".into());
                }
                t.sort = Some((*column, *descending));
                t.resort();
            }
            (Self::Checklist(c), C::AddItem { text }) => c.add(text)?,
            (Self::Checklist(c), C::SetDone { item, done }) => {
                c.items.iter_mut().find(|i| i.id == *item).ok_or("No such item.")?.done = *done;
            }
            (Self::Checklist(c), C::RemoveItem { item }) => {
                let before = c.items.len();
                c.items.retain(|i| i.id != *item);
                if c.items.len() == before {
                    return Err("No such item.".into());
                }
            }
            (widget, _) => {
                return Err(format!("A {} cannot do that.", widget.kind()));
            }
        }
        Ok(())
    }
}

impl Table {
    fn add_row(&mut self, cells: &[String]) -> Result<(), String> {
        if self.rows.len() >= MAX_ROWS {
            return Err(format!("A table holds at most {MAX_ROWS} rows."));
        }
        if cells.len() > self.columns.len() {
            return Err(format!("This table has {} columns.", self.columns.len()));
        }
        let mut cells: Vec<String> = cells.iter().map(|c| clean(c)).collect();
        cells.resize(self.columns.len(), String::new());
        self.next_id += 1;
        self.rows.push(Row { id: self.next_id, cells });
        self.resort();
        Ok(())
    }

    /// Sorts by the chosen column: numbers by value, then text.
    fn resort(&mut self) {
        let Some((column, descending)) = self.sort else { return };
        self.rows.sort_by(|a, b| {
            let (a, b) = (&a.cells[column], &b.cells[column]);
            let order = match (number(a), number(b)) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => a.to_lowercase().cmp(&b.to_lowercase()),
            };
            if descending { order.reverse() } else { order }
        });
    }
}

fn number(text: &str) -> Option<f64> {
    text.trim().trim_end_matches('%').replace(',', "").parse().ok()
}

impl Checklist {
    fn add(&mut self, text: &str) -> Result<(), String> {
        if self.items.len() >= MAX_ITEMS {
            return Err(format!("A checklist holds at most {MAX_ITEMS} items."));
        }
        let text = clean(text);
        if text.is_empty() {
            return Err("An item needs some text.".into());
        }
        self.next_id += 1;
        self.items.push(Item { id: self.next_id, text, done: false });
        Ok(())
    }

    pub fn done_count(&self) -> usize {
        self.items.iter().filter(|i| i.done).count()
    }
}

/// `mm:ss.t`, or `h:mm:ss` from an hour.
pub fn clock(ms: u64) -> String {
    let secs = ms / 1000;
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}.{}", secs / 60, secs % 60, ms % 1000 / 100)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn widgets_round_trip_through_json() {
        let mut timer = Widget::timer("Swim");
        timer.apply(&WidgetCommand::Start, 1_000).unwrap();
        let json = serde_json::to_string(&timer).unwrap();
        assert!(json.contains("\"kind\":\"timer\""), "{json}");
        assert_eq!(serde_json::from_str::<Widget>(&json).unwrap(), timer);
        let command: WidgetCommand =
            serde_json::from_str(r#"{"op":"edit_cell","row":1,"column":0,"value":"x"}"#).unwrap();
        assert_eq!(command, WidgetCommand::EditCell { row: 1, column: 0, value: "x".into() });
    }

    #[test]
    fn table_sorts_numbers_keeps_row_ids_and_edits_by_id() {
        let mut table = Widget::table(
            "Laps",
            &s(&["Lap", "Seconds"]),
            &[s(&["1", "45"]), s(&["2", "9.5"]), s(&["3", "50"])],
        )
        .unwrap();
        table.apply(&WidgetCommand::Sort { column: 1, descending: false }, 0).unwrap();
        let Widget::Table(t) = &table else { panic!() };
        let order: Vec<u32> = t.rows.iter().map(|r| r.id).collect();
        assert_eq!(order, [2, 1, 3]);
        table.apply(&WidgetCommand::EditCell { row: 2, column: 1, value: "60".into() }, 0).unwrap();
        let Widget::Table(t) = &table else { panic!() };
        assert_eq!(t.rows.last().unwrap().id, 2, "an edit keeps the sort");
        assert!(
            table
                .apply(&WidgetCommand::EditCell { row: 9, column: 0, value: "".into() }, 0)
                .is_err()
        );
        assert!(table.apply(&WidgetCommand::AddRow { cells: s(&["a", "b", "c"]) }, 0).is_err());
    }

    #[test]
    fn checklist_toggles_by_id_and_rejects_foreign_commands() {
        let mut list = Widget::checklist("Pack", &s(&["Towel", "Goggles"])).unwrap();
        list.apply(&WidgetCommand::SetDone { item: 2, done: true }, 0).unwrap();
        let Widget::Checklist(c) = &list else { panic!() };
        assert_eq!(c.done_count(), 1);
        assert!(list.apply(&WidgetCommand::Start, 0).is_err());
        assert!(list.apply(&WidgetCommand::AddItem { text: "  ".into() }, 0).is_err());
        let long = "x".repeat(1000);
        list.apply(&WidgetCommand::AddItem { text: long }, 0).unwrap();
        let Widget::Checklist(c) = &list else { panic!() };
        assert_eq!(c.items[2].text.len(), MAX_TEXT);
    }

    #[test]
    fn clock_reads_minutes_and_hours() {
        assert_eq!(clock(83_450), "01:23.4");
        assert_eq!(clock(3_723_000), "1:02:03");
    }
}
