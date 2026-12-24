//! A tuhinga (Māori: a piece of writing): words with structure, VSF's own form of a written document (owner, 2026-12-24).
//! It has no sheet and no edges: it is one continuous run of blocks that folds to whatever it is shown on, which is why it is not called a page.
//!
//! A tuhinga is an ordered run of blocks, and a block's kind is the NAME of its section: `paragraph`, `heading`, `bullet`, `numbered`, `task`, `code`, `rule`, `row`, `image`.
//! A block holds its words as an ordered run of `run` sections, each a piece of text (`x`) with its style and, when it is a link, its address.
//! Nothing points into a string by position and no text carries markup: the words are words, and the structure is sections and fields the schema checks ([`crate::schema::official::tuhinga_schema`]).
//!
//! Depths count from 0 and are absent where they do not apply: a block with no `indent` is in no list, one with `indent` 0 is in a list at its outermost level.
//! A numbered item stores no number of its own; the reader counts on from the number the list's first item says it began at, so reordering leaves no stale digit behind.
//!
//! A reader that meets a block of a name it does not know keeps it ([`Kind::Other`]) and shows its runs as a paragraph, so a kind added later breaks no older reader.
//! Foreign documents come in one way only (`markdown` feature, [`from_markdown`]); nothing here writes a foreign format.

use crate::prelude::*;
use crate::{VsfSection, VsfType};

/// The name of a tuhinga's section, the primary section of its file.
pub const SECTION: &str = "tuhinga";

/// The run is emphasised (set in italics by a reader that has them).
pub const EMPHASIS: u8 = 1 << 0;
/// The run is strong (set in a heavier weight).
pub const STRONG: u8 = 1 << 1;
/// The run is code: its characters are literal, set in a fixed pitch.
pub const CODE: u8 = 1 << 2;
/// The run is struck thru.
pub const STRIKE: u8 = 1 << 3;

/// A cell's text sits at the start of its column, the default when a cell says nothing.
pub const ALIGN_START: usize = 0;
/// A cell's text sits at the centre of its column.
pub const ALIGN_CENTRE: usize = 1;
/// A cell's text sits at the end of its column.
pub const ALIGN_END: usize = 2;

/// A piece of a block's text: the words, how they are set, and where they lead.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Run {
    /// The words, and only the words.
    pub text: String,
    /// [`EMPHASIS`], [`STRONG`], [`CODE`] and [`STRIKE`], any of them together.
    pub style: u8,
    /// The address this run leads to, when it is a link.
    pub link: Option<String>,
}

impl Run {
    /// A run of plain words.
    pub fn plain(text: impl Into<String>) -> Self {
        Run { text: text.into(), style: 0, link: None }
    }
}

/// One cell of a table's row.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cell {
    /// [`ALIGN_START`], [`ALIGN_CENTRE`] or [`ALIGN_END`]; None where the cell says nothing.
    pub align: Option<usize>,
    pub runs: Vec<Run>,
}

/// What a block is. On the wire this is the block's section name, never a number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Paragraph,
    /// A heading; `level` 0 is the tuhinga's largest.
    Heading { level: usize },
    /// A list item with a bullet.
    Bullet,
    /// A list item the reader numbers by counting.
    /// `first` is on the item that opens a list and says the number its writer began at, so "see step 3" still points where it did; the items after it carry none.
    Numbered { first: Option<usize> },
    /// A list item with a box, ticked or not.
    Task { done: bool },
    /// Literal text set in a fixed pitch, its one run holding every line; `lang` is what the writer called its language.
    Code { lang: Option<String> },
    /// A line across the tuhinga.
    Rule,
    /// One row of a table; consecutive rows are one table, and `head` marks its heading row.
    Row { head: bool, cells: Vec<Cell> },
    /// A picture held beside the tuhinga as a blob of this BLAKE3 hash; `alt` says what it shows.
    Image { blob: [u8; 32], alt: String },
    /// A block of a name this reader does not know, kept with its runs.
    Other(String),
}

impl Kind {
    /// The block's section name.
    pub fn name(&self) -> &str {
        match self {
            Kind::Paragraph => "paragraph",
            Kind::Heading { .. } => "heading",
            Kind::Bullet => "bullet",
            Kind::Numbered { .. } => "numbered",
            Kind::Task { .. } => "task",
            Kind::Code { .. } => "code",
            Kind::Rule => "rule",
            Kind::Row { .. } => "row",
            Kind::Image { .. } => "image",
            Kind::Other(name) => name,
        }
    }
}

/// One block of a tuhinga.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    /// How deep in lists the block sits, from 0; None outside any list.
    pub indent: Option<usize>,
    /// How deep in quotes the block sits, from 0; None outside any quote.
    pub quote: Option<usize>,
    /// The block's words in order. A row's words are in its cells, a rule and an image have none.
    pub runs: Vec<Run>,
}

impl Block {
    /// A block of this kind outside any list or quote.
    pub fn new(kind: Kind, runs: Vec<Run>) -> Self {
        Block { kind, indent: None, quote: None, runs }
    }
}

/// A tuhinga.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Tuhinga {
    /// The BLAKE3 hash of the foreign file this tuhinga was made from, when it was.
    pub source: Option<[u8; 32]>,
    pub blocks: Vec<Block>,
}

fn run_section(run: &Run) -> VsfSection {
    let mut sec = VsfSection::new("run");
    sec.add_field("text", VsfType::x(run.text.clone()));
    if run.style != 0 {
        sec.add_field("style", VsfType::u(run.style as usize, false));
    }
    if let Some(link) = &run.link {
        sec.add_field("link", VsfType::nu(link.clone()));
    }
    sec
}

fn block_section(block: &Block) -> VsfSection {
    let mut sec = VsfSection::new(block.kind.name());
    if let Some(indent) = block.indent {
        sec.add_field("indent", VsfType::u(indent, false));
    }
    if let Some(quote) = block.quote {
        sec.add_field("quote", VsfType::u(quote, false));
    }
    match &block.kind {
        Kind::Heading { level } => sec.add_field("level", VsfType::u(*level, false)),
        Kind::Numbered { first: Some(first) } => sec.add_field("first", VsfType::u(*first, false)),
        Kind::Task { done } => sec.add_field("done", VsfType::u0(*done)),
        Kind::Code { lang: Some(lang) } => sec.add_field("lang", VsfType::x(lang.clone())),
        Kind::Row { head, cells } => {
            if *head {
                sec.add_field("head", VsfType::u0(true));
            }
            for cell in cells {
                let mut c = VsfSection::new("cell");
                if let Some(align) = cell.align {
                    c.add_field("align", VsfType::u(align, false));
                }
                for run in &cell.runs {
                    c.add_nested_section(run_section(run));
                }
                sec.add_nested_section(c);
            }
        }
        Kind::Image { blob, alt } => {
            sec.add_field("blob", VsfType::hb(blob.to_vec()));
            sec.add_field("alt", VsfType::x(alt.clone()));
        }
        Kind::Paragraph | Kind::Bullet | Kind::Numbered { first: None } | Kind::Code { lang: None } | Kind::Rule | Kind::Other(_) => {}
    }
    for run in &block.runs {
        sec.add_nested_section(run_section(run));
    }
    sec
}

/// The first value of the field `name`.
fn first<'a>(sec: &'a VsfSection, name: &str) -> Option<&'a VsfType> {
    sec.get_field(name).and_then(|f| f.values.first())
}

/// The unsigned field `name` at whatever width it was written; None when absent, an error when it is something else.
fn count(sec: &VsfSection, name: &str) -> Result<Option<usize>, String> {
    match first(sec, name) {
        None => Ok(None),
        Some(v) => v.as_usize().map(Some).ok_or_else(|| format!("tuhinga: {}'s {name} is not a count", sec.name)),
    }
}

/// The flag `name`; absent is false.
fn flag(sec: &VsfSection, name: &str) -> Result<bool, String> {
    match first(sec, name) {
        None => Ok(false),
        Some(VsfType::u0(b)) => Ok(*b),
        Some(_) => Err(format!("tuhinga: {}'s {name} is not a flag", sec.name)),
    }
}

/// The text field `name`.
fn text(sec: &VsfSection, name: &str) -> Result<Option<String>, String> {
    match first(sec, name) {
        None => Ok(None),
        Some(VsfType::x(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("tuhinga: {}'s {name} is not text", sec.name)),
    }
}

fn runs_of(sec: &VsfSection) -> Result<Vec<Run>, String> {
    sec.nested_sections("run")
        .map(|r| {
            let link = match first(r, "link") {
                None => None,
                Some(VsfType::nu(s)) => Some(s.clone()),
                Some(_) => return Err("tuhinga: a run's link is not an address".to_string()),
            };
            // A style bit this reader does not know is dropped by the cast: the run still reads, set as the bits it does know say.
            Ok(Run { text: text(r, "text")?.ok_or("tuhinga: a run with no text")?, style: count(r, "style")?.unwrap_or(0) as u8, link })
        })
        .collect()
}

fn block_of(name: &str, sec: &VsfSection) -> Result<Block, String> {
    let kind = match name {
        "paragraph" => Kind::Paragraph,
        "heading" => Kind::Heading { level: count(sec, "level")?.ok_or("tuhinga: a heading with no level")? },
        "bullet" => Kind::Bullet,
        "numbered" => Kind::Numbered { first: count(sec, "first")? },
        "task" => Kind::Task { done: flag(sec, "done")? },
        "code" => Kind::Code { lang: text(sec, "lang")? },
        "rule" => Kind::Rule,
        "row" => {
            let cells = sec.nested_sections("cell").map(|c| Ok(Cell { align: count(c, "align")?, runs: runs_of(c)? })).collect::<Result<Vec<_>, String>>()?;
            Kind::Row { head: flag(sec, "head")?, cells }
        }
        "image" => {
            let blob = match first(sec, "blob") {
                // WHY try_from: the hash is read from a file, and one of another length names no blob.
                Some(VsfType::hb(b)) => <[u8; 32]>::try_from(b.as_slice()).map_err(|_| "tuhinga: an image's blob is not a 32-byte hash".to_string())?,
                _ => return Err("tuhinga: an image with no blob".to_string()),
            };
            Kind::Image { blob, alt: text(sec, "alt")?.unwrap_or_default() }
        }
        other => Kind::Other(other.to_string()),
    };
    Ok(Block { kind, indent: count(sec, "indent")?, quote: count(sec, "quote")?, runs: runs_of(sec)? })
}

impl Tuhinga {
    /// The tuhinga as its section, checked against [`crate::schema::official::tuhinga_schema`].
    /// A block of a kind this build does not know ([`Kind::Other`]) is refused: a writer writes only what its schema declares.
    pub fn to_section(&self) -> Result<VsfSection, String> {
        let mut sec = VsfSection::new(SECTION);
        if let Some(source) = &self.source {
            sec.add_field("source", VsfType::hb(source.to_vec()));
        }
        for block in &self.blocks {
            sec.add_nested_section(block_section(block));
        }
        crate::schema::official::tuhinga_schema().check(&sec, true).map_err(|e| format!("tuhinga: {e}"))?;
        Ok(sec)
    }

    /// The tuhinga as a complete VSF file made at `when` (Eagle Time oscillations).
    pub fn to_vsf_bytes(&self, when: i64) -> Result<Vec<u8>, String> {
        crate::VsfBuilder::new().creation_time_oscillations(when).add_section_direct(self.to_section()?).build().map_err(|e| format!("tuhinga to_vsf: {e}"))
    }

    /// Read a tuhinga from its section: every block in the order it was written, each field by its type marker.
    /// A field of a name this reader does not know is passed over; a block of a name it does not know is kept as [`Kind::Other`].
    pub fn from_section(sec: &VsfSection) -> Result<Self, String> {
        if sec.name != SECTION {
            return Err("not a tuhinga".to_string());
        }
        let mut tuhinga = Tuhinga::default();
        for field in &sec.fields {
            for value in &field.values {
                match value {
                    VsfType::section(block) => tuhinga.blocks.push(block_of(&field.name, block)?),
                    // WHY try_from: the hash is read from a file, and one of another length names no source.
                    VsfType::hb(b) if field.name == "source" => tuhinga.source = Some(<[u8; 32]>::try_from(b.as_slice()).map_err(|_| "tuhinga: the source is not a 32-byte hash".to_string())?),
                    _ => {}
                }
            }
        }
        Ok(tuhinga)
    }

    /// Read a tuhinga back from [`Tuhinga::to_vsf_bytes`]'s form: the file must verify (its provenance and rolling hash) before a field is read.
    pub fn from_vsf_bytes(bytes: &[u8]) -> Result<Self, String> {
        let (header, end) = crate::verification::read_verified(bytes, None).map_err(|e| format!("tuhinga verification: {e}"))?;
        let sec = header.primary_section(bytes, end).map_err(|e| format!("tuhinga section: {e}"))?;
        Self::from_section(&sec)
    }
}

#[cfg(feature = "markdown")]
mod markdown;
#[cfg(feature = "markdown")]
pub use markdown::from_markdown;

#[cfg(all(test, feature = "text-encode"))]
mod tests {
    use super::*;

    fn sample() -> Tuhinga {
        Tuhinga {
            source: Some([7; 32]),
            blocks: vec![
                Block::new(Kind::Heading { level: 0 }, vec![Run::plain("Title")]),
                Block::new(Kind::Paragraph, vec![Run::plain("plain "), Run { text: "both".into(), style: EMPHASIS | STRONG, link: None }, Run { text: "there".into(), style: 0, link: Some("https://example.org/a".into()) }]),
                Block { kind: Kind::Task { done: true }, indent: Some(0), quote: None, runs: vec![Run::plain("done")] },
                Block { kind: Kind::Numbered { first: Some(4) }, indent: Some(1), quote: Some(0), runs: vec![Run::plain("deep")] },
                Block::new(Kind::Code { lang: Some("rust".into()) }, vec![Run::plain("let a = 1 << 3;\n")]),
                Block::new(Kind::Rule, Vec::new()),
                Block::new(Kind::Row { head: true, cells: vec![Cell { align: Some(ALIGN_END), runs: vec![Run::plain("n")] }, Cell::default()] }, Vec::new()),
                Block::new(Kind::Image { blob: [9; 32], alt: "a tree".into() }, Vec::new()),
            ],
        }
    }

    /// A tuhinga reads back as it was written, block for block in order.
    #[test]
    fn a_tuhinga_round_trips() {
        let tuhinga = sample();
        let bytes = tuhinga.to_vsf_bytes(1).unwrap();
        assert_eq!(Tuhinga::from_vsf_bytes(&bytes).unwrap(), tuhinga);
    }

    /// The kind is the section's name: the blocks of the written section are named as their kinds are, in order.
    #[test]
    fn the_kind_is_the_name() {
        let sec = sample().to_section().unwrap();
        let names: Vec<&str> = sec.fields.iter().filter(|f| f.values.iter().any(|v| v.as_section().is_some())).map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["heading", "paragraph", "task", "numbered", "code", "rule", "row", "image"]);
    }

    /// A block of an unknown name is kept with its runs, in its place; a writer refuses to write one.
    #[test]
    fn an_unknown_kind_is_kept_and_never_written() {
        let mut sec = VsfSection::new(SECTION);
        sec.add_nested_section(block_section(&Block::new(Kind::Paragraph, vec![Run::plain("before")])));
        let mut later = VsfSection::new("aside");
        later.add_field("tone", VsfType::u(3, false));
        later.add_nested_section(run_section(&Run::plain("kept")));
        sec.add_nested_section(later);
        let tuhinga = Tuhinga::from_section(&sec).unwrap();
        assert_eq!(tuhinga.blocks[1], Block::new(Kind::Other("aside".into()), vec![Run::plain("kept")]));
        assert!(tuhinga.to_section().is_err());
    }

    /// A field of the wrong type is an error, never a guess.
    #[test]
    fn a_wrong_type_is_refused() {
        let mut sec = VsfSection::new(SECTION);
        let mut heading = VsfSection::new("heading");
        heading.add_field("level", VsfType::x("two".into()));
        sec.add_nested_section(heading);
        assert!(Tuhinga::from_section(&sec).is_err());
    }
}
