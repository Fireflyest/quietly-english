//! 文本测量、换行，以及“消息 → 行”的渲染。
//!
//! 每个 agent 块用一条左侧竖线包住，竖线颜色表示状态（绿 new / 蓝 review /
//! 黄 hint），不画边框：
//!
//! ```text
//! › inspect
//!
//! │ word · lookup
//! │ inspect  /ɪnˈspekt/
//! │
//! │ v. 检查；视察
//! │ in- (prefix, inward)  +  spect (root, look)
//! │ → inward + look
//! │
//! │   Engineers inspect the bridge every year.
//! ```

use qe_core::model::Rating;
use qe_core::view::{Accent, Body, CodeBlock, Message, Role, TableView, ToolLine, ToolView};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::borrow::Cow;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::theme;

pub fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// 按显示宽度换行，优先在空格处断开，CJK 按双宽处理。
pub fn wrap(text: &str, max: usize) -> Vec<String> {
    let max = max.max(8);
    let mut out = Vec::new();
    for source in text.split('\n') {
        if source.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut current = String::new();
        let mut width = 0usize;
        let mut last_space: Option<usize> = None;

        for ch in source.chars() {
            let char_width = UnicodeWidthChar::width(ch).unwrap_or(0);
            if width + char_width > max && width > 0 {
                if let Some(idx) = last_space {
                    let rest = current[idx + 1..].to_string();
                    current.truncate(idx);
                    out.push(std::mem::take(&mut current));
                    current = rest;
                    width = display_width(&current);
                    last_space = current.rfind(' ');
                } else {
                    out.push(std::mem::take(&mut current));
                    width = 0;
                    last_space = None;
                }
            }
            current.push(ch);
            width += char_width;
            if ch == ' ' {
                last_space = Some(current.len() - 1);
            }
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// 截断到指定显示宽度，超出部分用 `…` 表示。
pub fn truncate(text: &str, max: usize) -> String {
    if display_width(text) <= max {
        return text.to_string();
    }
    let mut out = String::new();
    let mut width = 0usize;
    let budget = max.saturating_sub(1);
    for ch in text.chars() {
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
        if width + cw > budget {
            break;
        }
        out.push(ch);
        width += cw;
    }
    out.push('…');
    out
}

/// 取字符串末尾的若干显示列，用于输入框横向滚动。
pub fn tail(text: &str, max: usize) -> String {
    if display_width(text) <= max {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut width = 0usize;
    let mut start = chars.len();
    for (idx, ch) in chars.iter().enumerate().rev() {
        let cw = UnicodeWidthChar::width(*ch).unwrap_or(0);
        if width + cw > max {
            break;
        }
        width += cw;
        start = idx;
    }
    chars[start..].iter().collect()
}

pub fn pad_right(text: &str, width: usize) -> String {
    let w = display_width(text);
    if w >= width {
        text.to_string()
    } else {
        format!("{text}{}", " ".repeat(width - w))
    }
}

pub fn pad_left(text: &str, width: usize) -> String {
    let w = display_width(text);
    if w >= width {
        text.to_string()
    } else {
        format!("{}{text}", " ".repeat(width - w))
    }
}

/// 流式输出：按「进度 × 全文字符数」从头裁掉超出的部分，字符逐个露出。
///
/// 至少给 12 个字符——第一帧先露出词头，不白屏；进度到 1.0（或内容太短）时原样返回。
pub fn stream_cut(lines: Vec<Line<'static>>, progress: f32) -> Vec<Line<'static>> {
    const FLOOR: usize = 12;
    let total: usize = lines
        .iter()
        .flat_map(|line| line.spans.iter())
        .map(|span| span.content.chars().count())
        .sum();
    let budget = ((total as f32 * progress.clamp(0.0, 1.0)) as usize)
        .max(FLOOR)
        .min(total);
    if budget >= total {
        return lines;
    }
    let mut remaining = budget;
    let mut out: Vec<Line<'static>> = Vec::with_capacity(lines.len());
    for line in lines {
        if remaining == 0 {
            break;
        }
        let mut line = line;
        let mut stop = false;
        for span in &mut line.spans {
            let chars = span.content.chars().count();
            if chars <= remaining {
                remaining -= chars;
            } else {
                // 裁到最后一个完整字符，不留半个字。
                let byte = span
                    .content
                    .char_indices()
                    .nth(remaining)
                    .map(|(at, _)| at)
                    .unwrap_or(0);
                span.content = Cow::Owned(span.content[..byte].to_string());
                remaining = 0;
                stop = true;
                break;
            }
            if remaining == 0 {
                stop = true;
                break;
            }
        }
        out.push(line);
        if stop {
            break;
        }
    }
    out
}

/// 消息 → 若干渲染行。
pub fn message_lines(message: &Message, width: usize) -> Vec<Line<'static>> {
    message_lines_hits(message, width).0
}

/// 词在当前段落行里的位置：`(起始列, 结束列, 词序号)`，列号不含轨道前缀。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordBox {
    /// 行号，相对它所属那个块的开始。
    pub row: usize,
    pub start: u16,
    pub end: u16,
    /// 词在当前段落里的序号（只数词，从 0 开始）。
    pub token: usize,
    /// 这段在全文里的段号（全篇模式）；`None` 表示就是当前段（精读模式）。
    pub paragraph: Option<usize>,
}

/// 一个块里可供交互的位置：段落中的词，以及当前段的锚点行。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockHits {
    pub words: Vec<WordBox>,
    /// 锚点行的行号（相对块首），全篇模式下就是 `▸ 12/50` 那一行。
    pub anchors: Vec<usize>,
}

/// 同 [`message_lines`]，另外回报可交互位置：段落里的词与当前段锚点行。
pub fn message_lines_hits(message: &Message, width: usize) -> (Vec<Line<'static>>, BlockHits) {
    match &message.body {
        Body::Text(text) => (
            match message.role {
                Role::User => body("› ", text, theme::text(), theme::user(), width),
                Role::Agent => rail_text(text, width, theme::accent_plain(), theme::text()),
                Role::System => body("  ", text, theme::muted(), theme::dim(), width),
            },
            BlockHits::default(),
        ),
        Body::Tool(tool) => tool_lines_hits(tool, width),
        Body::Card(state) => {
            let (mut lines, hits) = tool_lines_hits(&ToolView::word_card(state), width);
            if let Some(progress) = state.stream {
                lines = stream_cut(lines, progress);
            }
            (lines, hits)
        }
        Body::Table(table) => (table_lines(table, width), BlockHits::default()),
    }
}

/// First line carries `prefix` in `lead_style`; continuation lines are indented to
/// match it and the text itself uses `style`. Keeping the two styles apart is what
/// makes a line read as prose with a small marker instead of a coloured block.
fn body(
    prefix: &str,
    text: &str,
    style: Style,
    lead_style: Style,
    width: usize,
) -> Vec<Line<'static>> {
    let indent = display_width(prefix);
    let inner = width.saturating_sub(indent).max(8);
    let mut out = Vec::new();
    let mut first = true;
    for paragraph in text.split('\n') {
        let wrapped = if paragraph.trim().is_empty() {
            vec![String::new()]
        } else {
            wrap(paragraph, inner)
        };
        for piece in wrapped {
            let lead = if first {
                prefix.to_string()
            } else {
                " ".repeat(indent)
            };
            out.push(Line::from(vec![
                Span::styled(lead, lead_style),
                Span::styled(piece, style),
            ]));
            first = false;
        }
    }
    out
}

/// Width of the rail prefix (`│ `) in display columns.
const RAIL_WIDTH: usize = 2;

/// One rail segment, optionally followed by `indent` spaces of padding.
fn rail_span(style: Style, indent: usize) -> Span<'static> {
    if indent == 0 {
        Span::styled("│ ".to_string(), style)
    } else {
        Span::styled(format!("│ {}", " ".repeat(indent)), style)
    }
}

fn rail_line(rail: Style, indent: usize, spans: Vec<Span<'static>>) -> Line<'static> {
    let mut all = Vec::with_capacity(spans.len() + 1);
    all.push(rail_span(rail, indent));
    all.extend(spans);
    Line::from(all)
}

/// Wrapped text hung off the rail.
fn rail_text(text: &str, width: usize, rail: Style, style: Style) -> Vec<Line<'static>> {
    rail_text_indent(text, width, rail, style, 0)
}

fn rail_text_indent(
    text: &str,
    width: usize,
    rail: Style,
    style: Style,
    indent: usize,
) -> Vec<Line<'static>> {
    let inner = width
        .saturating_sub(RAIL_WIDTH + indent)
        .max(8);
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        let wrapped = if paragraph.trim().is_empty() {
            vec![String::new()]
        } else {
            wrap(paragraph, inner)
        };
        for piece in wrapped {
            out.push(rail_line(
                rail,
                indent,
                vec![Span::styled(piece, style)],
            ));
        }
    }
    out
}

fn accent_style(accent: Accent) -> Style {
    match accent {
        Accent::Neutral => theme::faint(),
        Accent::Info => theme::info(),
        Accent::Success => theme::accent_plain(),
        Accent::Warn => theme::warn(),
        Accent::Danger => theme::danger(),
        Accent::Note => theme::note(),
    }
}

/// 把 `ToolView` 渲染成行。
///
/// 段落里的词落在第几行第几列、当前段锚点在第几行，也一并回报：前者让鼠标点击
/// 能换算成选中的词，后者让滚动能把当前段带回视野。
fn tool_lines_hits(tool: &ToolView, width: usize) -> (Vec<Line<'static>>, BlockHits) {
    let rail = accent_style(tool.accent);
    let mut out = Vec::new();

    // `│ name  badge` — name and badge share one grey, so the header reads as a
    // single label rather than two different weights of dim.
    let mut head = vec![Span::styled(tool.name.clone(), theme::label())];
    if let Some(badge) = &tool.badge {
        head.push(Span::styled(format!("  {badge}"), theme::label()));
    }
    out.push(rail_line(rail, 0, head));

    if let Some(result) = &tool.result {
        let mut rows = rail_text(result, width, rail, theme::bold());
        if let Some(meta) = &tool.result_meta {
            // Rides on the last line of the result so it stays on the headword row.
            if let Some(last) = rows.last_mut() {
                last.spans.push(Span::styled(format!("  {meta}"), theme::muted()));
            }
        }
        out.extend(rows);
    }
    // 命中区间以块首行为基准，所以要记住详情开始前已经有几行。
    let head_rows = out.len();

    // Two columns when the terminal allows it: details on the left, examples on the
    // right. Narrow terminals stack the aside underneath, because side-by-side text
    // below ~96 columns wraps into unreadable ribbons.
    let aside_width = if tool.aside.is_empty() || width < 96 {
        0
    } else {
        // Roughly 40% for examples, but never so wide that the glosses get squeezed.
        ((width - RAIL_WIDTH) * 42 / 100).clamp(30, 54)
    };

    let left_width = if aside_width > 0 {
        width.saturating_sub(aside_width + 2)
    } else {
        width
    };

    let (mut left, mut hits) = rows_in(&tool.lines, left_width, Palette::plain());

    if aside_width > 0 {
        let right = detail_rows(&tool.aside, aside_width);
        out.extend(join_columns(rail, &mut left, right, left_width));
    } else {
        for row in left {
            out.push(rail_line(rail, 0, row));
        }
        if !tool.aside.is_empty() {
            out.push(rail_line(rail, 0, Vec::new()));
            for row in detail_rows(&tool.aside, width) {
                out.push(rail_line(rail, 0, row));
            }
        }
    }

    for hit in &mut hits.words {
        hit.row += head_rows;
        hit.start += RAIL_WIDTH as u16;
        hit.end += RAIL_WIDTH as u16;
    }
    for anchor in &mut hits.anchors {
        *anchor += head_rows;
    }

    (out, hits)
}

/// Styles for the transcript. Kept as a small struct so a future tinted variant
/// can swap the whole palette without touching every `match` arm.
#[derive(Clone, Copy)]
struct Palette {
    text: Style,
    muted: Style,
    accent: Style,
}

impl Palette {
    fn plain() -> Self {
        Self {
            text: theme::text(),
            muted: theme::muted(),
            accent: theme::value(),
        }
    }
}

/// Render `ToolLine`s into rows of spans, without the leading rail.
fn detail_rows(lines: &[ToolLine], width: usize) -> Vec<Vec<Span<'static>>> {
    rows_in(lines, width, Palette::plain()).0
}

fn rows_in(
    lines: &[ToolLine],
    width: usize,
    palette: Palette,
) -> (Vec<Vec<Span<'static>>>, BlockHits) {
    let inner = width.saturating_sub(RAIL_WIDTH).max(8);
    rows_with_inner(lines, inner, palette)
}

/// 同 [`rows_in`]，但宽度已经是内容宽度（不再扣掉轨道前缀）。
///
/// 双栏块要嵌套调用，所以把「扣前缀」这一步单独留在最外层。
fn rows_with_inner(
    lines: &[ToolLine],
    inner: usize,
    palette: Palette,
) -> (Vec<Vec<Span<'static>>>, BlockHits) {
    // Kv 的键列按本块里最长的键对齐，至少 14（老样子）、最多 24：
    // 写死 14 会把 `tencent_secret_key`（19）截断，看不出完整的 key 名。
    let kv_key_width = lines
        .iter()
        .filter_map(|line| match line {
            ToolLine::Kv { key, .. } => Some(display_width(key)),
            _ => None,
        })
        .max()
        .unwrap_or(14)
        .clamp(14, 24)
        .min(inner.saturating_sub(4));
    let mut rows: Vec<Vec<Span<'static>>> = Vec::new();
    let mut hits = BlockHits::default();

    let mut cursor = 0;
    while cursor < lines.len() {
        // Phrases are a set, not a list: gather the whole run so one column width
        // fits all of them, which is what makes it read as a table.
        if matches!(lines[cursor], ToolLine::Phrase { .. }) {
            let mut entries: Vec<(&str, &str)> = Vec::new();
            while let Some(ToolLine::Phrase { phrase, gloss }) = lines.get(cursor) {
                entries.push((phrase.as_str(), gloss.as_str()));
                cursor += 1;
            }
            rows.extend(phrase_table(&entries, inner));
            continue;
        }

        match &lines[cursor] {
            ToolLine::Text(text) => {
                for piece in wrap(text, inner) {
                    rows.push(vec![Span::styled(piece, palette.text)]);
                }
            }
            ToolLine::Muted(text) => {
                for piece in wrap(text, inner) {
                    rows.push(vec![Span::styled(piece, palette.muted)]);
                }
            }
            ToolLine::ReadingTranslation { text, active } => {
                // 英文段落每行都有 2 格悬挂缩进（paragraph_rows 的 INDENT），
                // 译文也必须**每一行**缩进 2：只在整段开头加前缀的话，
                // 换行后的第二行会顶格，和原文对不齐。
                const INDENT: usize = 2;
                for piece in wrap(text.trim(), inner.saturating_sub(INDENT)) {
                    let line = format!("  {piece}");
                    let mut style = theme::muted();
                    if *active {
                        style = style.bg(theme::READING_BG);
                    }
                    let width = display_width(&line);
                    let mut row = vec![Span::styled(line, style)];
                    if *active && width < inner {
                        row.push(Span::styled(
                            " ".repeat(inner - width),
                            theme::reading_fill(),
                        ));
                    }
                    rows.push(row);
                }
            }
            ToolLine::Accent(text) => {
                for piece in wrap(text, inner) {
                    rows.push(vec![Span::styled(piece, palette.accent)]);
                }
            }
            ToolLine::PhraseInline { phrase, gloss } => {
                rows.extend(phrase_inline_rows(phrase, gloss, inner));
            }
            ToolLine::Kv { key, value } => {
                // Values can be full sentences (Wiktionary glosses), so they wrap
                // under the key column instead of running off the card.
                let key_width = kv_key_width;
                let key_text = truncate(key, key_width);
                let wrapped = wrap(value, inner.saturating_sub(key_width + 2).max(8));
                for (i, piece) in wrapped.iter().enumerate() {
                    let lead = if i == 0 {
                        pad_right(&key_text, key_width)
                    } else {
                        " ".repeat(key_width)
                    };
                    rows.push(vec![
                        Span::styled(lead, palette.muted),
                        Span::styled("  ", Style::default()),
                        Span::styled(piece.clone(), palette.text),
                    ]);
                }
            }
            ToolLine::Code(block) => {
                rows.extend(code_rows(block, inner));
            }
            ToolLine::Bar { label, value, max } => {
                const BAR_WIDTH: usize = 10;
                let filled = if *max == 0 || *value == 0 {
                    0
                } else {
                    (((*value as f64 / *max as f64) * BAR_WIDTH as f64).round() as usize)
                        .clamp(1, BAR_WIDTH)
                };
                rows.push(vec![
                    Span::styled(format!("{label}  "), palette.muted),
                    Span::styled("█".repeat(filled), theme::accent_plain()),
                    Span::styled("·".repeat(BAR_WIDTH.saturating_sub(filled)), theme::faint()),
                    Span::styled(format!("  {value}"), palette.muted),
                ]);
            }
            ToolLine::Example {
                index,
                en,
                zh,
                highlight,
                source,
            } => {
                rows.extend(example_rows(
                    *index,
                    en,
                    zh.as_deref(),
                    highlight.as_deref(),
                    source.as_deref(),
                    inner,
                ));
            }
            ToolLine::Sense { label, text } => {
                rows.extend(sense_rows(label, text, inner));
            }
            ToolLine::Paragraph {
                pieces,
                index,
                active,
            } => {
                let (paragraph, boxes) = paragraph_rows(pieces, inner, *active);
                let base = rows.len();
                for hit in boxes {
                    hits.words.push(WordBox {
                        row: base + hit.row,
                        start: hit.start,
                        end: hit.end,
                        token: hit.token,
                        paragraph: *index,
                    });
                }
                rows.extend(paragraph);
            }
            ToolLine::ReadingProgress {
                value,
                max,
                complete,
            } => {
                const BAR_WIDTH: usize = 24;
                let filled = if *max == 0 {
                    0
                } else {
                    ((*value as usize * BAR_WIDTH) / *max as usize).min(BAR_WIDTH)
                };
                let style = if *complete {
                    theme::accent_plain()
                } else {
                    theme::faint()
                };
                rows.push(vec![
                    Span::styled("  ".to_string(), theme::faint()),
                    Span::styled("━".repeat(filled), style),
                    Span::styled("─".repeat(BAR_WIDTH - filled), theme::faint()),
                ]);
            }
            ToolLine::Split { left, right } => {
                let base = rows.len();
                // 右侧至少要 28 列才有意义；不够就把右栏折到下方，而不是挤成一团。
                let right_width = if inner >= 64 {
                    ((inner - 2) * 42 / 100).clamp(28, 46)
                } else {
                    0
                };

                if right_width == 0 {
                    let (left_rows, left_hits) = rows_with_inner(left, inner, palette);
                    for hit in left_hits.words {
                        hits.words.push(WordBox {
                            row: base + hit.row,
                            ..hit
                        });
                    }
                    rows.extend(left_rows);
                    rows.push(Vec::new());
                    let right_base = rows.len();
                    let (right_rows, right_hits) = rows_with_inner(right, inner, palette);
                    for hit in right_hits.words {
                        hits.words.push(WordBox {
                            row: right_base + hit.row,
                            ..hit
                        });
                    }
                    rows.extend(right_rows);
                } else {
                    let left_width = inner.saturating_sub(right_width + 3).max(8);
                    let (left_rows, left_hits) = rows_with_inner(left, left_width, palette);
                    let (right_rows, right_hits) = rows_with_inner(right, right_width, palette);
                    for hit in left_hits.words {
                        hits.words.push(WordBox {
                            row: base + hit.row,
                            ..hit
                        });
                    }
                    for hit in right_hits.words {
                        hits.words.push(WordBox {
                            row: base + hit.row,
                            start: hit.start + left_width as u16 + 3,
                            end: hit.end + left_width as u16 + 3,
                            ..hit
                        });
                    }

                    let total = left_rows.len().max(right_rows.len());
                    for index in 0..total {
                        let mut spans = left_rows.get(index).cloned().unwrap_or_default();
                        let used = row_width(&spans);
                        if used < left_width {
                            spans.push(Span::styled(
                                " ".repeat(left_width - used),
                                Style::default(),
                            ));
                        }
                        spans.push(Span::styled("   ", Style::default()));
                        if let Some(right_row) = right_rows.get(index) {
                            spans.extend(right_row.clone());
                        }
                        rows.push(spans);
                    }
                }
            }
            ToolLine::Anchor(text) => {
                hits.anchors.push(rows.len());
                for piece in wrap(text, inner) {
                    rows.push(vec![Span::styled(piece, palette.muted)]);
                }
            }
            ToolLine::Pick {
                index,
                lemma,
                gloss,
                marked,
            } => {
                rows.extend(pick_rows(*index, lemma, gloss, *marked, inner));
            }
            ToolLine::Phrase { .. } => unreachable!("handled as a run above"),
            ToolLine::Gloss { text, tags } => {
                rows.extend(gloss_rows(text, tags, inner));
            }
            ToolLine::Rating { selected } => {
                let mut spans = Vec::new();
                for (index, rating) in Rating::all().iter().enumerate() {
                    if index > 0 {
                        spans.push(Span::styled("   ", Style::default()));
                    }
                    let chosen = *selected == Some(*rating);
                    let label = if chosen {
                        format!("[{} {}]", rating.key(), rating.label().to_lowercase())
                    } else {
                        format!(" {} {}", rating.key(), rating.label().to_lowercase())
                    };
                    let style = if chosen {
                        theme::accent()
                    } else {
                        palette.muted
                    };
                    spans.push(Span::styled(label, style));
                }
                rows.push(spans);
            }
            ToolLine::Spacer => rows.push(Vec::new()),
        }
        cursor += 1;
    }

    (rows, hits)
}

/// Render morphology as a code block:
///
/// ```text
/// hopeless(hope : root, -less : suffix) {
///     hope  -> to hope
///     -less -> lacking (something)
/// }  // Wiktionary {{af}}
/// ```
///
/// The panel tint is applied to every row here, so the block reads as one solid
/// rectangle rather than a run of coloured text.
fn code_rows(block: &CodeBlock, inner: usize) -> Vec<Vec<Span<'static>>> {
    // One column of padding on each side keeps the tint off the glyphs.
    let content = inner.saturating_sub(2).max(8);
    let mut rows: Vec<Vec<Span<'static>>> = Vec::new();

    // Signature: `name (part : kind, part : kind) {`
    // A space before the paren keeps the name from touching the bracket.
    let mut signature: Vec<Span<'static>> = vec![
        Span::styled(block.name.clone(), theme::code_fn()),
        Span::styled(" ", theme::code_punct()),
        Span::styled("(", theme::code_punct()),
    ];
    for (index, (part, kind)) in block.parts.iter().enumerate() {
        if index > 0 {
            signature.push(Span::styled(", ", theme::code_punct()));
        }
        signature.push(Span::styled(part.clone(), theme::code_param()));
        signature.push(Span::styled(" : ", theme::code_punct()));
        signature.push(Span::styled(kind.clone(), theme::code_type()));
    }
    signature.push(Span::styled(") {", theme::code_punct()));
    rows.extend(wrap_spans(&signature, content));

    // Blank line inside the opening brace, so the body does not crowd it.
    rows.push(Vec::new());

    // Body: indented `part -> gloss`, gloss wrapping under itself.
    let key_width = block
        .body
        .iter()
        .map(|(part, _)| display_width(part))
        .max()
        .unwrap_or(0)
        .clamp(4, 16);
    for (part, gloss) in &block.body {
        let lead = format!("    {} ", pad_right(part, key_width));
        let lead_width = display_width(&lead);
        let avail = content.saturating_sub(lead_width + 4).max(8);
        for (index, piece) in wrap(gloss, avail).into_iter().enumerate() {
            let head = if index == 0 {
                Span::styled(lead.clone(), theme::code_param())
            } else {
                Span::styled(" ".repeat(lead_width), theme::code_param())
            };
            let arrow = if index == 0 { "-> " } else { "   " };
            rows.push(vec![
                head,
                Span::styled(arrow, theme::code_punct()),
                Span::styled(piece, theme::code_string()),
            ]);
        }
    }

    // Blank line before the closing brace, mirroring the opening one.
    rows.push(Vec::new());

    // Closing brace plus attribution as a trailing comment.
    let mut close = vec![Span::styled("}", theme::code_punct())];
    if let Some(source) = &block.source {
        close.push(Span::styled("  //  ", theme::code_comment()));
        close.push(Span::styled(source.clone(), theme::code_comment()));
    }
    rows.extend(wrap_spans(&close, content));

    rows.into_iter().map(|row| pad_panel(row, inner)).collect()
}

/// Paint the panel tint behind a row and pad it out to the full width.
fn pad_panel(row: Vec<Span<'static>>, inner: usize) -> Vec<Span<'static>> {
    let used: usize = row.iter().map(|span| display_width(&span.content)).sum();
    let mut spans = vec![Span::styled(" ", theme::panel_fill())];
    for span in row {
        // Keep each token's foreground, add the panel background.
        spans.push(Span::styled(
            span.content.to_string(),
            span.style.patch(theme::panel_fill()),
        ));
    }
    let pad = inner.saturating_sub(used + 2);
    if pad > 0 {
        spans.push(Span::styled(" ".repeat(pad), theme::panel_fill()));
    }
    spans.push(Span::styled(" ", theme::panel_fill()));
    spans
}

/// One example: the English sentence (with the headword marked), then the
/// translation underneath in grey.
fn example_rows(
    index: usize,
    en: &str,
    zh: Option<&str>,
    highlight: Option<&str>,
    source: Option<&str>,
    width: usize,
) -> Vec<Vec<Span<'static>>> {    let mut rows = Vec::new();
    // `1 ` gutter, then a space: continuation lines align under the sentence, not
    // under the number.
    let gutter = format!("{index} ");
    let indent = display_width(&gutter);
    let body = width.saturating_sub(indent).max(8);
    let pad = Span::styled(" ".repeat(indent), Style::default());

    // Wrap first, then colour: colouring before wrapping would split a highlighted
    // word across lines and lose the span boundary.
    let segments = highlighted_segments(en, highlight);
    for (line_no, row) in wrap_spans(&segments, body).into_iter().enumerate() {
        let lead = if line_no == 0 {
            Span::styled(gutter.clone(), theme::muted())
        } else {
            pad.clone()
        };
        let mut spans = vec![lead];
        spans.extend(row);
        rows.push(spans);
    }

    if let Some(zh) = zh {
        for piece in wrap(zh, body) {
            rows.push(vec![pad.clone(), Span::styled(piece, theme::muted())]);
        }
    }
    // 来源标注（AI 补录的例句）：一行小字，老例句没有来源就不显示。
    if let Some(source) = source {
        rows.push(vec![
            pad.clone(),
            Span::styled(format!("· {source}"), theme::faint()),
        ]);
    }

    rows
}

/// One dictionary sense: `n.   银行, 堤, 岸`, wrapping under the gloss column.
///
/// The label is the part of speech, or the bracketed domain tag (`[医]`) for a
/// secondary sense.
fn sense_rows(label: &str, text: &str, width: usize) -> Vec<Vec<Span<'static>>> {    // Wide enough for `[网络]`, narrow enough to leave room for the gloss.
    const LABEL_WIDTH: usize = 6;
    let lead = format!("{} ", pad_right(label, LABEL_WIDTH));
    let lead_width = display_width(&lead);
    let body = width.saturating_sub(lead_width + 2).max(8);

    let mut rows = Vec::new();
    for (line_no, piece) in wrap(text, body).into_iter().enumerate() {
        let head = if line_no == 0 {
            Span::styled(lead.clone(), theme::muted())
        } else {
            Span::styled(" ".repeat(lead_width), Style::default())
        };
        rows.push(vec![head, Span::styled(piece, theme::text())]);
    }
    rows
}

/// 窄栏里的词组：`for the sake of → 为了`，放不下就续行。
fn phrase_inline_rows(phrase: &str, gloss: &str, width: usize) -> Vec<Vec<Span<'static>>> {
    let mut spans = vec![Span::styled(phrase.to_string(), theme::value())];
    if !gloss.trim().is_empty() {
        spans.push(Span::styled(" → ", theme::faint()));
        spans.push(Span::styled(gloss.trim().to_string(), theme::muted()));
    }
    wrap_spans(&spans, width)
}

/// 窄栏里的词组：`for the sake of → 为了`，放不下就续行。
fn compact_phrases(entries: &[(&str, &str)], width: usize) -> Vec<Vec<Span<'static>>> {
    let mut rows: Vec<Vec<Span<'static>>> = Vec::new();
    for (index, (phrase, gloss)) in entries.iter().enumerate() {
        if index > 0 {
            rows.push(Vec::new());
        }
        let mut spans = vec![Span::styled((*phrase).to_string(), theme::value())];
        if !gloss.trim().is_empty() {
            spans.push(Span::styled(" → ", theme::faint()));
            spans.push(Span::styled(gloss.trim().to_string(), theme::muted()));
        }
        rows.extend(wrap_spans(&spans, width));
    }
    rows
}

/// Fixed expressions as a boxed two-column table.
///
/// ```text
/// ┌─────────────────┬────────────────────────┐
/// │ phrase          │ meaning                │
/// ├─────────────────┼────────────────────────┤
/// │ for the sake of │ 为了；为了……的缘故     │
/// │ for God's sake  │ 看在上帝面上, 千万     │
/// └─────────────────┴────────────────────────┘
/// ```
///
/// The header names both columns, so the caller must not also print a `phrases`
/// label above it. Box-drawing glyphs are single-width, so a full frame aligns
/// cleanly; every row is padded to the same display width, which is what keeps
/// the right wall straight when a cell holds CJK text.
fn phrase_table(entries: &[(&str, &str)], width: usize) -> Vec<Vec<Span<'static>>> {
    /// Space on each side of a cell's text.
    const PAD: usize = 1;
    /// Two inner walls + two outer walls + PAD on both sides of both cells.
    const FRAME: usize = 4 + 4 * PAD;

    let mut rows: Vec<Vec<Span<'static>>> = Vec::new();
    if entries.is_empty() {
        return rows;
    }

    // 侧栏只有二三十列时，框线本身就要占掉一半，读起来像一堵墙。
    // 窄处改成一行一条 `phrase → meaning`，靠换行对齐。
    if width < 44 {
        return compact_phrases(entries, width);
    }

    let usable = width.saturating_sub(FRAME).max(16);
    let widest = entries
        .iter()
        .map(|(phrase, _)| display_width(phrase))
        .max()
        .unwrap_or(0);
    // The phrase column hugs its longest entry but never takes more than half the
    // table: the meaning is the part people actually read.
    let phrase_width = widest.clamp(8, (usable / 2).max(8));

    // Same idea on the other side: a table that spans the whole card for two short
    // glosses reads as a stray box. Long glosses still wrap inside the available
    // room.
    let room = usable.saturating_sub(phrase_width).max(8);
    let natural = entries
        .iter()
        .map(|(_, gloss)| display_width(gloss.trim()))
        .max()
        .unwrap_or(0)
        .max("meaning".len());
    let meaning_width = natural.clamp(8, room);

    let rule = |left: char, mid: char, right: char| -> Vec<Span<'static>> {
        vec![Span::styled(
            format!(
                "{left}{}{mid}{}{right}",
                "─".repeat(phrase_width + 2 * PAD),
                "─".repeat(meaning_width + 2 * PAD),
            ),
            theme::faint(),
        )]
    };

    let cell = |key: &str, value: &str, key_style: Style, value_style: Style| {
        vec![
            Span::styled("│", theme::faint()),
            Span::styled(" ".repeat(PAD), Style::default()),
            Span::styled(pad_right(key, phrase_width), key_style),
            Span::styled(" ".repeat(PAD), Style::default()),
            Span::styled("│", theme::faint()),
            Span::styled(" ".repeat(PAD), Style::default()),
            Span::styled(pad_right(value, meaning_width), value_style),
            Span::styled(" ".repeat(PAD), Style::default()),
            Span::styled("│", theme::faint()),
        ]
    };

    rows.push(rule('┌', '┬', '┐'));
    rows.push(cell("phrase", "meaning", theme::label(), theme::label()));
    rows.push(rule('├', '┼', '┤'));

    for (phrase, gloss) in entries {
        let left = wrap(phrase, phrase_width);
        let right = if gloss.trim().is_empty() {
            Vec::new()
        } else {
            wrap(gloss, meaning_width)
        };
        for line_no in 0..left.len().max(right.len()) {
            let key = left.get(line_no).map(String::as_str).unwrap_or("");
            let value = right.get(line_no).map(String::as_str).unwrap_or("");
            rows.push(cell(key, value, theme::value(), theme::text()));
        }
    }

    rows.push(rule('└', '┴', '┘'));
    rows
}

/// 阅读段落：正文色、标记词用强调色、选中词反显。
///
/// 同时回报每个词的位置（行号相对段落首行，列号含行首缩进），鼠标点击据此
/// 换算成「第几个词」。行号不含轨道前缀所在的行，由调用方补。
fn paragraph_rows(
    pieces: &[qe_core::reading::Piece],
    width: usize,
    active: bool,
) -> (Vec<Vec<Span<'static>>>, Vec<WordBox>) {
    const INDENT: usize = 2;

    // The paragraph content starts after the two-character indent. Layout
    // against the remaining width so the last word is never clipped by the
    // rail/indent area.
    let laid_out = qe_core::reading::layout_pieces(pieces, width.saturating_sub(INDENT));
    let mut out: Vec<Vec<Span<'static>>> = Vec::with_capacity(laid_out.len());
    let mut hits: Vec<WordBox> = Vec::new();

    for (row_index, row) in laid_out.iter().enumerate() {
        if row.is_empty() {
            let style = if active {
                theme::reading_fill()
            } else {
                Style::default()
            };
            out.push(vec![
                Span::styled(" ".repeat(INDENT), style),
                Span::styled(" ".repeat(width.saturating_sub(INDENT)), style),
            ]);
            continue;
        }
        let row_style = if active {
            theme::reading_fill()
        } else {
            Style::default()
        };
        let mut spans: Vec<Span<'static>> = vec![Span::styled(" ".repeat(INDENT), row_style)];
        let mut column = INDENT;
        for piece in row {
            let mut style = match piece.kind {
                qe_core::reading::PieceKind::Plain => theme::text(),
                qe_core::reading::PieceKind::Marked => theme::mark(),
                qe_core::reading::PieceKind::Focus => theme::focus(),
            };
            if active && piece.kind != qe_core::reading::PieceKind::Focus {
                style = style.bg(theme::READING_BG);
            }
            let width = display_width(&piece.text);
            if let Some(token) = piece.token {
                push_hit(
                    &mut hits,
                    row_index,
                    column as u16,
                    (column + width) as u16,
                    token,
                );
            }
            column += width;
            spans.push(Span::styled(piece.text.clone(), style));
        }
        if active && column < width {
            spans.push(Span::styled(
                " ".repeat(width - column),
                theme::reading_fill(),
            ));
        }
        out.push(spans);
    }

    (out, hits)
}

/// 同一个词被切成相邻几段时合成一个命中区间；同一行里重复出现的同一个词不合并。
fn push_hit(hits: &mut Vec<WordBox>, row: usize, start: u16, end: u16, token: usize) {
    if let Some(last) = hits.last_mut() {
        if last.row == row && last.token == token && last.end == start {
            last.end = end;
            return;
        }
    }
    hits.push(WordBox {
        row,
        start,
        end,
        token,
        paragraph: None,
    });
}

/// 候选词行：`1 tyranny   n. 专制, 暴政   ●`（● 表示已标记）。
fn pick_rows(
    index: usize,
    lemma: &str,
    gloss: &str,
    marked: bool,
    width: usize,
) -> Vec<Vec<Span<'static>>> {
    const INDENT: usize = 2;
    const NUM_WIDTH: usize = 2;
    let lemma_width = display_width(lemma).clamp(6, 20);
    let lead_width = INDENT + NUM_WIDTH + lemma_width + 2;
    let body = width.saturating_sub(lead_width + 3).max(8);

    let marker = if marked { " ●" } else { "" };
    let mut rows = Vec::new();
    if gloss.trim().is_empty() {
        rows.push(vec![
            Span::styled(" ".repeat(INDENT), Style::default()),
            Span::styled(format!("{:<NUM_WIDTH$}", index), theme::faint()),
            Span::styled(pad_right(lemma, lemma_width), theme::value()),
            Span::styled("  ", Style::default()),
            Span::styled("(no entry)", theme::faint()),
            Span::styled(marker.to_string(), theme::accent()),
        ]);
        return rows;
    }
    for (line_no, piece) in wrap(gloss, body).into_iter().enumerate() {
        let lead = if line_no == 0 {
            vec![
                Span::styled(" ".repeat(INDENT), Style::default()),
                Span::styled(format!("{:<NUM_WIDTH$}", index), theme::faint()),
                Span::styled(pad_right(lemma, lemma_width), theme::value()),
                Span::styled("  ", Style::default()),
            ]
        } else {
            vec![Span::styled(" ".repeat(lead_width), Style::default())]
        };
        let mut row = lead;
        row.push(Span::styled(piece, theme::muted()));
        if line_no == 0 && marked {
            row.push(Span::styled(marker.to_string(), theme::accent()));
        }
        rows.push(row);
    }
    rows
}

/// One English gloss: `• Japanese rice wine   archaic`.
fn gloss_rows(text: &str, tags: &[String], width: usize) -> Vec<Vec<Span<'static>>> {    const BULLET: &str = "  • ";
    let suffix = if tags.is_empty() {
        String::new()
    } else {
        format!("  [{}]", tags.join(", "))
    };
    let suffix_width = display_width(&suffix);
    let body = width
        .saturating_sub(display_width(BULLET) + suffix_width)
        .max(8);

    let mut rows = Vec::new();
    for (line_no, piece) in wrap(text, body).into_iter().enumerate() {
        let lead = if line_no == 0 {
            Span::styled(BULLET.to_string(), theme::faint())
        } else {
            Span::styled(" ".repeat(display_width(BULLET)), Style::default())
        };
        let mut row = vec![lead, Span::styled(piece, theme::text())];
        // Tags ride on the last line so they stay next to the text they describe.
        if line_no + 1 == wrap(text, body).len() && !suffix.is_empty() {
            row.push(Span::styled(suffix.clone(), theme::muted()));
        }
        rows.push(row);
    }
    rows
}

/// Split a sentence into styled pieces, marking the headword and its inflections.
fn highlighted_segments(text: &str, highlight: Option<&str>) -> Vec<Span<'static>> {
    let Some(lemma) = highlight.filter(|l| !l.is_empty()) else {
        return vec![Span::styled(text.to_string(), theme::text())];
    };

    let mut spans = Vec::new();
    for (is_word, run) in text_runs(text) {
        if is_word && matches_headword(&run, lemma) {
            spans.push(Span::styled(run, theme::mark()));
        } else {
            spans.push(Span::styled(run, theme::text()));
        }
    }
    spans
}

/// Group the text into alternating word and non-word runs so styles can be applied
/// per word without breaking the surrounding punctuation.
fn text_runs(text: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = Vec::new();
    for ch in text.chars() {
        let is_word = ch.is_alphanumeric() || ch == '\'' || ch == '-';
        match out.last_mut() {
            Some((kind, run)) if *kind == is_word => run.push(ch),
            _ => out.push((is_word, ch.to_string())),
        }
    }
    out
}

/// Does `token` refer to `lemma`? Accepts the common English inflections.
fn matches_headword(token: &str, lemma: &str) -> bool {
    let token = token
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    let lemma = lemma.trim().to_lowercase();
    if token.is_empty() || lemma.is_empty() {
        return false;
    }
    if token == lemma {
        return true;
    }
    // Only inflect when the token actually starts with the lemma.
    let Some(rest) = token.strip_prefix(lemma.as_str()) else {
        return false;
    };
    matches!(rest, "s" | "es" | "ed" | "d" | "ing" | "er" | "est" | "ly" | "ies")
        // `happy` → `happier`: the stem drops a `y`.
        || (lemma.ends_with('y') && token.starts_with(&lemma[..lemma.len() - 1]))
        // `run` → `running`: the final consonant doubles.
        || {
            lemma.chars().last().map(|c| c.is_alphabetic()).unwrap_or(false)
                && rest.starts_with('s') == false
                && token
                    .strip_prefix(&format!("{}{}", lemma, lemma.chars().last().unwrap()))
                    .map(|tail| matches!(tail, "ed" | "ing" | "er" | "est"))
                    .unwrap_or(false)
        }
}

/// Wrap already-styled spans to `max` columns, keeping each span's style.
/// Wrap styled text on word boundaries.
///
/// `wrap` cannot be used for highlighted sentences, because splitting a string
/// would lose the span styles. This flattens the spans to styled characters, runs
/// the same greedy word-wrap as `wrap`, then re-groups runs that share a style.
fn wrap_spans(spans: &[Span<'static>], max: usize) -> Vec<Vec<Span<'static>>> {
    let max = max.max(8);
    let flat: Vec<(char, Style)> = spans
        .iter()
        .flat_map(|span| span.content.chars().map(move |ch| (ch, span.style)))
        .collect();

    if flat.is_empty() {
        return vec![Vec::new()];
    }

    let mut rows: Vec<Vec<Span<'static>>> = Vec::new();
    let mut line: Vec<(char, Style)> = Vec::new();
    let mut width = 0usize;
    let mut last_space: Option<usize> = None;

    for (ch, style) in flat {
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
        if width + cw > max && width > 0 {
            match last_space {
                // Break at the last space, dropping it; the remainder starts the
                // next line.
                Some(index) if index > 0 => {
                    let rest = line.split_off(index + 1);
                    line.truncate(index);
                    rows.push(coalesce(&line));
                    line = rest;
                }
                // A single word longer than the line: hard break, unavoidable.
                _ => {
                    rows.push(coalesce(&line));
                    line.clear();
                }
            }
            width = line
                .iter()
                .map(|(c, _)| UnicodeWidthChar::width(*c).unwrap_or(0))
                .sum();
            last_space = line.iter().rposition(|(c, _)| *c == ' ');
        }

        line.push((ch, style));
        width += cw;
        if ch == ' ' {
            last_space = Some(line.len() - 1);
        }
    }

    if !line.is_empty() {
        rows.push(coalesce(&line));
    }
    if rows.is_empty() {
        rows.push(Vec::new());
    }
    rows
}

/// Merge consecutive characters that share a style back into spans.
fn coalesce(chars: &[(char, Style)]) -> Vec<Span<'static>> {
    let mut out: Vec<Span<'static>> = Vec::new();
    let mut buffer = String::new();
    let mut current: Option<Style> = None;

    for (ch, style) in chars {
        match current {
            Some(active) if active == *style => buffer.push(*ch),
            Some(active) => {
                out.push(Span::styled(std::mem::take(&mut buffer), active));
                buffer.push(*ch);
                current = Some(*style);
            }
            None => {
                buffer.push(*ch);
                current = Some(*style);
            }
        }
    }

    if let Some(active) = current {
        if !buffer.is_empty() {
            out.push(Span::styled(buffer, active));
        }
    }
    out
}

fn row_width(spans: &[Span<'static>]) -> usize {
    spans.iter().map(|s| display_width(&s.content)).sum()
}

/// Lay the left and right columns out side by side, padding the left one out to a
/// fixed width so the right column stays aligned.
fn join_columns(
    rail: Style,
    left: &mut Vec<Vec<Span<'static>>>,
    right: Vec<Vec<Span<'static>>>,
    left_width: usize,
) -> Vec<Line<'static>> {
    let rows = left.len().max(right.len());
    let mut out = Vec::with_capacity(rows);

    for index in 0..rows {
        let mut spans = Vec::new();
        if let Some(row) = left.get_mut(index) {
            let used = row_width(row);
            spans.append(row);
            if used < left_width {
                spans.push(Span::styled(" ".repeat(left_width - used), Style::default()));
            }
        } else {
            spans.push(Span::styled(" ".repeat(left_width), Style::default()));
        }
        spans.push(Span::styled("│ ", theme::faint()));
        if let Some(row) = right.get(index) {
            spans.extend(row.clone());
        }
        out.push(rail_line(rail, 0, spans));
    }

    out
}


fn table_lines(table: &TableView, width: usize) -> Vec<Line<'static>> {
    let rail = theme::faint();
    let mut out = Vec::new();
    if let Some(caption) = &table.caption {
        out.extend(rail_text(caption, width, rail, theme::muted()));
    }

    let cols = table
        .headers
        .len()
        .max(table.rows.iter().map(|r| r.len()).max().unwrap_or(0));
    if cols == 0 {
        if let Some(footer) = &table.footer {
            out.extend(rail_text(footer, width, rail, theme::muted()));
        }
        return out;
    }

    let mut widths: Vec<usize> = (0..cols)
        .map(|i| {
            let header = table.headers.get(i).map(String::as_str).unwrap_or("");
            let mut w = display_width(header);
            for row in &table.rows {
                if let Some(cell) = row.get(i) {
                    w = w.max(display_width(cell));
                }
            }
            w.min(32)
        })
        .collect();

    let spacing = 2 * cols.saturating_sub(1);
    let budget = width.saturating_sub(RAIL_WIDTH).max(16);
    while widths.iter().sum::<usize>() + spacing > budget {
        if let Some((idx, _)) = widths.iter().enumerate().max_by_key(|(_, w)| **w) {
            if widths[idx] <= 5 {
                break;
            }
            widths[idx] -= 1;
        } else {
            break;
        }
    }

    let render_row = |cells: &[String], style: Style| -> Line<'static> {
        let mut spans = Vec::new();
        for i in 0..cols {
            if i > 0 {
                spans.push(Span::styled("  ", Style::default()));
            }
            let cell = cells
                .get(i)
                .map(|c| truncate(c, widths[i]))
                .unwrap_or_default();
            let padded = if table.right_align.get(i).copied().unwrap_or(false) {
                pad_left(&cell, widths[i])
            } else {
                pad_right(&cell, widths[i])
            };
            spans.push(Span::styled(padded, style));
        }
        rail_line(rail, 0, spans)
    };

    if !table.headers.is_empty() {
        out.push(render_row(&table.headers, theme::muted()));
    }
    for row in &table.rows {
        out.push(render_row(row, theme::text()));
    }
    if let Some(footer) = &table.footer {
        out.push(rail_line(rail, 0, Vec::new()));
        out.extend(rail_text(footer, width, rail, theme::muted()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_cuts_lines_at_a_character_budget() {
        // 三行共 26 字符。
        let lines = || {
            vec![
                Line::from("abcdefghij"),
                Line::from("klmnopqrst"),
                Line::from("uvwxyz"),
            ]
        };

        // 进度 0.5 → 13 字符：第一行整行 + 第二行前 3 个。
        let cut = stream_cut(lines(), 0.5);
        assert_eq!(cut.len(), 2);
        assert_eq!(cut[0].spans[0].content, "abcdefghij");
        assert_eq!(cut[1].spans[0].content, "klm");

        // 进度 0.75 → 19 字符：第二行裁到 9 个，不留半个字。
        let cut = stream_cut(lines(), 0.75);
        assert_eq!(cut.len(), 2);
        assert_eq!(cut[1].spans[0].content, "klmnopqrs");

        // 进度 0 → 下限 12 字符：第一帧先露出词头，不白屏。
        let cut = stream_cut(lines(), 0.0);
        assert_eq!(cut.len(), 2);
        assert_eq!(cut[1].spans[0].content, "kl");

        // 出齐 → 原样。
        let cut = stream_cut(lines(), 1.0);
        assert_eq!(cut.len(), 3);

        // 内容比下限还短：原样返回，不越界。
        let tiny = vec![Line::from("hi")];
        let cut = stream_cut(tiny, 0.0);
        assert_eq!(cut.len(), 1);
        assert_eq!(cut[0].spans[0].content, "hi");
    }

    fn flat(lines: &[Line<'static>]) -> Vec<String> {
        lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn wraps_cjk_by_display_width() {
        let lines = wrap("这是一个用于测试换行的中文字符串", 8);
        assert!(lines.len() > 1);
        for line in lines {
            assert!(display_width(&line) <= 8);
        }
    }

    #[test]
    fn wraps_english_at_spaces() {
        let lines = wrap("the quick brown fox jumps over the lazy dog", 12);
        assert!(lines.iter().all(|line| display_width(line) <= 12));
        assert!(lines[0].ends_with("quick"));
    }

    #[test]
    fn truncate_respects_width() {
        let cut = truncate("abcdefghij", 5);
        assert_eq!(display_width(&cut), 5);
    }

    #[test]
    fn kv_key_column_widens_for_long_key_names() {
        // 写死 14 会把 `tencent_secret_key` 截成 `tencent_secre`，
        // 用户就认不出完整的 key 名了。
        let lines = vec![
            ToolLine::Kv {
                key: "tencent_secret_key".into(),
                value: "••••abcd  ·  keys.json".into(),
            },
            ToolLine::Kv {
                key: "baidu_app_id".into(),
                value: "••••6600  ·  env".into(),
            },
        ];
        let text = flatten(detail_rows(&lines, 60));
        assert!(
            text[0].starts_with("tencent_secret_key"),
            "完整 key 名不该被截断: {text:?}"
        );
        let value_col = text[0].find("••••").expect("value renders");
        assert_eq!(
            text[1].find("••••"),
            Some(value_col),
            "短 key 的值和长 key 的值对齐在同一列"
        );
    }

    fn flatten(rows: Vec<Vec<Span<'static>>>) -> Vec<String> {
        rows.into_iter()
            .map(|spans| spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn translations_wrap_with_the_same_hanging_indent_as_the_english() {
        // 英文段落每行都有 2 格悬挂缩进；译文换行后每行也必须有，
        // 否则第二行起顶格，和原文对不齐。
        let long = "  这是一段很长的中文翻译需要换行才能放下第二行甚至第三行也放不下继续写继续写继续写";
        let view = ToolView::new("read").line(ToolLine::ReadingTranslation {
            text: long.to_string(),
            active: false,
        });
        let (rows, _) = tool_lines_hits(&view, 24);
        let texts: Vec<String> = rows
            .iter()
            .map(|row| row.iter().map(|span| span.content.as_ref()).collect())
            .collect();
        // 第一行是块头 `│ read`，其余都是译文行。
        let body: Vec<&String> = texts.iter().skip(1).collect();
        assert!(body.len() >= 2, "得真的换行才测得到缩进：{texts:?}");
        for text in &body {
            // 行首是块轨线 `│ `，缩进紧跟其后——和英文段落（轨线 + INDENT）同构。
            let after_rail = text.strip_prefix("│ ").unwrap_or(text);
            assert!(after_rail.starts_with("  "), "每一行都要有 2 格缩进：{text:?}");
        }
        // 缩进后的正文起点 = 2，与英文段落的 INDENT 一致。
        let first = body[0].strip_prefix("│ ").unwrap_or(body[0]);
        assert!(first.starts_with("  这是"), "首行内容紧跟缩进：{first:?}");
    }

    #[test]
    fn a_phrase_without_a_gloss_still_renders_one_entry() {
        // 词典抽出来的搭配只有词组、没有释义，不能渲染出箭头或空单元格。
        let text = flatten(phrase_table(&[("for God's sake", "")], 60));
        let row = text
            .iter()
            .find(|line| line.contains("for God's sake"))
            .expect("the phrase gets a row");
        assert!(!row.contains("->"), "an empty meaning draws no arrow: {row}");
        assert!(
            row.ends_with('│'),
            "the empty cell is still framed: {row}"
        );
    }

    #[test]
    fn phrases_share_one_column_width() {
        // 每行宽度一致才算表格；原来逐行按自己的词长对齐，列位置跳来跳去。
        let text = flatten(phrase_table(
            &[
                ("for the sake of", "为了"),
                ("for God's sake", "看在上帝面上"),
                ("no matter how", ""),
            ],
            70,
        ));
        assert!(text[0].starts_with('┌'), "a box starts the table: {text:?}");
        assert!(text[0].ends_with('┐'), "{text:?}");
        assert!(text[1].contains("phrase") && text[1].contains("meaning"));
        assert!(text[2].starts_with('├') && text[2].ends_with('┤'));
        assert!(text.last().unwrap().starts_with('└'));

        let column = |line: &str| line.find('为').or_else(|| line.find("看在"));
        let a = column(&text[3]).expect("meaning column");
        let b = column(&text[4]).expect("meaning column");
        assert_eq!(a, b, "meanings line up: {text:?}");
    }

    #[test]
    fn every_table_row_has_the_same_display_width() {
        // 右墙歪了就是没对齐：CJK 是双宽，宽度必须按显示宽度算而不是字节数。
        let rows = phrase_table(
            &[
                ("for the sake of", "为了；为了……的缘故"),
                ("no matter how", ""),
                (
                    "a rather long phrase that must wrap",
                    "这是一条很长的释义，用来确认换行之后表格依然对齐",
                ),
            ],
            64,
        );
        let widths: Vec<usize> = rows
            .iter()
            .map(|spans| {
                spans
                    .iter()
                    .map(|span| display_width(&span.content))
                    .sum()
            })
            .collect();
        assert!(
            widths.iter().all(|w| *w == widths[0]),
            "ragged columns: {widths:?}"
        );
        assert!(widths[0] <= 64, "table overflows the card: {widths:?}");
    }

    #[test]
    fn tool_block_uses_agent_layout() {
        let mut word = qe_core::model::Word::new("inspect", "v. check");
        word.phonetic = Some("/ɪnˈspekt/".into());
        let state = qe_core::view::CardState::new(word, "new · 1/10");
        let text = flat(&message_lines(&Message::tool(ToolView::word_card(&state)), 80));
        assert_eq!(text[0], "│ word  new · 1/10");
        assert!(text[1].starts_with("│ inspect"), "got {:?}", text[1]);
        assert!(text.iter().all(|line| line.starts_with('│')), "every line rides the rail");
    }

    #[test]
    fn rating_row_marks_selection() {
        let mut word = qe_core::model::Word::new("inspect", "v. check");
        word.phonetic = Some("/ɪnˈspekt/".into());
        let state = qe_core::view::CardState::new(word, "1/10")
            .revealed()
            .graded(Rating::Good);
        let text = flat(&message_lines(&Message::tool(ToolView::word_card(&state)), 90));
        let row = text
            .iter()
            .find(|line| line.contains("again") && line.contains("easy"))
            .expect("rating row");
        assert!(row.contains("[3 good]"), "selection marker missing: {row}");
        assert!(!row.contains("[1 again]"), "only the chosen one is boxed: {row}");
    }

    #[test]
    fn user_and_agent_prefixes() {
        let user = flat(&message_lines(&Message::user("hello"), 80));
        assert_eq!(user[0], "› hello");
        let agent = flat(&message_lines(&Message::agent("ok"), 80));
        assert_eq!(agent[0], "│ ok");
    }

    #[test]
    fn a_card_message_renders_through_the_rail() {
        // Cards are stored as state and painted on demand, which is what lets
        // `m` fold or unfold the card in front of the reader.
        let mut word = qe_core::model::Word::new("sake", "n. 目的");
        word.glosses = vec![qe_core::text::Gloss::new("Rice wine.")];
        let state = qe_core::view::CardState::new(word, "1/9").revealed();

        let text = flat(&message_lines(&Message::card(state.clone()), 80));
        assert!(text[0].starts_with('│'));
        assert!(
            text.iter().any(|line| line.contains("more meanings · 1 · m")),
            "folded by default: {text:?}"
        );

        let mut open = state;
        open.expand_glosses = true;
        let text = flat(&message_lines(&Message::card(open), 80));
        assert!(text.iter().any(|line| line.contains("Rice wine.")));
    }

    #[test]
    fn a_sense_starts_with_its_label_not_a_number() {
        // 词性（或领域标签）在最前面，义项本身不编号。
        let word = qe_core::model::Word::new("bank", "n. 银行, 堤, 岸\n[医] 库");
        let state = qe_core::view::CardState::new(word, "lookup").revealed();
        let text = flat(&message_lines(&Message::card(state), 80));

        let row = text
            .iter()
            .find(|line| line.contains("银行"))
            .unwrap_or_else(|| panic!("sense row missing: {text:?}"));
        assert!(row.contains("│ n."), "label right after the rail: {row}");
        assert!(
            !row.contains("1 n.") && !row.contains("│ 1"),
            "no numbering: {row}"
        );
    }

    fn reading_session(mode: qe_core::reading::ReadMode) -> qe_core::reading::ReadingSession {
        let mut text = qe_core::reading::Text::new(
            "Why I Write",
            "From a very early age I knew I should be a writer.\n\nI had the lonely child's habit.",
        );
        text.translation = "从很小的时候，我就知道我要当作家。".to_string();
        let mut session = qe_core::reading::ReadingSession::new(text, mode, 0);
        session.mark("writer", None);
        session
    }

    #[test]
    fn intensive_mode_shows_the_translation_and_the_word_list() {
        let mut session = reading_session(qe_core::reading::ReadMode::Intensive);
        session.set_translation_shown(0, true);
        let candidates = vec![
            qe_core::view::Candidate {
                lemma: "writer".into(),
                gloss: "n. 作家".into(),
                marked: true,
            },
            qe_core::view::Candidate {
                lemma: "lonely".into(),
                gloss: "a. 孤独的".into(),
                marked: false,
            },
        ];
        let text = flat(&message_lines(
            &Message::tool(ToolView::reading_card(&session, &candidates, None)),
            80,
        ));
        let joined = text.join("\n");
        assert!(joined.contains("writer"), "marked word is in the paragraph");
        assert!(joined.contains("从很小的时候"), "translation body");
        assert!(joined.contains("1 writer"), "numbered picks: {joined}");
        assert!(joined.contains("●"), "marked picks carry a dot");
    }

    #[test]
    fn hiding_the_translation_leaves_the_paragraph_alone() {
        let session = reading_session(qe_core::reading::ReadMode::Intensive);
        let text = flat(&message_lines(
            &Message::tool(ToolView::reading_card(&session, &[], None)),
            80,
        ));
        let joined = text.join("\n");
        assert!(!joined.contains("从很小的时候"), "translation is hidden");
        assert!(joined.contains("writer"), "the paragraph is still there");
    }

    #[test]
    fn full_mode_renders_every_paragraph_without_a_word_list() {
        let session = reading_session(qe_core::reading::ReadMode::Full);
        let text = flat(&message_lines(
            &Message::tool(ToolView::reading_card(&session, &[], None)),
            80,
        ));
        let joined = text.join("\n");
        assert!(joined.contains("From a very early age"), "{joined}");
        assert!(joined.contains("lonely child's habit"), "second paragraph");
        assert!(
            !joined.contains("translation"),
            "full mode hides the translation until tab"
        );
        assert!(!joined.contains("words ·"), "no pick list in full mode");
        assert!(
            joined.contains("▸ 1/2"),
            "the current paragraph is marked: {joined}"
        );
    }

    #[test]
    fn full_mode_shows_translations_under_each_paragraph() {
        let mut session = reading_session(qe_core::reading::ReadMode::Full);
        for index in 0..session.total() {
            session.set_translation_shown(index, true);
        }
        let text = flat(&message_lines(
            &Message::tool(ToolView::reading_card(&session, &[], None)),
            80,
        ));
        let joined = text.join("\n");
        assert!(joined.contains("从很小的时候"), "translation per paragraph: {joined}");
    }

    #[test]
    fn the_word_panel_sits_under_the_current_paragraph_in_full_mode() {
        // 长文里说明块若挂在整篇末尾，等于要滚到底才看得见；它必须紧跟当前段。
        let mut session = reading_session(qe_core::reading::ReadMode::Full);
        session.focus_on(1);
        assert_eq!(session.paragraph, 0, "first paragraph is current");

        let mut word = qe_core::model::Word::new("from", "prep. 从");
        word.phonetic = Some("/frɒm/".into());
        let message = Message::tool(ToolView::reading_card(
            &session,
            &[],
            Some(("from", Some(&word))),
        ));
        let text = flat(&message_lines(&message, 80));

        let panel = text
            .iter()
            .position(|line| line.contains("prep.") && line.contains("从"))
            .unwrap_or_else(|| panic!("panel is missing: {text:?}"));
        let second = text
            .iter()
            .position(|line| line.contains("lonely child's habit"))
            .unwrap_or_else(|| panic!("second paragraph is missing: {text:?}"));
        assert!(
            panel < second,
            "the panel must come before the next paragraph: {text:?}"
        );
    }

    #[test]
    fn paragraph_words_report_hit_boxes() {
        // 点击选词靠这些命中区间，所以列号必须与画出来的位置一致。
        let session = reading_session(qe_core::reading::ReadMode::Intensive);
        let message = Message::tool(ToolView::reading_card(&session, &[], None));
        let (lines, hits) = message_lines_hits(&message, 80);
        assert!(!hits.words.is_empty(), "the paragraph must report word boxes");

        let first = hits.words[0];
        let row = &lines[first.row];
        let rendered: String = row.spans.iter().map(|span| span.content.as_ref()).collect();
        let chars: Vec<char> = rendered.chars().collect();
        let start = first.start as usize;
        let end = first.end as usize;
        let clicked: String = chars[start..end].iter().collect();
        assert_eq!(clicked, "From", "the box must sit on the word: {rendered:?}");

        // 词序号按出现顺序递增，且第一个词是 0。
        assert_eq!(first.token, 0);
        assert!(hits.words.windows(2).all(|pair| pair[1].token >= pair[0].token));
    }

    #[test]
    fn phrases_ride_alongside_the_definition_in_the_word_panel() {
        // 只有本段真的写着的词组才提示：读 `early` 时给出 `early age`，
        // 词条里另有 `early bird` 但这段没有，就不该出现。
        let mut session = reading_session(qe_core::reading::ReadMode::Intensive);
        session.focus_on(3); // early
        let mut word = qe_core::model::Word::new("early", "a. 早的");
        word.collocations = vec![
            qe_core::model::Collocation::new("early age", "早年"),
            qe_core::model::Collocation::new("early bird", "早起的人"),
        ];
        let message = Message::tool(ToolView::reading_card(
            &session,
            &[],
            Some(("early", Some(&word))),
        ));

        let wide = flat(&message_lines(&message, 100));
        // 词组从**第一行**开始，和词头并排：加标题会把它整体压下一行。
        let head_row = wide
            .iter()
            .position(|line| {
                line.trim_start_matches(['│', ' ']).starts_with("early")
                    && !line.contains("very early")
            })
            .unwrap_or_else(|| panic!("headword row is missing: {wide:?}"));
        assert!(
            wide[head_row].contains("early age"),
            "the phrase sits on the headword row, not one line below: {wide:?}"
        );
        let head = wide[head_row].find("early").expect("headword");
        let phrase = wide[head_row].find("early age").expect("phrase");
        assert!(
            head < phrase,
            "the phrase column sits right of the headword: {:?}",
            wide[head_row]
        );
        assert!(
            !wide.iter().any(|line| line.contains("early bird")),
            "a phrase absent from the paragraph is not listed: {wide:?}"
        );

        let narrow = flat(&message_lines(&message, 60));
        let phrase_row = narrow
            .iter()
            .position(|line| line.contains("早年"))
            .unwrap_or_else(|| panic!("the matched phrase is missing: {narrow:?}"));
        let sense_row = narrow
            .iter()
            .position(|line| line.contains("早的"))
            .expect("the sense is rendered");
        assert!(
            sense_row < phrase_row,
            "stacked below the definition when the terminal is narrow: {narrow:?}"
        );
    }

    #[test]
    fn a_word_whose_phrases_are_not_in_the_paragraph_shows_no_phrase_column() {
        let mut session = reading_session(qe_core::reading::ReadMode::Intensive);
        session.focus_on(3);
        let mut word = qe_core::model::Word::new("early", "a. 早的");
        word.collocations = vec![
            qe_core::model::Collocation::new("early bird", "早起的人"),
            qe_core::model::Collocation::new("early on", "在早期"),
        ];
        let message = Message::tool(ToolView::reading_card(
            &session,
            &[],
            Some(("early", Some(&word))),
        ));
        let text = flat(&message_lines(&message, 100));
        assert!(
            !text.iter().any(|line| line.contains("phrase")),
            "no phrase column when the paragraph does not use any: {text:?}"
        );
        assert!(!text.iter().any(|line| line.contains("early bird")));
    }

    #[test]
    fn a_word_without_phrases_has_no_phrase_column() {
        let mut session = reading_session(qe_core::reading::ReadMode::Intensive);
        session.focus_on(3);
        let word = qe_core::model::Word::new("writer", "n. 作家, 作者");
        let message = Message::tool(ToolView::reading_card(
            &session,
            &[],
            Some(("writer", Some(&word))),
        ));
        let text = flat(&message_lines(&message, 100));
        assert!(
            !text.iter().any(|line| line.contains("phrases")),
            "no phrases header when there is nothing to show: {text:?}"
        );
    }

    #[test]
    fn the_selected_word_is_drawn_in_the_focus_style() {
        let mut session = reading_session(qe_core::reading::ReadMode::Intensive);
        session.focus_on(3);
        let selected = session.focused_lemma().expect("a word is selected");

        let message = Message::tool(ToolView::reading_card(&session, &[], None));
        let (lines, hits) = message_lines_hits(&message, 80);
        let focused = hits
            .words
            .iter()
            .find(|hit| hit.token == 3)
            .expect("a box for the selected word");
        let row = &lines[focused.row];
        let chars: Vec<char> = row.spans.iter().flat_map(|s| s.content.chars()).collect();
        let clicked: String = chars[focused.start as usize..focused.end as usize]
            .iter()
            .collect();
        assert_eq!(clicked.to_ascii_lowercase(), selected);

        let span = row
            .spans
            .iter()
            .find(|span| span.content.contains(clicked.as_str()))
            .expect("the word is rendered");
        assert_ne!(
            span.style,
            theme::mark(),
            "selected words use focus styling, marked ones stay bold"
        );

        // 读者标记过的词仍用标记样式，两者不互相覆盖。
        let marked = row
            .spans
            .iter()
            .find(|span| span.content.contains("writer"))
            .expect("the marked word is drawn");
        assert_eq!(marked.style, theme::mark().bg(theme::READING_BG));
    }
}
