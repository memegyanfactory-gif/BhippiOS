//! Words and names in the settings. While one writes the picture shows them;
//! they are one step once the field is left.

use bhippi_ui::text_input::{TextInput, TextInputEvent};
use bhippi_video::json::quote;
use bhippi_video::table::Say;
use bhippi_video::{Id, Video};
use gpui::{Context, Entity, Focusable as _, Subscription, Window, prelude::*};

use super::{About, Settings, SettingsEvent, Sort, clip, sort};
use crate::line::hold::name;

/// What a field holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Of {
    /// The words of a title, or of a subtitle.
    Words(Id),
    /// The smaller line under a title.
    Second(Id),
    /// The name of a comp.
    Comp(Id),
}

pub(super) struct Field {
    pub of: Of,
    pub input: Entity<TextInput>,
    /// What the video says.
    was: String,
    _watch: [Subscription; 2],
}

impl Of {
    /// What is there now. None: it is gone.
    fn read(&self, video: &Video) -> Option<String> {
        Some(match self {
            Self::Words(id) => video.clip(id)?.1.text()?.into(),
            Self::Second(id) => video.clip(id)?.1.say(Say::Sub).unwrap_or("").into(),
            Self::Comp(id) => video.comp(id)?.name.clone(),
        })
    }

    /// The command that puts these words there. None: without any words
    /// there would be nothing left of it.
    fn command(&self, text: &str) -> Option<String> {
        let empty = text.trim().is_empty();
        let (mut out, text) = match self {
            Self::Words(_) | Self::Comp(_) if empty => return None,
            Self::Words(id) => (format!("clip_set clip={} text=", name(id)), text.trim_end()),
            Self::Second(id) => (format!("clip_set clip={} sub=", name(id)), text.trim_end()),
            Self::Comp(id) => (format!("comp_rename {} to=", name(id)), text.trim()),
        };
        quote(&mut out, text);
        Some(out)
    }
}

impl Settings {
    /// Makes the fields that belong to what is shown, and keeps those that
    /// nobody writes in as the video has them.
    pub(super) fn keep_fields(
        &mut self,
        about: &About,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let video = self.cut.read(cx).video().clone();
        let place = video.place(self.line.read(cx).comp().map(|c| &**c));
        let wanted = match about {
            About::Clip { id, .. } => match place.and_then(|p| clip(p, id)) {
                Some((track, c)) => match sort(track.id.kind, c) {
                    Sort::Title => vec![Of::Words(id.clone()), Of::Second(id.clone())],
                    Sort::Subtitle => vec![Of::Words(id.clone())],
                    _ => c.comp().map(|c| Of::Comp(c.clone())).into_iter().collect(),
                },
                None => Vec::new(),
            },
            About::Comp(id) => vec![Of::Comp(id.clone())],
            About::Video | About::Way { .. } => Vec::new(),
        };
        self.fields.retain(|f| wanted.contains(&f.of));
        for of in wanted {
            let Some(now) = of.read(&video) else { continue };
            match self.fields.iter_mut().find(|f| f.of == of) {
                Some(field) => {
                    if field.was != now {
                        // What is being written stays.
                        if field.input.read(cx).text() == field.was {
                            field.input.update(cx, |i, cx| i.set_text(now.clone(), cx));
                        }
                        field.was = now;
                    }
                }
                None => {
                    let field = self.new_field(of, now, window, cx);
                    self.fields.push(field);
                }
            }
        }
        if std::mem::take(&mut self.wants_words)
            && let Some(field) = self.fields.first().filter(|f| matches!(f.of, Of::Words(_)))
        {
            field.input.update(cx, |i, cx| i.pick_all(cx));
            window.focus(&field.input.focus_handle(cx));
        }
    }

    fn new_field(&self, of: Of, now: String, window: &mut Window, cx: &mut Context<Self>) -> Field {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            let (letters, row) = if matches!(of, Of::Comp(_)) { (13., 18.) } else { (13., 19.) };
            input.set_letters(letters, row);
            input.set_max_lines(if matches!(of, Of::Words(_)) { 6 } else { 1 }, cx);
            if matches!(of, Of::Second(_)) {
                input.set_placeholder("Second line", cx);
            }
            input.set_text(now.clone(), cx);
            input
        });
        let own = of.clone();
        let heard = cx.subscribe(&input, move |this, input, e: &TextInputEvent, cx| match e {
            TextInputEvent::Changed => {
                // A name is seen in many places; it changes when it is done.
                let text = own.command(input.read(cx).text());
                match text.filter(|_| !matches!(own, Of::Comp(_))) {
                    Some(text) => this.try_it(text, true, cx),
                    None => _ = this.take_back(cx),
                }
            }
            TextInputEvent::Submit(_) => {
                this.written(cx);
                cx.emit(SettingsEvent::Keys);
            }
            TextInputEvent::PasteImage { .. } => {}
        });
        let handle = input.focus_handle(cx);
        let left = cx.on_blur(&handle, window, |this, _, cx| this.written(cx));
        Field { of, input, was: now, _watch: [heard, left] }
    }

    pub(super) fn field(&self, of: &Of) -> Option<Entity<TextInput>> {
        self.fields.iter().find(|f| f.of == *of).map(|f| f.input.clone())
    }

    /// What was written is put into the video.
    pub(super) fn written(&mut self, cx: &mut Context<Self>) {
        for i in 0..self.fields.len() {
            let field = &mut self.fields[i];
            let text = field.input.read(cx).text().to_string();
            if text == field.was {
                continue;
            }
            match field.of.command(&text) {
                Some(command) => {
                    field.was = text;
                    self.run(&command, cx);
                }
                None => {
                    let was = field.was.clone();
                    field.input.update(cx, |i, cx| i.set_text(was, cx));
                    self.take_back(cx);
                }
            }
        }
    }

    /// Escape in a field: the words stay as they were.
    pub(super) fn give_up_words(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let there = |f: &&Field| f.input.focus_handle(cx).is_focused(window);
        let Some(field) = self.fields.iter().find(there) else { return false };
        let was = field.was.clone();
        field.input.clone().update(cx, |i, cx| {
            if i.text() != was {
                i.set_text(was, cx);
            }
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use bhippi_video::{NoWorld, Rate, run};

    use super::*;

    #[test]
    fn words_are_read_and_written() {
        let empty = Arc::new(Video::new("t", [1920, 1080], Rate::USUAL));
        let then = |v: &Arc<Video>, text: &str| run(v, &NoWorld, text).unwrap().video;
        let v = then(&empty, "title_add \"Dusk\" id=t at=0 length=2s\ncomp_make name=One clip=t");
        let comp = Of::Comp(v.comps[0].id.clone());
        let (words, second) = (Of::Words("t".into()), Of::Second("t".into()));
        assert_eq!(words.read(&v).as_deref(), Some("Dusk"));
        assert_eq!((second.read(&v).as_deref(), comp.read(&v).as_deref()), (Some(""), Some("One")));
        // A clip in a comp is written there.
        let home = |text: String| format!("{text} in=one");
        let said = "Night \"camp\"\nby the lake";
        let v = then(&v, &home(words.command(said).unwrap()));
        assert_eq!(words.read(&v).as_deref(), Some(said));
        let v = then(&v, &home(second.command("this spring ").unwrap()));
        assert_eq!(second.read(&v).as_deref(), Some("this spring"));
        let v = then(&v, &home(second.command("").unwrap()));
        assert_eq!(second.read(&v).as_deref(), Some(""));
        let v = then(&v, &comp.command(" Two ").unwrap());
        assert_eq!(comp.read(&v).as_deref(), Some("Two"));
    }

    #[test]
    fn nothing_is_left_without_words() {
        assert_eq!(Of::Words("t".into()).command("  "), None);
        assert_eq!(Of::Comp("one".into()).command(""), None);
        assert!(Of::Second("t".into()).command("").is_some());
    }
}
