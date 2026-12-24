//! Markdown read into a tuhinga (`markdown` feature). One way only: a foreign document comes in, and nothing here writes one.
//!
//! The parser (pulldown-cmark) hands the document over as a run of events; each is turned into the tuhinga's own blocks and runs as it passes, and no tree is built.
//! Raw HTML is never interpreted: it is kept as the literal characters it was, in a code run.
//! A picture is a block only when the caller holds its bytes (`blob` answers with the hash); any other is a link to its address, so reading a tuhinga never reaches the network.

use super::{Block, Cell, Kind, Tuhinga, Run, ALIGN_CENTRE, ALIGN_END, ALIGN_START, CODE, EMPHASIS, STRIKE, STRONG};
use crate::prelude::*;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// A picture being read: where it points and the words between its brackets.
struct Picture {
    dest: String,
    alt: String,
}

struct Reader<F: FnMut(&str) -> Option<[u8; 32]>> {
    blob: F,
    tuhinga: Tuhinga,
    /// The block being filled.
    open: Option<Block>,
    /// The cell being filled, and the cells of its row so far.
    cell: Option<Cell>,
    cells: Vec<Cell>,
    aligns: Vec<Alignment>,
    head: bool,
    /// How many quotes are open, and how many lists.
    quotes: usize,
    /// Each open list: the number it began at when it is numbered, and whether its first item is still to come.
    lists: Vec<(Option<u64>, bool)>,
    /// How many of each inline style are open: a style inside itself is still that style.
    emphasis: usize,
    strong: usize,
    strike: usize,
    links: Vec<String>,
    pictures: Vec<Picture>,
}

impl<F: FnMut(&str) -> Option<[u8; 32]>> Reader<F> {
    fn style(&self) -> u8 {
        (if self.emphasis > 0 { EMPHASIS } else { 0 }) | (if self.strong > 0 { STRONG } else { 0 }) | (if self.strike > 0 { STRIKE } else { 0 })
    }

    /// A block of `kind` where the reader stands: inside the open quotes and lists.
    fn block(&self, kind: Kind) -> Block {
        // Depths count from 0: the count of open lists is at least 1 where one is open, so the subtraction cannot wrap.
        Block { kind, indent: (!self.lists.is_empty()).then(|| self.lists.len() - 1), quote: (self.quotes > 0).then(|| self.quotes - 1), runs: Vec::new() }
    }

    /// End the open block: it joins the tuhinga unless it is a paragraph that gathered no words.
    fn close(&mut self) {
        if let Some(block) = self.open.take() {
            if !(block.kind == Kind::Paragraph && block.runs.is_empty()) {
                self.tuhinga.blocks.push(block);
            }
        }
    }

    fn start(&mut self, kind: Kind) {
        self.close();
        self.open = Some(self.block(kind));
    }

    /// Words arrive: into the picture being read, else the open cell, else the open block (a paragraph is opened where there is none).
    fn words(&mut self, text: &str, extra: u8) {
        if let Some(picture) = self.pictures.last_mut() {
            picture.alt.push_str(text);
            return;
        }
        let run = Run { text: text.to_string(), style: self.style() | extra, link: self.links.last().cloned() };
        if self.cell.is_none() && self.open.is_none() {
            self.open = Some(self.block(Kind::Paragraph));
        }
        let runs = match (&mut self.cell, &mut self.open) {
            (Some(cell), _) => &mut cell.runs,
            (None, Some(block)) => &mut block.runs,
            (None, None) => unreachable!("a block was opened above"),
        };
        match runs.last_mut() {
            // Set alike and leading the same way: one run.
            Some(last) if last.style == run.style && last.link == run.link => last.text.push_str(&run.text),
            _ => runs.push(run),
        }
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {
                    // A loose list wraps its item's words in a paragraph: the item's own block takes them while it is still empty.
                    let item_waits = self.open.as_ref().is_some_and(|b| matches!(b.kind, Kind::Bullet | Kind::Numbered { .. } | Kind::Task { .. }) && b.runs.is_empty());
                    if !item_waits {
                        self.start(Kind::Paragraph);
                    }
                }
                Tag::Heading { level, .. } => {
                    let level = match level {
                        HeadingLevel::H1 => 0,
                        HeadingLevel::H2 => 1,
                        HeadingLevel::H3 => 2,
                        HeadingLevel::H4 => 3,
                        HeadingLevel::H5 => 4,
                        HeadingLevel::H6 => 5,
                    };
                    self.start(Kind::Heading { level });
                }
                Tag::BlockQuote(_) => {
                    self.close();
                    self.quotes += 1;
                }
                Tag::CodeBlock(kind) => {
                    let lang = match kind {
                        CodeBlockKind::Fenced(lang) if !lang.is_empty() => Some(lang.to_string()),
                        _ => None,
                    };
                    self.start(Kind::Code { lang });
                }
                Tag::List(first) => {
                    self.close();
                    self.lists.push((first, true));
                }
                Tag::Item => {
                    // The parser opens an item only inside a list; were one ever to arrive outside, it reads as a bullet.
                    let kind = match self.lists.last_mut() {
                        Some((Some(first), opens)) => {
                            // The number rides the list's first item only.
                            let first = core::mem::take(opens).then_some(*first as usize);
                            Kind::Numbered { first }
                        }
                        _ => Kind::Bullet,
                    };
                    self.start(kind);
                }
                Tag::Table(aligns) => {
                    self.close();
                    self.aligns = aligns;
                }
                Tag::TableHead => {
                    self.head = true;
                    self.cells.clear();
                }
                Tag::TableRow => {
                    self.head = false;
                    self.cells.clear();
                }
                Tag::TableCell => {
                    // A row with more cells than the table declared columns: the cell past them says nothing of its place.
                    let align = match self.aligns.get(self.cells.len()) {
                        Some(Alignment::Left) => Some(ALIGN_START),
                        Some(Alignment::Center) => Some(ALIGN_CENTRE),
                        Some(Alignment::Right) => Some(ALIGN_END),
                        Some(Alignment::None) | None => None,
                    };
                    self.cell = Some(Cell { align, runs: Vec::new() });
                }
                Tag::Emphasis => self.emphasis += 1,
                Tag::Strong => self.strong += 1,
                Tag::Strikethrough => self.strike += 1,
                Tag::Link { dest_url, .. } => self.links.push(dest_url.to_string()),
                Tag::Image { dest_url, .. } => self.pictures.push(Picture { dest: dest_url.to_string(), alt: String::new() }),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::CodeBlock | TagEnd::Item => self.close(),
                TagEnd::BlockQuote(_) => {
                    self.close();
                    // The parser pairs every end with a start, so a quote is open here.
                    self.quotes -= 1;
                }
                TagEnd::List(_) => {
                    self.close();
                    self.lists.pop();
                }
                TagEnd::TableCell => {
                    if let Some(cell) = self.cell.take() {
                        self.cells.push(cell);
                    }
                }
                TagEnd::TableHead | TagEnd::TableRow => {
                    let cells = core::mem::take(&mut self.cells);
                    let row = self.block(Kind::Row { head: self.head, cells });
                    self.tuhinga.blocks.push(row);
                }
                TagEnd::Emphasis => self.emphasis -= 1,
                TagEnd::Strong => self.strong -= 1,
                TagEnd::Strikethrough => self.strike -= 1,
                TagEnd::Link => {
                    self.links.pop();
                }
                TagEnd::Image => {
                    let Some(picture) = self.pictures.pop() else { return };
                    match (self.blob)(&picture.dest) {
                        // Held beside the tuhinga: a block of its own, and the words round it carry on in a block like the one it broke.
                        Some(blob) if self.cell.is_none() && self.pictures.is_empty() => {
                            let carried = self.open.as_ref().map(|b| b.kind.clone());
                            self.close();
                            let image = self.block(Kind::Image { blob, alt: picture.alt });
                            self.tuhinga.blocks.push(image);
                            if carried.is_some() {
                                self.open = Some(self.block(Kind::Paragraph));
                            }
                        }
                        // Not held: its words lead to where it is.
                        _ => {
                            let said = if picture.alt.is_empty() { picture.dest.clone() } else { picture.alt };
                            self.links.push(picture.dest);
                            self.words(&said, 0);
                            self.links.pop();
                        }
                    }
                }
                _ => {}
            },
            Event::Text(text) => self.words(&text, 0),
            Event::Code(text) => self.words(&text, CODE),
            // Never interpreted: the characters as they were.
            Event::Html(text) | Event::InlineHtml(text) => self.words(&text, CODE),
            Event::SoftBreak => self.words(" ", 0),
            Event::HardBreak => self.words("\n", 0),
            Event::Rule => {
                self.close();
                let rule = self.block(Kind::Rule);
                self.tuhinga.blocks.push(rule);
            }
            Event::TaskListMarker(done) => {
                if let Some(block) = &mut self.open {
                    block.kind = Kind::Task { done };
                }
            }
            _ => {}
        }
    }
}

/// Read a Markdown document into a tuhinga.
/// `blob` is asked for each picture's address and answers with the BLAKE3 hash of its bytes where the caller holds them (a file attached beside the document); a picture it does not hold becomes a link.
/// The tuhinga's `source` is left unset: the caller, who has the document's bytes, sets it.
pub fn from_markdown(text: &str, blob: impl FnMut(&str) -> Option<[u8; 32]>) -> Tuhinga {
    let mut reader = Reader {
        blob,
        tuhinga: Tuhinga::default(),
        open: None,
        cell: None,
        cells: Vec::new(),
        aligns: Vec::new(),
        head: false,
        quotes: 0,
        lists: Vec::new(),
        emphasis: 0,
        strong: 0,
        strike: 0,
        links: Vec::new(),
        pictures: Vec::new(),
    };
    for event in Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS) {
        reader.event(event);
    }
    reader.close();
    reader.tuhinga
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(tuhinga: &Tuhinga) -> Vec<&str> {
        tuhinga.blocks.iter().map(|b| b.kind.name()).collect()
    }

    /// Headings, paragraphs and inline styles become blocks and runs, the words free of every marker.
    #[test]
    fn words_and_styles() {
        let tuhinga = from_markdown("# Title\n\nplain *soft* **hard** `lit` ~~gone~~ [there](https://example.org)\n", |_| None);
        assert_eq!(kinds(&tuhinga), ["heading", "paragraph"]);
        assert_eq!(tuhinga.blocks[0].kind, Kind::Heading { level: 0 });
        let runs = &tuhinga.blocks[1].runs;
        let find = |text: &str| runs.iter().find(|r| r.text == text).unwrap_or_else(|| panic!("no run {text:?} in {runs:?}"));
        assert_eq!(find("soft").style, EMPHASIS);
        assert_eq!(find("hard").style, STRONG);
        assert_eq!(find("lit").style, CODE);
        assert_eq!(find("gone").style, STRIKE);
        assert_eq!(find("there").link.as_deref(), Some("https://example.org"));
        assert!(runs.iter().all(|r| !r.text.contains('*') && !r.text.contains('`') && !r.text.contains('~')));
    }

    /// Lists keep their kind and depth, tasks their tick, and a quote its depth; depths count from 0.
    #[test]
    fn lists_tasks_and_quotes() {
        let tuhinga = from_markdown("- one\n  1. inner\n- [x] done\n- [ ] open\n\n> said\n", |_| None);
        assert_eq!(kinds(&tuhinga), ["bullet", "numbered", "task", "task", "paragraph"]);
        assert_eq!(tuhinga.blocks[0].indent, Some(0));
        assert_eq!(tuhinga.blocks[1].indent, Some(1));
        assert_eq!(tuhinga.blocks[1].kind, Kind::Numbered { first: Some(1) });
        assert_eq!(tuhinga.blocks[2].kind, Kind::Task { done: true });
        assert_eq!(tuhinga.blocks[3].kind, Kind::Task { done: false });
        assert_eq!((tuhinga.blocks[4].quote, tuhinga.blocks[4].indent), (Some(0), None));
    }

    /// A loose list's items hold their own words, with no empty item before a paragraph.
    #[test]
    fn a_loose_list_keeps_its_items() {
        let tuhinga = from_markdown("- one\n\n- two\n", |_| None);
        assert_eq!(kinds(&tuhinga), ["bullet", "bullet"]);
        assert_eq!(tuhinga.blocks[1].runs, [Run::plain("two")]);
    }

    /// A code block is one run of literal lines with its language; a rule and a table's rows are blocks of their own.
    #[test]
    fn code_rule_and_table() {
        let tuhinga = from_markdown("```rust\nlet a = 1;\nlet b = 2;\n```\n\n---\n\n| a | b |\n|:--|--:|\n| 1 | 2 |\n", |_| None);
        assert_eq!(kinds(&tuhinga), ["code", "rule", "row", "row"]);
        assert_eq!(tuhinga.blocks[0].kind, Kind::Code { lang: Some("rust".into()) });
        assert_eq!(tuhinga.blocks[0].runs, [Run::plain("let a = 1;\nlet b = 2;\n")]);
        let Kind::Row { head, cells } = &tuhinga.blocks[2].kind else { panic!("not a row") };
        assert!(*head);
        assert_eq!((cells[0].align, cells[1].align), (Some(ALIGN_START), Some(ALIGN_END)));
        let Kind::Row { head, cells } = &tuhinga.blocks[3].kind else { panic!("not a row") };
        assert!(!*head);
        assert_eq!(cells[1].runs, [Run::plain("2")]);
    }

    /// A picture the caller holds is a block; one it does not is a link, and raw HTML stays literal.
    #[test]
    fn pictures_and_html() {
        let tuhinga = from_markdown("![a tree](tree.png) and ![far](https://example.org/x.png)\n\n<b>raw</b>\n", |dest| (dest == "tree.png").then_some([3; 32]));
        assert_eq!(tuhinga.blocks[0].kind, Kind::Image { blob: [3; 32], alt: "a tree".into() });
        let far = tuhinga.blocks[1].runs.iter().find(|r| r.text == "far").expect("the far picture's words");
        assert_eq!(far.link.as_deref(), Some("https://example.org/x.png"));
        assert!(tuhinga.blocks.iter().flat_map(|b| &b.runs).any(|r| r.style == CODE && r.text.contains("<b>")));
    }

    /// What was read writes as a tuhinga and reads back the same.
    #[cfg(feature = "text-encode")]
    #[test]
    fn a_read_document_round_trips() {
        let tuhinga = from_markdown("# T\n\n- [x] a *b*\n\n| c |\n|---|\n| d |\n", |_| None);
        let bytes = tuhinga.to_vsf_bytes(1).unwrap();
        assert_eq!(Tuhinga::from_vsf_bytes(&bytes).unwrap(), tuhinga);
    }
}
