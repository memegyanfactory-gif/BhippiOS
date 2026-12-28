//! How each kind of file is made, from its first picture to its name.

use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};

use bhippi_geom::CommandError;
use gif::EncodingError;

use super::belt::{Drawn, Form, Lane, Steps};
use super::check::{self, Fields, Opened, Wanted};
use super::coder::Wish;
use super::film::{Film, join};
use super::gif::{Gif, Palette, SAMPLES};
use super::mp4::PACKET;
use super::other::{self, Pipe};
use super::run::{By, Done, Job, Run, Sound};
use super::stop::{Stop, cannot, unwritten};
use super::voice::Voice;
use super::wave::Wave;
use super::{Format, Quality, Subtitles, png, words};
use crate::reader::trouble;

/// What there is to do for a file.
pub enum Work {
    /// Pictures in pieces, and sound beside them.
    Film(Film),
    /// Everything goes to FFmpeg.
    Ffmpeg,
    /// With the colours it will have, once they are known.
    Gif(Option<Palette>),
    Pictures,
    Wave,
    /// Packed sound without pictures.
    Packets,
}

impl Work {
    /// The pictures that have to be drawn for it.
    pub fn pictures(&self, job: &Job) -> Vec<u32> {
        match self {
            Self::Film(film) => film.pictures(),
            _ => (0..job.count).collect(),
        }
    }
}

/// What came out.
#[derive(Default)]
struct Made {
    bytes: u64,
    by: String,
    chip: bool,
    kept: [u32; 2],
}

/// So many pictures between the first and the last one are looked at again in
/// a finished film.
const BETWEEN: usize = 3;

type Next<'a> = &'a dyn Fn() -> Option<Drawn>;

impl Run<'_> {
    /// Looks at everything a file needs, before anything is made.
    pub fn work(&self, job: &mut Job) -> Result<Work, Stop> {
        let format = job.file.format;
        if format.has_sound() && self.heard(&Sound::of(job))?.is_none() && job.count == 0 {
            return Err(silent(job).into());
        }
        if job.count == 0 {
            return Ok(match (job.by(), format) {
                (By::Ffmpeg, _) => Work::Ffmpeg,
                (_, Format::M4a) => Work::Packets,
                _ => Work::Wave,
            });
        }
        let cut = self.cut(job)?;
        let wish = Wish { size: job.size, rate: job.rate, bits: job.bits.picture };
        let film = |by: &By| match by {
            By::Coder(way) => Some(Film::new(way.clone(), wish, &cut, &self.pieces)),
            _ => None,
        };
        // Another encoder may have made all of it before.
        let there = |f: &Film| f.heads.iter().all(Option::is_some);
        let found =
            job.by.iter().enumerate().find_map(|(i, by)| Some((i, film(by).filter(there)?)));
        if let Some((i, found)) = found {
            job.by.drain(..i);
            return Ok(Work::Film(found));
        }
        Ok(match (job.by(), format) {
            (By::Ffmpeg, _) => Work::Ffmpeg,
            (_, Format::Gif) => Work::Gif(None),
            (_, Format::Png | Format::Jpeg) => Work::Pictures,
            (by, _) => film(by).map_or(Work::Wave, Work::Film),
        })
    }

    /// GIFs have to know their colours before the first picture.
    pub fn palettes(&self, all: &mut [(Job, Result<Work, Stop>)], steps: Steps) {
        let gifs = all.iter_mut().filter(|(_, w)| matches!(w, Ok(Work::Gif(None))));
        let gifs: Vec<_> = gifs.collect();
        let lane = |job: &Job| {
            let n = SAMPLES.min(job.count);
            let all = (0..n).map(|i| (u64::from(i) * u64::from(job.count) / u64::from(n)) as u32);
            Lane { look: job.look, form: Form::Sheet, all: all.collect() }
        };
        let lanes: Vec<Lane> = gifs.iter().map(|(job, _)| lane(job)).collect();
        if lanes.is_empty() {
            return;
        }
        self.drawn(lanes, steps, |belt| {
            std::thread::scope(|s| {
                for (lane, (job, work)) in gifs.into_iter().enumerate() {
                    s.spawn(move || {
                        let mut sheets = Vec::new();
                        while let Some((_, Drawn::Sheet(sheet))) = belt.next(lane) {
                            sheets.push(sheet);
                        }
                        *work = if sheets.len() == SAMPLES.min(job.count) as usize {
                            Ok(Work::Gif(Some(Palette::of(&sheets))))
                        } else {
                            Err(belt.trouble().map_or(Stop::End, Stop::Failed))
                        };
                    });
                }
            });
        });
    }

    /// Makes one file. `next` gives its pictures.
    pub fn file(&self, job: &mut Job, work: Work, next: Next) -> Result<Done, Stop> {
        let made = match work {
            Work::Film(film) => self.film(job, film, next)?,
            Work::Ffmpeg => self.other(job, next)?,
            Work::Gif(palette) => self.gif(job, palette.ok_or(Stop::End)?, next)?,
            Work::Pictures => self.pictures(job, next)?,
            Work::Wave => {
                let voice = self.voice(&Sound::of(job))?.ok_or_else(|| silent(job))?;
                let far = |part| self.count.part(job.i, part);
                let bytes = self.wave(&voice, job.file.format == Format::Wav, &job.path, &far)?;
                check::heard(&job.path, job.length, 0)?;
                Made { bytes, ..Made::default() }
            }
            Work::Packets => {
                let far = |part| self.count.part(job.i, part);
                let sound = self.packets(&Sound::of(job), &far)?.ok_or_else(|| silent(job))?;
                let file = join(None, Some(&*sound), job.most(), &self.pieces, &job.path)?;
                safe(&file.file, &job.path)?;
                check::heard(&job.path, job.length, PACKET)?;
                Made { bytes: file.bytes, ..Made::default() }
            }
        };
        self.finish(job, made)
    }

    fn film(&self, job: &Job, mut film: Film, next: Next) -> Result<Made, Stop> {
        let kept = film.heads.iter().flatten().count();
        film.pack(&self.known, &self.pieces, || match next()? {
            Drawn::Nv12(picture) => Some(picture),
            _ => None,
        })?;
        let sound = self.packets(&Sound::of(job), &|_| {})?;
        let case = job.file.format.case();
        // It is an MP4 first, whatever there will be around it.
        let first = case.map(|_| Temp(self.pieces.beside(&format!("film-{}", job.i))));
        let path = first.as_ref().map_or(&job.path, |t| &t.0);
        if first.is_some() {
            self.pieces.ready().map_err(|e| unwritten(path, &e))?;
        }
        let file = join(Some(&film), sound.as_deref(), job.most(), &self.pieces, path)?;
        let mut some = film.some(BETWEEN);
        let before = film.was_right(&self.pieces);
        if before {
            some.truncate(1);
        }
        let wanted = wanted(job, some, sound.is_some());
        let there = check::lists(path, &wanted).and_then(|()| Opened::new(path, &wanted, true));
        let right = meanwhile(&file.file, path, || there?.look(&wanted))?;
        if let Err(e) = right {
            // Nobody knows which one is wrong. From this encoder there is
            // nothing better to come, unless they were old ones.
            film.forget(&self.pieces);
            return Err(if kept > 0 { Stop::Again } else { Stop::Refused(e.message) });
        }
        if !before {
            film.is_right(&self.pieces);
        }
        let kept = [kept, film.heads.len()].map(|n| n as u32);
        let mut bytes = file.bytes;
        if let Some(case) = case {
            drop(file);
            other::cased(path, &job.path, case, &|| self.gate.stopped())?;
            bytes = self.written(job, &wanted)?;
        }
        Ok(Made { bytes, by: film.way.by, chip: film.way.chip, kept })
    }

    /// Looks at a film somebody else wrote. Says how large it is.
    fn written(&self, job: &Job, wanted: &Wanted) -> Result<u64, Stop> {
        let io = |e: io::Error| unwritten(&job.path, &e);
        let file = File::options().append(true).open(&job.path).map_err(io)?;
        let bytes = file.metadata().map_err(io)?.len();
        if job.most().is_some_and(|m| bytes > m) {
            return Err(Stop::Large(bytes));
        }
        let moves = matches!(job.file.format, Format::Webp | Format::Apng);
        meanwhile(&file, &job.path, || match moves {
            true => check::moving(&job.path, wanted),
            false => Opened::new(&job.path, wanted, false)?.look(wanted),
        })??;
        Ok(bytes)
    }

    fn gif(&self, job: &Job, palette: Palette, next: Next) -> Result<Made, Stop> {
        let odd = |e: EncodingError| match e {
            EncodingError::Io(e) => unwritten(&job.path, &e),
            e => cannot("The GIF cannot be written", &e.to_string()),
        };
        let io = |e: io::Error| unwritten(&job.path, &e);
        let small = match job.file.quality {
            Quality::Small => 4,
            Quality::Under(_) => 3,
            Quality::Good => 2,
            _ => 0,
        };
        let file = BufWriter::with_capacity(1 << 18, File::create(&job.path).map_err(io)?);
        let mut gif = Gif::new(file, job.size, job.rate, palette, small).map_err(odd)?;
        let mut some = Ends(job.count, Vec::new());
        while gif.count < job.count {
            let Some(Drawn::Sheet(sheet)) = next() else { return Err(Stop::End) };
            some.see(gif.count, || Fields::of_sheet(&sheet));
            gif.add(&sheet).map_err(odd)?;
        }
        let bytes = whole(gif.end().map_err(odd)?).map_err(io)?;
        if job.most().is_some_and(|m| bytes > m) {
            return Err(Stop::Large(bytes));
        }
        check::gif(&job.path, &wanted(job, some.1, false))?;
        Ok(Made { bytes, by: "GIF".into(), ..Made::default() })
    }

    fn pictures(&self, job: &Job, next: Next) -> Result<Made, Stop> {
        let mut bytes = 0;
        let mut ends = Ends(job.count, Vec::new());
        let (by, end) =
            if job.file.format == Format::Jpeg { ("JPEG", "jpg") } else { ("PNG", "png") };
        for n in 0..job.count {
            let Some(Drawn::File(file)) = next() else { return Err(Stop::End) };
            let to = job.path.join(png::name(n, job.count, end));
            fs::write(&to, &*file).map_err(|e| unwritten(&to, &e))?;
            bytes += file.len() as u64;
            ends.see(n, || file.clone());
        }
        check::pictures(&job.path, &wanted(job, Vec::new(), false), end, &ends.1)?;
        Ok(Made { bytes, by: by.into(), ..Made::default() })
    }

    /// Writes a WAV file and says how large it is.
    fn wave(&self, voice: &Voice, fine: bool, to: &Path, far: &dyn Fn(f64)) -> Result<u64, Stop> {
        let io = |e: io::Error| unwritten(to, &e);
        let file = BufWriter::with_capacity(1 << 20, File::create(to).map_err(io)?);
        let wave = Wave::new(file, fine, voice.part.length).map_err(io)?;
        let mut wave = wave.ok_or_else(|| {
            let message = "It is too long for a WAV file: they end at 4 GB.";
            trouble("too_long", to, message, "Choose M4A, or export it in parts.")
        })?;
        self.samples(voice, |some, part| {
            far(part);
            wave.add(some).map_err(|e| io(e).into())
        })?;
        Ok(wave.end().and_then(whole).map_err(io)?)
    }

    /// Through FFmpeg, which wants all of the sound before the first picture.
    fn other(&self, job: &Job, next: Next) -> Result<Made, Stop> {
        let far = |part: f64| {
            if job.count == 0 {
                self.count.part(job.i, part / 2.0);
            }
        };
        let voice = self.voice(&Sound::of(job))?;
        let sound = Temp(self.pieces.beside(&format!("sound-{}", job.i)));
        if let Some(voice) = &voice {
            self.pieces.ready().map_err(|e| unwritten(&sound.0, &e))?;
            self.wave(voice, true, &sound.0, &far)?;
        }
        let mut pipe = Pipe::new(
            &other::Wanted {
                format: job.file.format,
                quality: job.file.quality,
                bits: job.bits,
                size: job.size,
                rate: job.rate,
                sound: voice.as_ref().map(|_| &*sound.0),
            },
            &job.path,
        )?;
        let mut some = Ends(job.count, Vec::new());
        for n in 0..job.count {
            let drawn = next().ok_or(Stop::End)?;
            some.see(n, || match &drawn {
                Drawn::Nv12(p) => p.here().map_or(Fields::default(), |p| Fields::of(&p, job.size)),
                Drawn::Sheet(s) => Fields::of_sheet(s),
                Drawn::File(_) => Fields::default(),
            });
            pipe.give(&drawn)?;
        }
        pipe.end(&|| self.gate.stopped())?;
        let by = "FFmpeg".into();
        if job.count > 0 {
            let bytes = self.written(job, &wanted(job, some.1, voice.is_some()))?;
            return Ok(Made { bytes, by, ..Made::default() });
        }
        let io = |e: io::Error| unwritten(&job.path, &e);
        let file = File::options().append(true).open(&job.path).map_err(io)?;
        let bytes = file.metadata().map_err(io)?.len();
        if job.most().is_some_and(|m| bytes > m) {
            return Err(Stop::Large(bytes));
        }
        safe(&file, &job.path)?;
        // They begin and end with packets nobody hears.
        let more = match job.file.format {
            Format::Mp3 | Format::Wma => 6_000,
            Format::M4a | Format::Aac => PACKET * 3,
            _ => 0,
        };
        check::heard(&job.path, job.length, more)?;
        Ok(Made { bytes, by, ..Made::default() })
    }

    /// It gets its name, and its subtitles beside it.
    fn finish(&self, job: &mut Job, made: Made) -> Result<Done, Stop> {
        if self.gate.stopped() {
            return Err(Stop::End);
        }
        let part = job.file.part.unwrap_or([0, self.video.main.end()]);
        let beside = job.count > 0 && job.file.subtitles == Subtitles::Beside;
        let words = beside.then(|| words::beside(&self.video, part)).flatten();
        let io = |e: io::Error| unwritten(&job.file.to, &e);
        let part = job.part.take().ok_or(Stop::End)?;
        let (path, srt) = part.finish(words.as_deref()).map_err(io)?;
        let Made { bytes, by, chip, kept } = made;
        Ok(Done {
            srt,
            seconds: job.seconds(),
            size: job.size,
            pictures: job.count,
            path,
            bytes,
            by,
            chip,
            kept,
        })
    }
}

/// Only then a file may get its name: what is written last is lost first when
/// the PC goes off.
fn safe(file: &File, to: &Path) -> Result<(), Stop> {
    file.sync_all().map_err(|e| unwritten(to, &e).into())
}

/// Nobody can open a file while the disk writes it down, but who has it open
/// already can read it: so it is looked at in the meantime.
fn meanwhile<T>(file: &File, to: &Path, look: impl FnOnce() -> T) -> Result<T, Stop> {
    std::thread::scope(|s| {
        let safe = s.spawn(|| safe(file, to));
        let seen = look();
        safe.join().unwrap_or_else(|e| resume_unwind(e))?;
        Ok(seen)
    })
}

/// Everything goes to the disk, and says how much it is.
fn whole(to: BufWriter<File>) -> io::Result<u64> {
    let file = to.into_inner().map_err(io::IntoInnerError::into_error)?;
    file.sync_all()?;
    Ok(file.metadata()?.len())
}

/// Something of the first and of the last picture.
struct Ends<T>(u32, Vec<(u32, T)>);

impl<T> Ends<T> {
    fn see(&mut self, n: u32, of: impl FnOnce() -> T) {
        if n == 0 || n + 1 == self.0 {
            self.1.push((n, of()));
        }
    }
}

/// A file that goes with this.
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn wanted(job: &Job, some: Vec<(u32, Fields)>, sound: bool) -> Wanted {
    let sound = sound.then_some(job.length);
    Wanted { size: job.size, rate: job.rate, pictures: job.count, some, sound }
}

fn silent(job: &Job) -> CommandError {
    let message = "Nothing is heard in this video.";
    trouble("no_sound", &job.file.to, message, "Put a sound on the timeline, or export a film.")
}
