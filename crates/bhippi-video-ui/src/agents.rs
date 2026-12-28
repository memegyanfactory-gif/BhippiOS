//! Agents at the videos of the app (`docs/video-plan.md` §13.10). They ask
//! from threads of their own ([`bhippi_film::live::Videos`]); what they ask is
//! done on the app's own thread, with the same open videos the panes show. So
//! there is one history for everybody, and what an agent does is on the
//! screen at once. It works as well while no pane shows the video.

use std::collections::HashSet;
use std::io::{BufReader, stdin, stdout};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use async_channel::Sender;
use bhippi_film::export::{Export, Wish};
use bhippi_film::glance::Glances;
use bhippi_film::host::Program;
pub use bhippi_film::live::Videos;
use bhippi_film::live::{Does, Now, Order, Ran, Undone, Which};
use bhippi_video::{CommandError, Rate, StepId, Who};
use gpui::{App, AsyncApp, Entity, Global, Task};

mod here;
pub mod play;

use crate::cut::{Cut, CutEvent};
use crate::stage::limit;
use crate::{copies, exports};
pub use here::here;
pub(crate) use here::{Stands, comes, moved, on_card, watch_here, works_at};

/// How the program is told to look at a video for an agent.
pub(crate) const LOOK: &str = "--video-look";
/// So long an agent waits for an answer.
const WAITS: Duration = Duration::from_secs(25);
/// So long a video stays open after an agent asked for it last, and so often
/// that is looked at.
const STAYS: Duration = Duration::from_secs(8 * 60);
const TIDIES: Duration = Duration::from_secs(60);

type Said<T> = Result<T, CommandError>;
type Job = Box<dyn FnOnce(&mut App) + Send>;

fn trouble(code: &'static str, message: impl Into<String>, fix: &str) -> CommandError {
    CommandError {
        code,
        location: "the video".into(),
        message: message.into(),
        did_you_mean: Vec::new(),
        fix: fix.into(),
    }
}

fn closes() -> CommandError {
    trouble("closing", "Bhippi is closing.", "The video is kept. Go on when Bhippi runs again.")
}

/// What an agent waits for.
struct Reply<T>(mpsc::Sender<Said<T>>);

impl<T> Reply<T> {
    fn send(self, said: Said<T>) {
        // Nobody waits any more: then nobody has to know.
        let _ = self.0.send(said);
    }
}

/// The way from the agents' threads to the app's.
struct Live {
    to: Sender<Job>,
}

/// The videos agents work on stay open a while.
#[derive(Default)]
struct Held {
    cuts: Vec<(Entity<Cut>, Instant)>,
    tidies: Option<Task<()>>,
}

impl Global for Held {}

/// The videos of this app, for agents. To be asked for once, when the app
/// begins.
pub fn videos(cx: &mut App) -> Arc<dyn Videos> {
    let (to, jobs) = async_channel::unbounded::<Job>();
    cx.spawn(async move |cx| {
        while let Ok(job) = jobs.recv().await {
            if cx.update(job).is_err() {
                return;
            }
        }
    })
    .detach();
    Arc::new(Live { to })
}

/// One process that makes pictures and sound of videos, for all agents.
pub fn glances() -> Arc<Glances> {
    static ONE: OnceLock<Arc<Glances>> = OnceLock::new();
    let make = || {
        let program = Program {
            exe: std::env::current_exe().unwrap_or_default(),
            args: vec![LOOK.into()],
            env: Vec::new(),
            limit: Some(limit()),
            quiet: true,
        };
        Arc::new(Glances::new(program))
    };
    ONE.get_or_init(make).clone()
}

/// This process makes them, until nobody speaks to it any more.
pub(crate) fn look() {
    bhippi_film::glance::serve(BufReader::new(stdin()), stdout());
}

/// Who a chat is at the videos. One that was sent out names the chat that
/// leads it, too.
pub fn who(chat: &str, lead: &str, name: &str) -> Who {
    let key = if chat == lead { format!("chat-{chat}") } else { format!("chat-{lead}/{chat}") };
    Who::new(&key, name)
}

/// The chat behind it, when it is one.
pub fn chat_of(who: &Who) -> Option<&str> {
    let of = who.key.strip_prefix("chat-")?;
    Some(of.rsplit_once('/').map_or(of, |(_, own)| own))
}

type Watch = Rc<dyn Fn(&Who, &Path, &mut App)>;

#[derive(Default)]
struct Watched(Option<Watch>);

impl Global for Watched {}

/// `then` hears who is at which video, whenever an agent asks for one or
/// changes it.
pub fn watch(then: impl Fn(&Who, &Path, &mut App) + 'static, cx: &mut App) {
    cx.default_global::<Watched>().0 = Some(Rc::new(then));
}

fn is_at(who: &Who, which: &Path, cx: &mut App) {
    comes(who, which, cx);
    if let Some(then) = cx.default_global::<Watched>().0.clone() {
        then(who, which, cx);
    }
}

/// This chat does nothing more for now: it works on no video any longer.
/// Those it sent out go on.
pub fn rest(chat: &str, cx: &mut App) {
    here::leaves(chat, cx);
    for cut in Cut::all(cx) {
        let works = cut.read(cx).works();
        let of: Vec<Who> =
            works.iter().filter(|w| chat_of(&w.who) == Some(chat)).map(|w| w.who.clone()).collect();
        for who in of {
            cut.update(cx, |cut, cx| cut.works_on(&who, None, cx));
        }
    }
}

/// It stays open for whoever asked for it.
fn hold(cut: &Entity<Cut>, cx: &mut App) {
    let held = cx.default_global::<Held>();
    match held.cuts.iter_mut().find(|(c, _)| c == cut) {
        Some((_, since)) => *since = Instant::now(),
        None => held.cuts.push((cut.clone(), Instant::now())),
    }
    if held.tidies.is_some() {
        return;
    }
    let tidies = cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(TIDIES).await;
            let more = cx.update(|cx| {
                let held = cx.default_global::<Held>();
                held.cuts.retain(|(_, since)| since.elapsed() < STAYS);
                if held.cuts.is_empty() {
                    held.tidies = None;
                }
                !held.cuts.is_empty()
            });
            if !more.unwrap_or(false) {
                return;
            }
        }
    });
    cx.default_global::<Held>().tidies = Some(tidies);
}

impl Live {
    /// Does something on the app's thread and waits for what comes of it.
    fn ask<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut App, Reply<T>) + Send + 'static,
    ) -> Said<T> {
        let (tell, said) = mpsc::channel();
        self.to
            .try_send(Box::new(move |cx: &mut App| job(cx, Reply(tell))))
            .map_err(|_| closes())?;
        said.recv_timeout(WAITS).unwrap_or_else(|why| {
            Err(match why {
                mpsc::RecvTimeoutError::Disconnected => closes(),
                mpsc::RecvTimeoutError::Timeout => trouble(
                    "slow",
                    "Bhippi did not answer in time. What was asked for may still be done.",
                    "Look with video_status before you do it once more.",
                ),
            })
        })
    }

    /// The same with this video, as soon as it is open.
    fn with<T: Send + 'static>(
        &self,
        which: &Which,
        job: impl FnOnce(Entity<Cut>, &mut App, Reply<T>) + Send + 'static,
    ) -> Said<T> {
        let which = which.clone();
        self.ask(move |cx, reply| {
            let there = Cut::there(&which.file, cx);
            if there.is_none() && !which.file.is_file() {
                let message = format!("There is no video {}.", which.file.display());
                let fix = "video_status names those there are.";
                return reply.send(Err(trouble("not_found", message, fix)));
            }
            let cut =
                there.unwrap_or_else(|| Cut::open(&which.file, copies::folder(&which.project), cx));
            hold(&cut, cx);
            cx.spawn(async move |cx| {
                if let Err(why) = opened(&cut, cx).await {
                    return reply.send(Err(why));
                }
                // When the app closes nobody is told, and whoever asked
                // hears that.
                let _ = cx.update(|cx| job(cut, cx, reply));
            })
            .detach();
        })
    }
}

/// Waits until it is open, or says why it cannot be opened.
async fn opened(cut: &Entity<Cut>, cx: &mut AsyncApp) -> Said<()> {
    let (tell, told) = async_channel::bounded::<()>(1);
    let opens = cx.update(|cx| {
        let open = cut.read(cx).is_open() || cut.read(cx).shut().is_some();
        (!open).then(|| {
            cx.subscribe(cut, move |_, e: &CutEvent, _| {
                if matches!(e, CutEvent::Open) {
                    let _ = tell.try_send(());
                }
            })
        })
    });
    if opens.map_err(|_| closes())?.is_some() {
        let _ = told.recv().await;
    }
    let shut = cut.read_with(cx, |cut, _| cut.shut().map(|why| why.to_string()));
    match shut.map_err(|_| closes())? {
        Some(why) => {
            let message = format!("The video cannot be opened: {why}");
            Err(trouble("not_open", message, "video_status names the others there are."))
        }
        None => Ok(()),
    }
}

/// What comes next on the way to doing somebody's commands.
enum Next {
    /// These files have to be known first.
    Look(Vec<PathBuf>, Task<Vec<(PathBuf, String)>>),
    Done(Box<Said<Ran>>),
}

/// Looks into the files the commands name, as often as new ones come up, and
/// does them.
async fn serve(cut: &Entity<Cut>, order: &Order, cx: &mut AsyncApp) -> Said<Ran> {
    let mut known: HashSet<PathBuf> = HashSet::new();
    loop {
        let next = cx.update(|cx| {
            let sees = Cut::sees(cut, cx);
            cut.update(cx, |cut, cx| {
                let files = cut.to_know(order, sees.as_ref(), &known);
                if files.is_empty() {
                    return Next::Done(Box::new(cut.serve(order, sees.as_ref(), &known, cx)));
                }
                Next::Look(files.clone(), cut.know(files, cx))
            })
        });
        match next.map_err(|_| closes())? {
            Next::Done(done) => return *done,
            Next::Look(files, look) => {
                if let Some((path, why)) = look.await.into_iter().next() {
                    let message = format!("{} cannot be used: {why}", path.display());
                    let fix = "Nothing was done. Use another file, or make it anew.";
                    return Err(trouble("broken_file", message, fix));
                }
                known.extend(files);
            }
        }
    }
}

impl Videos for Live {
    fn shown(&self, project: &Path) -> Vec<PathBuf> {
        let project = project.to_path_buf();
        let shown = self.ask(move |cx, reply| {
            let mut all = Vec::new();
            for cut in Cut::all(cx) {
                if cut.read(cx).path().starts_with(&project) && Cut::sees(&cut, cx).is_some() {
                    all.push(cut.read(cx).path().to_path_buf());
                }
            }
            reply.send(Ok(all));
        });
        shown.unwrap_or_default()
    }

    fn now(&self, which: &Which, who: &Who, knows: Option<StepId>) -> Said<Now> {
        let who = who.clone();
        self.with(which, move |cut, cx, reply| {
            is_at(&who, cut.read(cx).path().to_path_buf().as_path(), cx);
            let told = Cut::told(&cut, cx);
            let news = cut.update(cx, |cut, _| cut.news(&who, knows));
            reply.send(told.map(|now| Now { news, ..now }));
        })
    }

    fn make(
        &self,
        project: &Path,
        folder: &Path,
        name: &str,
        size: [u32; 2],
        rate: Rate,
    ) -> Said<PathBuf> {
        let (copies, folder, name) =
            (copies::folder(project), folder.to_path_buf(), name.to_string());
        self.ask(move |cx, reply| {
            let made = Cut::make(&folder, &name, (size, rate), copies, cx);
            reply.send(match made {
                Ok(cut) => {
                    hold(&cut, cx);
                    Ok(cut.read(cx).path().to_path_buf())
                }
                Err(why) => Err(trouble("cannot_make", why, "Nothing was done.")),
            });
        })
    }

    fn run(&self, which: &Which, order: &Order) -> Said<Ran> {
        let order = order.clone();
        self.with(which, move |cut, cx, reply| {
            cx.spawn(async move |cx| reply.send(serve(&cut, &order, cx).await)).detach();
        })
    }

    fn does(&self, which: &Which, who: &Who, does: Does) {
        let (file, who) = (which.file.clone(), who.clone());
        // Whoever does not have it open does not watch either.
        let _ = self.to.try_send(Box::new(move |cx: &mut App| {
            if let Some(cut) = Cut::there(&file, cx) {
                cut.update(cx, |cut, cx| cut.does(&who, does, cx));
            }
        }));
    }

    fn undo(&self, which: &Which, who: &Who, steps: usize) -> Said<Undone> {
        let who = who.clone();
        self.with(which, move |cut, cx, reply| {
            reply.send(cut.update(cx, |cut, cx| cut.take_back(&who, steps, cx)));
        })
    }

    fn since(&self, which: &Which, step: StepId) -> Said<String> {
        self.with(which, move |cut, cx, reply| {
            reply.send(cut.update(cx, |cut, _| cut.since(step)));
        })
    }

    fn at(&self, which: &Which, step: StepId) -> Said<Arc<bhippi_video::Video>> {
        self.with(which, move |cut, cx, reply| {
            let then = cut.update(cx, |cut, _| cut.at(step));
            let message = format!("Step {step} is not known any more.");
            let fix = "Look at it as it is now.";
            reply.send(then.ok_or_else(|| trouble("not_found", message, fix)));
        })
    }

    fn works(&self, which: &Which, who: &Who, on: Option<&str>) -> Said<()> {
        let (who, on) = (who.clone(), on.map(str::to_string));
        self.with(which, move |cut, cx, reply| {
            if on.is_some() {
                is_at(&who, cut.read(cx).path().to_path_buf().as_path(), cx);
            }
            cut.update(cx, |cut, cx| cut.works_on(&who, on.as_deref(), cx));
            reply.send(Ok(()));
        })
    }

    fn export(&self, which: &Which, sizes: &[[u32; 2]], wish: &Wish) -> Said<u64> {
        let (sizes, wish) = (sizes.to_vec(), wish.clone());
        self.with(which, move |cut, cx, reply| {
            cx.spawn(async move |cx| {
                // The first time it takes a moment to find out.
                let offers = match exports::can() {
                    Some(offers) => offers,
                    None => exports::find_out().await,
                };
                if !offers.iter().any(|o| o.format == wish.format) {
                    let here: Vec<&str> = offers.iter().map(|o| o.format.name()).collect();
                    let message = format!("This PC cannot make {}.", wish.format.name());
                    let fix = format!("It can make {}.", here.join(", "));
                    return reply.send(Err(trouble("cannot_make", message, &fix)));
                }
                let begun = cut.read_with(cx, |cut, _| exports::begin(cut, &sizes, &wish));
                reply.send(begun.map_err(|_| closes()));
            })
            .detach();
        })
    }

    fn exports(&self, which: &Which) -> Vec<Export> {
        exports::of(&which.file).into_iter().map(|job| job.one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_is_known_by_its_own_number() {
        let lead = who("12", "12", "Mercury");
        let sent = who("15", "12", "Venus");
        assert_eq!((&*lead.key, &*sent.key), ("chat-12", "chat-12/15"));
        // When the one that leads is done, those it sent out are not.
        assert_eq!((chat_of(&lead), chat_of(&sent)), (Some("12"), Some("15")));
        assert_eq!(chat_of(&Who::you()), None);
    }
}
