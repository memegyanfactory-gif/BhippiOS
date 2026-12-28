//! What a model's file says about the model: its shape, its chat template and
//! how big its tensors are. Only the start of the file is read, never the
//! model itself (the format: `docs/gguf.md` in the ggml repository).
//!
//! These files come from strangers and downloads: every count and length in
//! them is checked before it is believed, and long lists (the tokenizer's
//! words) are stepped over.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::{Path, PathBuf};

/// The longest header read; those of today's biggest models take 20 MB.
const HEADER: u64 = 256 << 20;
/// The most facts, tensors and parts a file may say it has.
const FACTS: u64 = 4_096;
const TENSORS: u64 = 100_000;
const PARTS: u32 = 1_000;
/// The most layers; the engine itself stops at fewer.
const LAYERS: usize = 1_024;
/// The longest name of a fact or a tensor.
const NAME: u64 = 512;
/// Longer texts are stepped over; templates are the only long ones wanted.
const TEXT: u64 = 4 << 10;
const TEMPLATE: u64 = 1 << 20;

const DAMAGED: &str = "The model's file is damaged.";

/// A number that is the same for every layer, or one for each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PerLayer {
    One(u32),
    Each(Vec<u32>),
}

impl PerLayer {
    fn at(&self, layer: usize) -> Option<u32> {
        match self {
            Self::One(number) => Some(*number),
            Self::Each(numbers) => numbers.get(layer).copied(),
        }
    }
}

/// What a model's file says. A number it does not give is 0 or `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct Gguf {
    /// "qwen4exp".
    pub architecture: String,
    pub layers: u32,
    /// The most context it was made for.
    pub context: u32,
    pub embedding: u32,
    pub heads: PerLayer,
    /// Heads that are kept in the attention cache; 0 for a layer without one.
    pub kv_heads: PerLayer,
    pub key_length: Option<u32>,
    pub value_length: Option<u32>,
    /// The same for layers that see only the window.
    window_key_length: Option<u32>,
    window_value_length: Option<u32>,
    /// So many tokens back some layers see.
    pub sliding_window: Option<u32>,
    /// Which layers those are: 1 for each that does, or how often one does not.
    window_pattern: Option<PerLayer>,
    /// The last layers that use an earlier layer's cache.
    shared: u32,
    /// Every so many layers one has full attention, the others another kind.
    pub full_attention_interval: Option<u32>,
    pub expert_count: u32,
    pub has_template: bool,
    /// `None` too when it is longer than a template can sensibly be.
    pub template: Option<String>,
    /// What its makers recommend: "temp", "top_p", ... Numbers only.
    pub sampling: BTreeMap<String, f64>,
    /// Bytes of the experts' tensors.
    pub expert_bytes: u64,
    /// Bytes of all others, `table_bytes` among them.
    pub other_bytes: u64,
    /// A table looked up for each token (11 GB in Qwen4): it need not be on
    /// the graphics card.
    pub table_bytes: u64,
    /// It remembers in a way that cannot be counted here.
    other_memory: bool,
}

/// Reads the header of a model's file. Of a model in parts give the first:
/// it has the facts, and each part lists its own tensors.
pub fn read(path: &Path) -> Result<Gguf, String> {
    let (facts, mut sizes) = read_file(path)?;
    for part in other_parts(path)? {
        let more = read_file(&part)?.1;
        sizes.experts = sizes.experts.saturating_add(more.experts);
        sizes.table = sizes.table.saturating_add(more.table);
        sizes.others = sizes.others.saturating_add(more.others);
    }
    describe(&facts, sizes)
}

fn read_file(path: &Path) -> Result<(Facts, Sizes), String> {
    let cannot = |e: std::io::Error| format!("The model's file could not be read: {e}");
    let file = File::open(path).map_err(cannot)?;
    let length = file.metadata().map_err(cannot)?.len();
    read_header(file, length)
}

/// The parts after "…-00001-of-00003.gguf".
fn other_parts(path: &Path) -> Result<Vec<PathBuf>, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let Some((start, tail)) = name.split_once("-00001-of-") else { return Ok(Vec::new()) };
    let count = tail.split('.').next().and_then(|n| n.parse::<u32>().ok());
    let count = count.filter(|n| *n <= PARTS).ok_or(DAMAGED)?;
    Ok((2..=count).map(|n| path.with_file_name(format!("{start}-{n:05}-of-{tail}"))).collect())
}

/// One value of the header.
#[derive(Debug, Clone, PartialEq)]
enum Fact {
    Number(f64),
    Text(String),
    Numbers(Vec<f64>),
    /// Too long to keep, or a list of texts.
    Skipped,
}

type Facts = BTreeMap<String, Fact>;

/// Bytes of a file's tensors, by what they are for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Sizes {
    experts: u64,
    table: u64,
    others: u64,
}

/// A header being read, never past `left`.
struct Header<R> {
    from: BufReader<R>,
    at: u64,
    left: u64,
}

impl<R: Read + Seek> Header<R> {
    fn claim(&mut self, bytes: u64) -> Result<(), String> {
        self.left = self.left.checked_sub(bytes).ok_or(DAMAGED)?;
        self.at += bytes;
        Ok(())
    }

    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], String> {
        self.claim(N as u64)?;
        let mut out = [0; N];
        self.from.read_exact(&mut out).map_err(|_| DAMAGED)?;
        Ok(out)
    }

    fn small(&mut self) -> Result<u32, String> {
        self.bytes().map(u32::from_le_bytes)
    }

    fn big(&mut self) -> Result<u64, String> {
        self.bytes().map(u64::from_le_bytes)
    }

    fn skip(&mut self, bytes: u64) -> Result<(), String> {
        self.claim(bytes)?;
        let bytes = i64::try_from(bytes).map_err(|_| DAMAGED)?;
        self.from.seek_relative(bytes).map_err(|_| DAMAGED.into())
    }

    /// A text; `None` when it is longer than `most` and was stepped over.
    fn text(&mut self, most: u64) -> Result<Option<String>, String> {
        let length = self.big()?;
        if length > most {
            return self.skip(length).map(|()| None);
        }
        self.claim(length)?;
        // `most` is small, so this is no big piece of memory.
        let mut out = vec![0; usize::try_from(length).map_err(|_| DAMAGED)?];
        self.from.read_exact(&mut out).map_err(|_| DAMAGED)?;
        Ok(Some(String::from_utf8_lossy(&out).into_owned()))
    }

    fn name(&mut self) -> Result<String, String> {
        self.text(NAME)?.ok_or_else(|| DAMAGED.into())
    }

    fn number(&mut self, kind: u32) -> Result<f64, String> {
        Ok(match kind {
            0 => u8::from_le_bytes(self.bytes()?).into(),
            1 => i8::from_le_bytes(self.bytes()?).into(),
            2 => u16::from_le_bytes(self.bytes()?).into(),
            3 => i16::from_le_bytes(self.bytes()?).into(),
            4 => self.small()?.into(),
            5 => i32::from_le_bytes(self.bytes()?).into(),
            6 => as_written(f32::from_le_bytes(self.bytes()?)),
            7 => u8::from(self.bytes::<1>()? != [0]).into(),
            10 => self.big()? as f64,
            11 => i64::from_le_bytes(self.bytes()?) as f64,
            12 => f64::from_le_bytes(self.bytes()?),
            _ => return Err(DAMAGED.into()),
        })
    }

    fn fact(&mut self, most: u64) -> Result<Fact, String> {
        match self.small()? {
            8 => Ok(self.text(most)?.map_or(Fact::Skipped, Fact::Text)),
            9 => self.list(),
            kind => self.number(kind).map(Fact::Number),
        }
    }

    fn list(&mut self) -> Result<Fact, String> {
        let kind = self.small()?;
        let count = self.big()?;
        // A text takes 8 bytes at least: its length.
        let each = if kind == 8 { 8 } else { width(kind).ok_or(DAMAGED)? };
        let all = count.checked_mul(each).filter(|all| *all <= self.left).ok_or(DAMAGED)?;
        if kind == 8 {
            for _ in 0..count {
                self.text(0)?;
            }
            return Ok(Fact::Skipped);
        }
        if count > LAYERS as u64 {
            return self.skip(all).map(|()| Fact::Skipped);
        }
        (0..count).map(|_| self.number(kind)).collect::<Result<_, _>>().map(Fact::Numbers)
    }
}

/// How many bytes a number of this kind takes. `None`: no number, such as a
/// list in a list, which no model needs.
fn width(kind: u32) -> Option<u64> {
    Some(match kind {
        0 | 1 | 7 => 1,
        2 | 3 => 2,
        4..=6 => 4,
        10..=12 => 8,
        _ => return None,
    })
}

/// 0.95 is kept as 0.949999988079071; this is what was meant.
fn as_written(number: f32) -> f64 {
    number.to_string().parse().unwrap_or(f64::from(number))
}

fn read_header<R: Read + Seek>(from: R, length: u64) -> Result<(Facts, Sizes), String> {
    let mut header = Header { from: BufReader::new(from), at: 0, left: length.min(HEADER) };
    if header.bytes::<4>()? != *b"GGUF" {
        return Err("This is not a model's file.".into());
    }
    // The first version counted in other sizes, and is years gone.
    if !matches!(header.small()?, 2 | 3) {
        return Err("The model's file has a format that is not known here.".into());
    }
    let (tensors, count) = (header.big()?, header.big()?);
    if tensors > TENSORS || count > FACTS {
        return Err(DAMAGED.into());
    }
    let mut facts = Facts::new();
    for _ in 0..count {
        let name = header.name()?;
        let most = if name == "tokenizer.chat_template" { TEMPLATE } else { TEXT };
        let fact = header.fact(most)?;
        // Said twice, nobody knows which is right; the engine refuses it too.
        if facts.insert(name, fact).is_some() {
            return Err(DAMAGED.into());
        }
    }
    let sizes = read_sizes(&mut header, tensors, &facts, length)?;
    Ok((facts, sizes))
}

/// How big the tensors are, by where each begins and the next one does. So
/// ways of rounding that came after this was written are counted right too.
fn read_sizes<R: Read + Seek>(
    header: &mut Header<R>,
    count: u64,
    facts: &Facts,
    length: u64,
) -> Result<Sizes, String> {
    let mut starts = Vec::new();
    for _ in 0..count {
        let name = header.name()?;
        let dimensions = header.small()?;
        if dimensions > 4 {
            return Err(DAMAGED.into());
        }
        // Its shape and its kind.
        header.skip(u64::from(dimensions) * 8 + 4)?;
        starts.push((header.big()?, name));
    }
    let mut sizes = Sizes::default();
    if starts.is_empty() {
        return Ok(sizes);
    }
    let step = whole(facts, "general.alignment").unwrap_or(32);
    if !step.is_power_of_two() {
        return Err(DAMAGED.into());
    }
    let data = header.at.next_multiple_of(step.into());
    let data = length.checked_sub(data).ok_or(DAMAGED)?;
    starts.sort_unstable();
    let ends = starts.iter().skip(1).map(|(start, _)| *start).chain([data]);
    for ((start, name), end) in starts.iter().zip(ends) {
        let size = end.checked_sub(*start).ok_or(DAMAGED)?;
        let sum = if name.contains("_exps") {
            &mut sizes.experts
        } else if name.starts_with("per_layer_token_embd") {
            &mut sizes.table
        } else {
            &mut sizes.others
        };
        *sum += size;
    }
    Ok(sizes)
}

fn as_whole(number: f64) -> Option<u32> {
    (number.fract() == 0. && (0.0..=f64::from(u32::MAX)).contains(&number)).then_some(number as u32)
}

fn whole(facts: &Facts, name: &str) -> Option<u32> {
    match facts.get(name)? {
        Fact::Number(number) => as_whole(*number),
        _ => None,
    }
}

fn per_layer(facts: &Facts, name: &str) -> Option<PerLayer> {
    match facts.get(name)? {
        Fact::Number(number) => as_whole(*number).map(PerLayer::One),
        Fact::Numbers(all) => {
            all.iter().map(|n| as_whole(*n)).collect::<Option<_>>().map(PerLayer::Each)
        }
        _ => None,
    }
}

fn describe(facts: &Facts, sizes: Sizes) -> Result<Gguf, String> {
    let Some(Fact::Text(architecture)) = facts.get("general.architecture") else {
        return Err("The model's file does not say what kind of model it is.".into());
    };
    let own = |name: &str| format!("{architecture}.{name}");
    let number = |name: &str| whole(facts, &own(name));
    let layers = number("block_count").unwrap_or(0);
    if layers as usize > LAYERS {
        return Err(DAMAGED.into());
    }
    let heads = per_layer(facts, &own("attention.head_count")).unwrap_or(PerLayer::One(0));
    let template = facts.get("tokenizer.chat_template");
    let sampling = facts.iter().filter_map(|(name, fact)| match fact {
        Fact::Number(n) if n.is_finite() => {
            Some((name.strip_prefix("general.sampling.")?.to_string(), *n))
        }
        _ => None,
    });
    Ok(Gguf {
        layers,
        context: number("context_length").unwrap_or(0),
        embedding: number("embedding_length").unwrap_or(0),
        // Without a number of its own every head is kept.
        kv_heads: per_layer(facts, &own("attention.head_count_kv")).unwrap_or(heads.clone()),
        heads,
        key_length: number("attention.key_length"),
        value_length: number("attention.value_length"),
        window_key_length: number("attention.key_length_swa"),
        window_value_length: number("attention.value_length_swa"),
        sliding_window: number("attention.sliding_window").filter(|w| *w > 0),
        window_pattern: per_layer(facts, &own("attention.sliding_window_pattern")),
        shared: number("attention.shared_kv_layers").unwrap_or(0),
        full_attention_interval: number("full_attention_interval"),
        expert_count: number("expert_count").unwrap_or(0),
        has_template: template.is_some(),
        template: match template {
            Some(Fact::Text(text)) => Some(text.clone()),
            _ => None,
        },
        sampling: sampling.collect(),
        expert_bytes: sizes.experts,
        other_bytes: sizes.others.saturating_add(sizes.table),
        table_bytes: sizes.table,
        other_memory: other_memory(architecture, facts),
        architecture: architecture.clone(),
    })
}

/// Kinds of models that keep a running state instead of, or beside, an
/// attention cache (`llm_arch_is_recurrent` and `llm_arch_is_hybrid` in
/// llama.cpp, 2026-12-28), and T5, which has two caches.
const OTHER_MEMORY: [&str; 37] = [
    "arwkv7",
    "bailingmoe3",
    "clover_moe",
    "deepseek4",
    "deepseek41",
    "falcon-h1",
    "glm5-next",
    "granitehybrid",
    "inkling2",
    "inkling2_loop",
    "jamba",
    "kimi-k3",
    "kimi-k31",
    "kimi-linear",
    "lfm2",
    "lfm2moe",
    "lfm3",
    "mamba",
    "mamba2",
    "metis16",
    "minimax-01",
    "nemochonk",
    "nemotron_h",
    "nemotron_h_moe",
    "plamo2",
    "quark",
    "qwen35",
    "qwen35moe",
    "qwen3next",
    "qwen4exp",
    "raon1",
    "rwkv6",
    "rwkv6qwen2",
    "rwkv7",
    "t5",
    "zaya1",
    "zonos3",
];

/// By its name, or for one that came later by facts only such models have.
fn other_memory(architecture: &str, facts: &Facts) -> bool {
    const SIGNS: [&str; 5] =
        ["ssm.", "wkv.", "shortconv.", "attention.recurrent_layers", "attention.indexer."];
    OTHER_MEMORY.contains(&architecture)
        || facts.keys().any(|name| {
            let own = name.strip_prefix(architecture).and_then(|n| n.strip_prefix('.'));
            own.is_some_and(|n| SIGNS.iter().any(|sign| n.starts_with(sign)))
        })
}

/// One layer in so many has full attention, the last of each group; the
/// others see only the window. As llama.cpp has it for these kinds; the file
/// need not say it. For any other kind the whole context is counted: too
/// much rather than too little.
fn full_layer_every(architecture: &str) -> Option<u32> {
    Some(match architecture {
        "gemma2" | "gpt-oss" => 2,
        "cohere2" | "exaone4" => 4,
        "gemma3n" => 5,
        "gemma3" => 6,
        _ => return None,
    })
}

/// The engine makes caches in steps of so many tokens.
fn cells(tokens: u32) -> u64 {
    u64::from(tokens).next_multiple_of(256)
}

impl Gguf {
    /// Bytes of the attention cache with this much context, at 16 bits a
    /// number or at 8. Only right for models that have no other memory:
    /// ask [`Self::known_cache_bytes`].
    pub fn cache_bytes(&self, context: u32, eight_bits: bool) -> u64 {
        /// The most tokens read at once (`-ub`): a window has room for them.
        const BATCH: u32 = 1_024;
        let all = cells(context);
        let window = self.window().map_or(all, |w| all.min(cells(w.saturating_add(BATCH))));
        let numbers = (0..self.layers_with_cache()).fold(0_u64, |sum, layer| {
            let short = self.sees_window(layer);
            let cells = if short { window } else { all };
            sum.saturating_add(cells.saturating_mul(self.kept(layer, short)))
        });
        if eight_bits {
            // 32 numbers and the 2 bytes they are scaled by.
            numbers.div_ceil(32).saturating_mul(34)
        } else {
            numbers.saturating_mul(2)
        }
    }

    /// The same, or `None` for a model whose memory cannot be counted this
    /// way: one with a running state, or a file that does not say enough.
    pub fn known_cache_bytes(&self, context: u32, eight_bits: bool) -> Option<u64> {
        let bytes = self.cache_bytes(context, eight_bits);
        (!self.other_memory && bytes > 0).then_some(bytes)
    }

    /// Numbers kept for each token by a layer.
    fn kept(&self, layer: usize, short: bool) -> u64 {
        let heads = self.heads.at(0).unwrap_or(0);
        let usual = self.embedding.checked_div(heads).unwrap_or(0);
        let length = |all: Option<u32>, window: Option<u32>| {
            u64::from(window.filter(|_| short).or(all).unwrap_or(usual))
        };
        let both = length(self.key_length, self.window_key_length)
            + length(self.value_length, self.window_value_length);
        // A list that is too short says nothing about this layer: all heads.
        both.saturating_mul(self.kv_heads.at(layer).unwrap_or(heads).into())
    }

    fn window(&self) -> Option<u32> {
        // Gemma 2's files may leave it out.
        self.sliding_window.or((self.architecture == "gemma2").then_some(4_096))
    }

    fn sees_window(&self, layer: usize) -> bool {
        if self.window().is_none() {
            return false;
        }
        if let Some(PerLayer::Each(short)) = &self.window_pattern {
            return short.get(layer).is_some_and(|s| *s != 0);
        }
        let Some(usual) = full_layer_every(&self.architecture) else { return false };
        let every = match self.window_pattern {
            Some(PerLayer::One(every)) => every,
            _ => usual,
        } as usize;
        every == 0 || layer % every < every - 1
    }

    fn layers_with_cache(&self) -> usize {
        // Gemma 3n's files do not say that only the first 20 have one.
        let layers = if self.architecture == "gemma3n" { self.layers.min(20) } else { self.layers };
        layers.checked_sub(self.shared).filter(|own| *own > 0).unwrap_or(layers) as usize
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn text(text: &str) -> Vec<u8> {
        [&(text.len() as u64).to_le_bytes()[..], text.as_bytes()].concat()
    }

    /// A fact: its name, its kind and its bytes.
    fn fact(name: &str, kind: u32, value: &[u8]) -> Vec<u8> {
        [&text(name)[..], &kind.to_le_bytes(), value].concat()
    }

    fn number(name: &str, value: u32) -> Vec<u8> {
        fact(name, 4, &value.to_le_bytes())
    }

    fn list(name: &str, kind: u32, count: u64, items: &[u8]) -> Vec<u8> {
        fact(name, 9, &[&kind.to_le_bytes()[..], &count.to_le_bytes(), items].concat())
    }

    /// A whole file with these facts and tensors (name and size).
    fn file(facts: &[Vec<u8>], tensors: &[(&str, u64)]) -> Vec<u8> {
        let mut out = b"GGUF".to_vec();
        out.extend(3_u32.to_le_bytes());
        out.extend((tensors.len() as u64).to_le_bytes());
        out.extend((facts.len() as u64).to_le_bytes());
        out.extend(facts.concat());
        let mut start = 0_u64;
        for (name, size) in tensors {
            out.extend(text(name));
            out.extend(1_u32.to_le_bytes());
            out.extend(size.to_le_bytes());
            out.extend(24_u32.to_le_bytes());
            out.extend(start.to_le_bytes());
            start += size;
        }
        if !tensors.is_empty() {
            let data = out.len().next_multiple_of(32);
            out.resize(data + start as usize, 0);
        }
        out
    }

    fn parse(file: &[u8]) -> Result<Gguf, String> {
        let (facts, sizes) = read_header(Cursor::new(file), file.len() as u64)?;
        describe(&facts, sizes)
    }

    /// A model of this kind: 4 layers, 8 heads of which 2 are kept, 64 each.
    fn shape(kind: &str) -> Vec<Vec<u8>> {
        let own = |name: &str, value| number(&format!("{kind}.{name}"), value);
        vec![
            fact("general.architecture", 8, &text(kind)),
            own("block_count", 4),
            own("context_length", 131_072),
            own("embedding_length", 512),
            own("attention.head_count", 8),
            own("attention.head_count_kv", 2),
        ]
    }

    fn model(kind: &str, more: &[Vec<u8>]) -> Gguf {
        parse(&file(&[shape(kind), more.to_vec()].concat(), &[])).unwrap()
    }

    /// Llama 3.1 8B in four bits is 4.6 GiB, and 128K of its cache 16 GiB:
    /// started with that, most of it ran on the processor.
    #[test]
    fn the_context_leaves_a_dense_model_on_the_card() {
        use super::super::{LocalModel, fitted, plan};
        let model = LocalModel {
            id: "llama",
            name: "Llama",
            port: 1,
            repo: "a/b:Q4",
            experts: false,
            sees: false,
            max_context: 131_072,
            file: Some("b-Q4.gguf"),
            eyes: None,
            size: 0,
            wants: &[],
            steps: &[],
        };
        let mut file = self::model("llama", &[]);
        file.layers = 32;
        file.embedding = 4_096;
        (file.heads, file.kv_heads) = (PerLayer::One(32), PerLayer::One(8));
        file.other_bytes = 4_700 << 20;
        let at = |file: &Gguf, free| {
            let first = plan(&model, Some(free), Some(free));
            let plan = fitted(first, &model, file, free);
            (plan.gpu, plan.context, plan.small_cache)
        };
        assert_eq!(at(&file, 9_500), (true, 32_768, true));
        assert_eq!(at(&file, 24_000), (true, 131_072, true));
        assert_eq!(at(&file, 6_000), (true, 32_768, true), "a part of it with the processor");
        // A small one may have more, and one with few numbers the most.
        file.other_bytes = 900 << 20;
        assert_eq!(at(&file, 9_500).1, 65_536);
        file.layers = 8;
        assert_eq!(at(&file, 9_500), (true, 131_072, false));
    }

    #[test]
    fn a_header_tells_the_models_shape() {
        let words: Vec<u8> = (0..5_000).flat_map(|n| text(&format!("word {n}"))).collect();
        let more = [
            list("tokenizer.ggml.tokens", 8, 5_000, &words),
            list("tokenizer.ggml.scores", 6, 5_000, &[0; 20_000]),
            fact("tokenizer.chat_template", 8, &text("{% if tools %}")),
            fact("general.sampling.top_p", 6, &0.95_f32.to_le_bytes()),
            fact("general.sampling.top_k", 5, &20_i32.to_le_bytes()),
            number("llama.expert_count", 16),
        ];
        let tensors = [
            ("token_embd.weight", 64),
            ("blk.0.ffn_up_exps.weight", 320),
            ("blk.0.exp_probs_b.bias", 32),
            ("per_layer_token_embd.weight", 96),
        ];
        let model = parse(&file(&[shape("llama"), more.to_vec()].concat(), &tensors)).unwrap();
        assert_eq!((model.layers, model.context, model.embedding), (4, 131_072, 512));
        assert_eq!((model.heads, model.kv_heads), (PerLayer::One(8), PerLayer::One(2)));
        assert_eq!((model.has_template, model.template.as_deref()), (true, Some("{% if tools %}")));
        assert_eq!((model.sampling["top_p"], model.sampling["top_k"]), (0.95, 20.));
        assert_eq!((model.expert_count, model.key_length), (16, None));
        assert_eq!((model.expert_bytes, model.other_bytes, model.table_bytes), (320, 192, 96));
    }

    #[test]
    fn damaged_files_are_refused_and_never_believed() {
        let good = file(&shape("llama"), &[("a", 32), ("b", 32)]);
        assert!(parse(&good).is_ok());
        // Cut anywhere, it is an error.
        for end in 0..good.len() - 64 {
            assert!(parse(&good[..end]).is_err(), "cut at {end}");
        }
        // Any byte changed: an answer or an error, never a crash.
        for at in 0..good.len() {
            for value in [0, 1, 0x7f, 0x80, 0xff] {
                let mut bad = good.clone();
                bad[at] = value;
                if let Ok(model) = parse(&bad) {
                    model.cache_bytes(u32::MAX, true);
                }
            }
        }
        let bad = |facts: &[Vec<u8>]| parse(&file(&[shape("llama"), facts.to_vec()].concat(), &[]));
        let huge = u64::MAX;
        assert!(bad(&[fact("a", 8, &huge.to_le_bytes())]).is_err(), "a text without end");
        assert!(bad(&[list("a", 8, huge, &[])]).is_err(), "words without end");
        assert!(bad(&[list("a", 12, huge / 4, &[])]).is_err(), "8 bytes each: too many to count");
        assert!(bad(&[list("a", 9, 1, &[0; 64])]).is_err(), "a list in a list");
        assert!(bad(&[fact("a", 13, &[0; 8])]).is_err(), "no such kind");
        assert!(bad(&[number("a", 1), number("a", 2)]).is_err(), "said twice");
        assert!(bad(&[number(&"a".repeat(600), 1)]).is_err(), "a name that long");
        assert!(parse(&file(&[number("llama.block_count", 4)], &[])).is_err(), "no kind");
        let layers =
            [fact("general.architecture", 8, &text("x")), number("x.block_count", 1 << 30)];
        assert!(parse(&file(&layers, &[])).is_err(), "a billion layers");
        let odd = [shape("llama"), vec![number("general.alignment", 0)]].concat();
        assert!(parse(&file(&odd, &[("a", 32)])).is_err());
        assert!(parse(b"GGUF").is_err() && parse(b"PK\x03\x04 a zip file").is_err());
    }

    #[test]
    fn a_model_in_parts_counts_all_its_tensors() {
        let folder = std::env::temp_dir().join(format!("bhippi-parts-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let part = |n: u32| folder.join(format!("m-Q4-{n:05}-of-00002.gguf"));
        std::fs::write(part(1), file(&shape("llama"), &[("a", 32)])).unwrap();
        assert!(read(&part(1)).is_err(), "the second is not there");
        std::fs::write(part(2), file(&[], &[("b_exps", 64), ("c", 96)])).unwrap();
        let model = read(&part(1)).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!((model.expert_bytes, model.other_bytes), (64, 128));
        assert!(other_parts(Path::new("m-00001-of-99999.gguf")).is_err());
        assert_eq!(other_parts(Path::new("m.gguf")), Ok(Vec::new()));
    }

    #[test]
    fn the_cache_grows_with_the_context_and_stops_at_the_window() {
        // 4 layers, 2 heads, 64 for the key and 64 for the value.
        let full = |context: u64| 4 * 2 * 128 * context;
        let plain = model("llama", &[]);
        assert_eq!(plain.known_cache_bytes(8_192, false), Some(full(8_192) * 2));
        assert_eq!(plain.known_cache_bytes(8_192, true), Some(full(8_192) / 32 * 34));
        assert_eq!(plain.cache_bytes(1, false), full(256) * 2, "in steps");
        let window = number("gpt-oss.attention.sliding_window", 1_024);
        let oss = model("gpt-oss", std::slice::from_ref(&window));
        assert_eq!(oss.cache_bytes(8_192, false), full(8_192) + full(2_048), "every other layer");
        assert_eq!(oss.cache_bytes(1_024, false), full(1_024) * 2, "never more than the context");
        // The file may say which layers, and that windows are smaller.
        let more = [
            number("gemma4.attention.sliding_window", 1_024),
            number("gemma4.attention.key_length_swa", 32),
            number("gemma4.attention.value_length_swa", 32),
            number("gemma4.attention.shared_kv_layers", 1),
            list("gemma4.attention.sliding_window_pattern", 7, 4, &[1, 1, 0, 0]),
        ];
        let layer = 2 * 128 * 2;
        let gemma = model("gemma4", &more).cache_bytes(8_192, false);
        assert_eq!(gemma, layer * 8_192 + 2 * (layer / 2) * 2_048);
        // A window in a kind that is not known counts in full.
        let other = model("new", &[number("new.attention.sliding_window", 1_024)]);
        assert_eq!(other.cache_bytes(8_192, false), full(8_192) * 2);
    }

    #[test]
    fn layers_can_differ_and_a_running_state_is_not_guessed() {
        let mut facts = shape("deci");
        let heads: Vec<u8> = [4_u32, 0, 2, 0].iter().flat_map(|n| n.to_le_bytes()).collect();
        facts[5] = list("deci.attention.head_count_kv", 5, 4, &heads);
        let deci = parse(&file(&facts, &[])).unwrap();
        assert_eq!(deci.kv_heads, PerLayer::Each(vec![4, 0, 2, 0]));
        assert_eq!(deci.known_cache_bytes(256, false), Some(6 * 128 * 256 * 2));
        assert_eq!(model("qwen4exp", &[]).known_cache_bytes(8_192, false), None);
        let state = model("new", &[number("new.ssm.state_size", 128)]);
        assert_eq!(state.known_cache_bytes(8_192, false), None, "by its facts");
        let empty = parse(&file(&[fact("general.architecture", 8, &text("x"))], &[])).unwrap();
        assert_eq!(empty.known_cache_bytes(8_192, false), None);
    }

    /// What the files of Bhippi's own models say.
    #[test]
    #[ignore = "reads the headers of the models on this PC"]
    fn live_the_models_here_are_read() {
        for files in super::super::models().into_iter().filter_map(super::super::files) {
            let since = std::time::Instant::now();
            let mut model = read(&files.model).unwrap();
            model.template = None;
            println!("{:?}: {model:?}", since.elapsed());
            assert!(model.layers > 0 && model.has_template && model.other_bytes > 0);
        }
    }
}
