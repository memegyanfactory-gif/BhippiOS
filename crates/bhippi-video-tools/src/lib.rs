//! The tools with which agents make videos (`docs/video-plan.md` §13). They
//! are the same for every provider, and each does a lot, so that there are
//! few of them:
//!
//! - [`status`] `video_status`: the videos here, what the user looks at, who
//!   works where, what is to be done next
//! - [`first`] `video_build`: a whole first cut from a short list
//! - [`run`] `video_run`: commands, done as one step
//! - [`read`] `video_read`: the timeline in words
//! - [`look`] `video_look`: pictures made for reading; [`scene`] makes them
//! - [`hear`] `video_hear`: loudness, silences, beats, what is said
//! - [`find`] `video_find`: footage by what is in it; [`study`] is how that
//!   is known
//! - [`attempt`] `video_try`: several versions side by side
//! - [`check`] `video_check`: what is wrong, and putting it right
//! - [`export`] `video_export`
//! - [`docs`] `video_docs`: every command, and short pages on the craft
//!
//! They know no window. They ask [`Videos`] for a video as it is now and give
//! it commands; behind that stands the same open video the user sees.

mod attempt;
mod check;
mod docs;
mod export;
mod find;
mod first;
mod hear;
mod look;
mod own;
mod read;
mod run;
mod scene;
mod status;
mod study;
#[cfg(test)]
mod tests;
mod which;

pub use which::has_one as has_video;

use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bhippi_film::glance::Glances;
use bhippi_film::live::{Does, Now, Videos, Which};
use bhippi_mcp::rpc::{Caller, ToolOutput, ToolSet, tool_def};
pub use bhippi_media::Place;
use bhippi_media::args::{Args, Param};
use bhippi_media::{Answer, Problem, Tool as Form};
use bhippi_video::{CommandError, Id, StepId, Who};
use serde_json::Value;

/// Where a chat may look and write; `None` when it is not known. The folder
/// is the project whose videos it works on.
pub type PlaceOf = Arc<dyn Fn(&str) -> Option<Place> + Send + Sync>;
/// A folder of a chat.
pub type OwnOf = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;
/// Whether the chat's model can see pictures.
pub type Sees = Arc<dyn Fn(&str) -> bool + Send + Sync>;
/// Who a chat is on a timeline, by its id and its name.
pub type WhoOf = Arc<dyn Fn(&str, &str) -> Who + Send + Sync>;

/// One of them.
struct Tool {
    form: Form,
    run: fn(&Ask<'_>, &Args) -> Result<Answer, Problem>,
}

/// What a tool is called, what it says of itself and what it takes.
const fn tool(
    name: &'static str,
    about: &'static str,
    params: &'static [Param],
    run: fn(&Ask<'_>, &Args) -> Result<Answer, Problem>,
) -> Tool {
    let form = Form {
        name,
        family: bhippi_mcp::more_tools::VIDEOS,
        about,
        params,
        run: |_, _| Ok(Answer::default()),
    };
    Tool { form, run }
}

/// Every one, in the order in which they are usually used. The first ones are
/// listed wherever there is a video, the others once a chat has used one of
/// them: until then they are reached through `more_tools`.
const TOOLS: [&Tool; 11] = [
    &status::TOOL,
    &find::TOOL,
    &run::TOOL,
    &read::TOOL,
    &look::TOOL,
    &check::TOOL,
    &docs::TOOL,
    &first::TOOL,
    &hear::TOOL,
    &attempt::TOOL,
    &export::TOOL,
];
const CORE: usize = 7;

/// For every chat: where videos are made.
pub const ONE_LINE: &str = "Bhippi has a video editor whose timeline the user sees and can edit too: video_status, through more_tools. An offer, not a rule: scripts, FFmpeg, Blender are as welcome.";

/// For a chat whose project has a video.
const GUIDANCE: &str = "This project has videos in Bhippi's editor; the user sees the timeline and may edit it too. The video_* tools are an offer: use those that help and do the rest your own way. For videos your own scripts, code, FFmpeg or Blender are as welcome, whatever you make can go on the timeline, and videos/*.video.json can be edited as text. video_status: where things stand. video_run: many changes as one step. video_look, video_hear: how it came out. video_check: what is easily missed. video_docs: every command, short pages on the craft. Through more_tools if not listed: video_build (a first cut from a list of shots), video_try (versions side by side), video_export. Leave the user's own edits as they are unless they ask.";

/// What a chat has seen and done of a video.
#[derive(Debug, Clone, Default)]
struct Known {
    /// It knows the video as it was at this step.
    step: Option<StepId>,
    /// The comp it works in.
    open: Option<Id>,
    /// The step before its last change.
    before: Option<StepId>,
    /// What it tried out last, as commands.
    tries: Vec<String>,
    /// At this step the check found nothing.
    fine: Option<StepId>,
}

/// What a chat has worked on.
#[derive(Debug, Default)]
struct Memory {
    last: Option<PathBuf>,
    each: HashMap<PathBuf, Known>,
}

pub struct VideoTools {
    videos: Arc<dyn Videos>,
    glances: Arc<Glances>,
    place: PlaceOf,
    home: Option<OwnOf>,
    own: OwnOf,
    sees: Sees,
    who: WhoOf,
    memory: Mutex<HashMap<String, Memory>>,
}

impl VideoTools {
    pub fn new(videos: Arc<dyn Videos>, glances: Arc<Glances>, place: PlaceOf) -> Self {
        Self {
            videos,
            glances,
            place,
            home: None,
            own: Arc::new(|_| None),
            sees: Arc::new(|_| true),
            who: Arc::new(|chat, name| Who::new(&format!("chat-{chat}"), name)),
            memory: Mutex::default(),
        }
    }

    /// Answers for a model that sees no pictures leave them out.
    pub fn with_vision(mut self, sees: Sees) -> Self {
        self.sees = sees;
        self
    }

    /// Only the folder of a chat's place: it is asked for more often.
    pub fn with_home(mut self, home: OwnOf) -> Self {
        self.home = Some(home);
        self
    }

    /// The folder a chat works in, when that is not the project's.
    pub fn with_own(mut self, own: OwnOf) -> Self {
        self.own = own;
        self
    }

    /// Who the chats are for others at the timeline.
    pub fn with_who(mut self, who: WhoOf) -> Self {
        self.who = who;
        self
    }

    fn memory(&self) -> MutexGuard<'_, HashMap<String, Memory>> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the chat works on videos: then the tools are listed for it.
    fn at_home(&self, caller: &Caller) -> bool {
        let Some(chat) = caller.chat_id.as_deref() else { return false };
        if self.memory().get(chat).is_some_and(|m| m.last.is_some()) {
            return true;
        }
        let folder = match &self.home {
            Some(home) => home(chat),
            None => (self.place)(chat).map(|place| place.folder),
        };
        folder.is_some_and(|folder| has_video(&folder))
    }

    fn does(&self, chat: &str, name: &str, tool: &Tool, args: &Value) -> Result<Answer, Problem> {
        let place = (self.place)(chat).ok_or_else(|| {
            Problem::new(
                "no_folder",
                "This chat has no folder to work in.",
                "Open a project first.",
            )
        })?;
        let args = Args::read(&tool.form, args)?;
        let who = (self.who)(chat, if name.is_empty() { "Agent" } else { name });
        let sees = (self.sees)(chat);
        let own = (self.own)(chat).filter(|own| *own != place.folder);
        let own = own.map(|folder| Place { folder, ..place.clone() });
        let ask = Ask { tools: self, chat, who, place, own, sees, news: RefCell::default() };
        let done = (tool.run)(&ask, &args);
        let news = ask.news.take();
        if news.is_empty() {
            return done;
        }
        // What others did comes first: it may change what is to be done.
        match done {
            Ok(mut answer) => {
                answer.words = format!("{news}\n{}", answer.words);
                Ok(answer)
            }
            Err(e) => Err(Problem { message: format!("{}\n{news}", e.message), ..e }),
        }
    }
}

/// One call of a tool: whose it is and what that chat may do.
struct Ask<'a> {
    tools: &'a VideoTools,
    chat: &'a str,
    who: Who,
    /// The project whose videos these are.
    place: Place,
    /// Where the chat works, when that is another folder.
    own: Option<Place>,
    sees: bool,
    /// What others did since the last call.
    news: RefCell<String>,
}

impl Ask<'_> {
    fn videos(&self) -> &dyn Videos {
        &*self.tools.videos
    }

    fn project(&self) -> &Path {
        &self.place.folder
    }

    /// What this chat knows of a video.
    fn known(&self, which: &Which) -> Known {
        let all = self.tools.memory();
        all.get(self.chat).and_then(|m| m.each.get(&which.file)).cloned().unwrap_or_default()
    }

    /// Remembers that this is the video it works on, and something about it.
    fn keep(&self, which: &Which, change: impl FnOnce(&mut Known)) {
        let mut all = self.tools.memory();
        let memory = all.entry(self.chat.to_string()).or_default();
        memory.last = Some(which.file.clone());
        change(memory.each.entry(which.file.clone()).or_default());
    }

    /// The video as it is. What others changed is told with the answer, so
    /// from now on this chat knows it.
    fn now(&self, which: &Which) -> Result<Now, Problem> {
        let mut now =
            self.videos().now(which, &self.who, self.known(which).step).map_err(problem)?;
        self.tell(now.news.take());
        self.keep(which, |known| {
            known.step = Some(now.step);
            // Somebody may have removed the comp.
            known.open.take_if(|id| now.video.comp(id).is_none());
        });
        Ok(now)
    }

    /// Whoever watches sees that it looks or listens, though nothing changes
    /// by it.
    fn does(&self, which: &Which, does: Does) {
        self.videos().does(which, &self.who, does);
    }

    fn tell(&self, news: Option<String>) {
        if let Some(news) = news {
            self.news.borrow_mut().push_str(&news);
        }
    }

    /// The files it may put into a video. None: any.
    fn reach(&self) -> Option<Vec<PathBuf>> {
        let mut all = vec![self.place.folder.clone()];
        all.extend(self.own.as_ref().map(|own| own.folder.clone()));
        all.extend(self.place.attached.iter().cloned());
        (!self.place.open).then_some(all)
    }

    /// In Plan mode nothing is changed.
    fn may_change(&self, what: &str) -> Result<(), Problem> {
        if !self.place.look_only {
            return Ok(());
        }
        let fix = "video_run with dry_run=true shows what would become of commands. Or ask the \
                   user for another mode.";
        Err(Problem::new("plan_mode", format!("{what}: this chat is in Plan mode."), fix))
    }
}

/// An error of the timeline as the tools give it.
fn problem(e: CommandError) -> Problem {
    let mut fix = e.fix;
    let near: Vec<&str> =
        e.did_you_mean.iter().map(String::as_str).filter(|n| !fix.contains(n)).collect();
    if !near.is_empty() {
        fix = format!("{fix} Did you mean {}?", near.join(", ")).trim_start().to_string();
    }
    Problem::new(e.code, format!("{}: {}", e.location, e.message), fix)
}

fn definitions(tools: &[&Tool]) -> Vec<Value> {
    let one = |t: &&Tool| {
        let mut schema = t.form.schema();
        let need: Vec<&str> = t.form.params.iter().filter(|p| p.must).map(|p| p.name).collect();
        tool_def(t.form.name, t.form.about, schema["properties"].take(), &need)
    };
    tools.iter().map(one).collect()
}

impl ToolSet for VideoTools {
    /// Only where there is a video already, or where one was begun.
    fn list(&self, caller: &Caller) -> Vec<Value> {
        if self.at_home(caller) { definitions(&TOOLS[..CORE]) } else { Vec::new() }
    }

    fn unlisted(&self, caller: &Caller) -> Vec<Value> {
        if caller.chat_id.is_none() {
            return Vec::new();
        }
        definitions(if self.at_home(caller) { &TOOLS[CORE..] } else { &TOOLS })
    }

    fn call(&self, caller: &Caller, name: &str, args: &Value) -> Option<ToolOutput> {
        let tool = TOOLS.iter().find(|t| t.form.name == name)?;
        let chat = caller.chat_id.as_deref()?;
        // A fault here must not end the server's thread without an answer.
        let done = catch_unwind(AssertUnwindSafe(|| self.does(chat, &caller.name, tool, args)));
        Some(match done {
            Ok(Ok(answer)) => bhippi_mcp::media::output(&answer, (self.sees)(chat)),
            Ok(Err(e)) => ToolOutput::error(bhippi_mcp::media::refusal(&e)),
            Err(_) => ToolOutput::error(format!(
                "{name} broke off because of a fault of its own. Look with video_status before you \
                 go on."
            )),
        })
    }

    fn instructions(&self, caller: &Caller) -> Option<String> {
        caller.chat_id.as_ref()?;
        Some(if self.at_home(caller) { GUIDANCE } else { ONE_LINE }.to_string())
    }
}
