use crate::{FontId, GlyphId, Pixels, PlatformTextSystem, Point, SharedString, Size, point, px};
use collections::FxHashMap;
use parking_lot::{Mutex, RwLock, RwLockUpgradableReadGuard};
use smallvec::SmallVec;
use std::{
    borrow::Borrow,
    hash::{Hash, Hasher},
    ops::Range,
    sync::Arc,
};

use super::LineWrapper;

/// A laid out and styled line of text
#[derive(Default, Debug)]
pub struct LineLayout {
    /// The font size for this line
    pub font_size: Pixels,
    /// The width of the line
    pub width: Pixels,
    /// The ascent of the line
    pub ascent: Pixels,
    /// The descent of the line
    pub descent: Pixels,
    /// The shaped runs that make up this line
    pub runs: Vec<ShapedRun>,
    /// The length of the line in utf-8 bytes
    pub len: usize,
}

/// A run of text that has been shaped .
#[derive(Debug, Clone)]
pub struct ShapedRun {
    /// The font id for this run
    pub font_id: FontId,
    /// The glyphs that make up this run
    pub glyphs: Vec<ShapedGlyph>,
}

/// A single glyph, ready to paint.
#[derive(Clone, Debug)]
pub struct ShapedGlyph {
    /// The ID for this glyph, as determined by the text system.
    pub id: GlyphId,

    /// The position of this glyph in its containing line.
    pub position: Point<Pixels>,

    /// The index of this glyph in the original text.
    pub index: usize,

    /// Whether this glyph is an emoji
    pub is_emoji: bool,
}

impl LineLayout {
    /// The index for the character at the given x coordinate
    pub fn index_for_x(&self, x: Pixels) -> Option<usize> {
        if x >= self.width {
            None
        } else {
            for run in self.runs.iter().rev() {
                for glyph in run.glyphs.iter().rev() {
                    if glyph.position.x <= x {
                        return Some(glyph.index);
                    }
                }
            }
            Some(0)
        }
    }

    /// closest_index_for_x returns the character boundary closest to the given x coordinate
    /// (e.g. to handle aligning up/down arrow keys)
    pub fn closest_index_for_x(&self, x: Pixels) -> usize {
        let mut prev_index = 0;
        let mut prev_x = px(0.);

        for run in self.runs.iter() {
            for glyph in run.glyphs.iter() {
                if glyph.position.x >= x {
                    if glyph.position.x - x < x - prev_x {
                        return glyph.index;
                    } else {
                        return prev_index;
                    }
                }
                prev_index = glyph.index;
                prev_x = glyph.position.x;
            }
        }

        if self.len == 1 {
            if x > self.width / 2. {
                return 1;
            } else {
                return 0;
            }
        }

        self.len
    }

    /// The x position of the character at the given index
    pub fn x_for_index(&self, index: usize) -> Pixels {
        for run in &self.runs {
            for glyph in &run.glyphs {
                if glyph.index >= index {
                    return glyph.position.x;
                }
            }
        }
        self.width
    }

    /// The corresponding Font at the given index
    pub fn font_id_for_index(&self, index: usize) -> Option<FontId> {
        for run in &self.runs {
            for glyph in &run.glyphs {
                if glyph.index >= index {
                    return Some(run.font_id);
                }
            }
        }
        None
    }

    fn compute_wrap_boundaries(
        &self,
        text: &str,
        wrap_width: Pixels,
        max_lines: Option<usize>,
    ) -> SmallVec<[WrapBoundary; 1]> {
        let mut boundaries = SmallVec::new();
        let mut first_non_whitespace_ix = None;
        let mut last_candidate_ix = None;
        let mut last_candidate_x = px(0.);
        let mut last_boundary = WrapBoundary {
            run_ix: 0,
            glyph_ix: 0,
        };
        let mut last_boundary_x = px(0.);
        let mut prev_ch = '\0';
        let mut glyphs = self
            .runs
            .iter()
            .enumerate()
            .flat_map(move |(run_ix, run)| {
                run.glyphs.iter().enumerate().map(move |(glyph_ix, glyph)| {
                    let character = text[glyph.index..].chars().next().unwrap();
                    (
                        WrapBoundary { run_ix, glyph_ix },
                        character,
                        glyph.position.x,
                    )
                })
            })
            .peekable();

        while let Some((boundary, ch, x)) = glyphs.next() {
            if ch == '\n' {
                continue;
            }

            // Here is very similar to `LineWrapper::wrap_line` to determine text wrapping,
            // but there are some differences, so we have to duplicate the code here.
            if LineWrapper::is_word_char(ch) {
                if prev_ch == ' ' && ch != ' ' && first_non_whitespace_ix.is_some() {
                    last_candidate_ix = Some(boundary);
                    last_candidate_x = x;
                }
            } else {
                if ch != ' '
                    && first_non_whitespace_ix.is_some()
                    && LineWrapper::can_break_before(prev_ch, ch)
                {
                    last_candidate_ix = Some(boundary);
                    last_candidate_x = x;
                }
            }

            if ch != ' ' && first_non_whitespace_ix.is_none() {
                first_non_whitespace_ix = Some(boundary);
            }

            let next_x = glyphs.peek().map_or(self.width, |(_, _, x)| *x);
            let width = next_x - last_boundary_x;

            if width > wrap_width && boundary > last_boundary {
                // When used line_clamp, we should limit the number of lines.
                if let Some(max_lines) = max_lines
                    && boundaries.len() >= max_lines - 1
                {
                    break;
                }

                if let Some(last_candidate_ix) = last_candidate_ix.take() {
                    last_boundary = last_candidate_ix;
                    last_boundary_x = last_candidate_x;
                } else {
                    last_boundary = boundary;
                    last_boundary_x = x;
                }
                boundaries.push(last_boundary);
            }
            prev_ch = ch;
        }

        boundaries
    }
}

/// A line of text that has been wrapped to fit a given width
#[derive(Default, Debug)]
pub struct WrappedLineLayout {
    /// The line layout, pre-wrapping.
    pub unwrapped_layout: Arc<LineLayout>,

    /// The boundaries at which the line was wrapped
    pub wrap_boundaries: SmallVec<[WrapBoundary; 1]>,

    /// The width of the line, if it was wrapped
    pub wrap_width: Option<Pixels>,
}

/// A boundary at which a line was wrapped
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WrapBoundary {
    /// The index in the run just before the line was wrapped
    pub run_ix: usize,
    /// The index of the glyph just before the line was wrapped
    pub glyph_ix: usize,
}

impl WrappedLineLayout {
    /// The length of the underlying text, in utf8 bytes.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.unwrapped_layout.len
    }

    /// The width of this line, in pixels, whether or not it was wrapped.
    pub fn width(&self) -> Pixels {
        self.wrap_width
            .unwrap_or(Pixels::MAX)
            .min(self.unwrapped_layout.width)
    }

    /// The size of the whole wrapped text, for the given line_height.
    /// can span multiple lines if there are multiple wrap boundaries.
    pub fn size(&self, line_height: Pixels) -> Size<Pixels> {
        Size {
            width: self.width(),
            height: line_height * (self.wrap_boundaries.len() + 1),
        }
    }

    /// The ascent of a line in this layout
    pub fn ascent(&self) -> Pixels {
        self.unwrapped_layout.ascent
    }

    /// The descent of a line in this layout
    pub fn descent(&self) -> Pixels {
        self.unwrapped_layout.descent
    }

    /// The wrap boundaries in this layout
    pub fn wrap_boundaries(&self) -> &[WrapBoundary] {
        &self.wrap_boundaries
    }

    /// The font size of this layout
    pub fn font_size(&self) -> Pixels {
        self.unwrapped_layout.font_size
    }

    /// The runs in this layout, sans wrapping
    pub fn runs(&self) -> &[ShapedRun] {
        &self.unwrapped_layout.runs
    }

    /// The index corresponding to a given position in this layout for the given line height.
    ///
    /// See also [`Self::closest_index_for_position`].
    pub fn index_for_position(
        &self,
        position: Point<Pixels>,
        line_height: Pixels,
    ) -> Result<usize, usize> {
        self._index_for_position(position, line_height, false)
    }

    /// The closest index to a given position in this layout for the given line height.
    ///
    /// Closest means the character boundary closest to the given position.
    ///
    /// See also [`LineLayout::closest_index_for_x`].
    pub fn closest_index_for_position(
        &self,
        position: Point<Pixels>,
        line_height: Pixels,
    ) -> Result<usize, usize> {
        self._index_for_position(position, line_height, true)
    }

    fn _index_for_position(
        &self,
        mut position: Point<Pixels>,
        line_height: Pixels,
        closest: bool,
    ) -> Result<usize, usize> {
        let wrapped_line_ix = (position.y / line_height) as usize;

        let wrapped_line_start_index;
        let wrapped_line_start_x;
        if wrapped_line_ix > 0 {
            let Some(line_start_boundary) = self.wrap_boundaries.get(wrapped_line_ix - 1) else {
                return Err(0);
            };
            let run = &self.unwrapped_layout.runs[line_start_boundary.run_ix];
            let glyph = &run.glyphs[line_start_boundary.glyph_ix];
            wrapped_line_start_index = glyph.index;
            wrapped_line_start_x = glyph.position.x;
        } else {
            wrapped_line_start_index = 0;
            wrapped_line_start_x = Pixels::ZERO;
        };

        let wrapped_line_end_index;
        let wrapped_line_end_x;
        if wrapped_line_ix < self.wrap_boundaries.len() {
            let next_wrap_boundary_ix = wrapped_line_ix;
            let next_wrap_boundary = self.wrap_boundaries[next_wrap_boundary_ix];
            let run = &self.unwrapped_layout.runs[next_wrap_boundary.run_ix];
            let glyph = &run.glyphs[next_wrap_boundary.glyph_ix];
            wrapped_line_end_index = glyph.index;
            wrapped_line_end_x = glyph.position.x;
        } else {
            wrapped_line_end_index = self.unwrapped_layout.len;
            wrapped_line_end_x = self.unwrapped_layout.width;
        };

        let mut position_in_unwrapped_line = position;
        position_in_unwrapped_line.x += wrapped_line_start_x;
        if position_in_unwrapped_line.x < wrapped_line_start_x {
            Err(wrapped_line_start_index)
        } else if position_in_unwrapped_line.x >= wrapped_line_end_x {
            Err(wrapped_line_end_index)
        } else {
            if closest {
                Ok(self
                    .unwrapped_layout
                    .closest_index_for_x(position_in_unwrapped_line.x))
            } else {
                Ok(self
                    .unwrapped_layout
                    .index_for_x(position_in_unwrapped_line.x)
                    .unwrap())
            }
        }
    }

    /// Returns the pixel position for the given byte index.
    pub fn position_for_index(&self, index: usize, line_height: Pixels) -> Option<Point<Pixels>> {
        let mut line_start_ix = 0;
        let mut line_end_indices = self
            .wrap_boundaries
            .iter()
            .map(|wrap_boundary| {
                let run = &self.unwrapped_layout.runs[wrap_boundary.run_ix];
                let glyph = &run.glyphs[wrap_boundary.glyph_ix];
                glyph.index
            })
            .chain([self.len()])
            .enumerate();
        for (ix, line_end_ix) in line_end_indices {
            let line_y = ix as f32 * line_height;
            if index < line_start_ix {
                break;
            } else if index > line_end_ix {
                line_start_ix = line_end_ix;
                continue;
            } else {
                let line_start_x = self.unwrapped_layout.x_for_index(line_start_ix);
                let x = self.unwrapped_layout.x_for_index(index) - line_start_x;
                return Some(point(x, line_y));
            }
        }

        None
    }
}

pub(crate) struct LineLayoutCache {
    previous_frame: Mutex<FrameCache>,
    current_frame: RwLock<FrameCache>,
    platform_text_system: Arc<dyn PlatformTextSystem>,
}

#[derive(Default)]
struct FrameCache {
    lines: FxHashMap<Arc<CacheKey>, Arc<LineLayout>>,
    wrapped_lines: FxHashMap<Arc<CacheKey>, Arc<WrappedLineLayout>>,
    used_lines: Vec<Arc<CacheKey>>,
    used_wrapped_lines: Vec<Arc<CacheKey>>,
}

#[derive(Clone, Default)]
pub(crate) struct LineLayoutIndex {
    lines_index: usize,
    wrapped_lines_index: usize,
}

impl LineLayoutCache {
    pub fn new(platform_text_system: Arc<dyn PlatformTextSystem>) -> Self {
        Self {
            previous_frame: Mutex::default(),
            current_frame: RwLock::default(),
            platform_text_system,
        }
    }

    pub fn layout_index(&self) -> LineLayoutIndex {
        let frame = self.current_frame.read();
        LineLayoutIndex {
            lines_index: frame.used_lines.len(),
            wrapped_lines_index: frame.used_wrapped_lines.len(),
        }
    }

    pub fn reuse_layouts(&self, range: Range<LineLayoutIndex>) {
        let mut previous_frame = &mut *self.previous_frame.lock();
        let mut current_frame = &mut *self.current_frame.write();

        for key in &previous_frame.used_lines[range.start.lines_index..range.end.lines_index] {
            if let Some((key, line)) = previous_frame.lines.remove_entry(key) {
                current_frame.lines.insert(key, line);
            }
            current_frame.used_lines.push(key.clone());
        }

        for key in &previous_frame.used_wrapped_lines
            [range.start.wrapped_lines_index..range.end.wrapped_lines_index]
        {
            if let Some((key, line)) = previous_frame.wrapped_lines.remove_entry(key) {
                current_frame.wrapped_lines.insert(key, line);
            }
            current_frame.used_wrapped_lines.push(key.clone());
        }
    }

    pub fn truncate_layouts(&self, index: LineLayoutIndex) {
        let mut current_frame = &mut *self.current_frame.write();
        current_frame.used_lines.truncate(index.lines_index);
        current_frame
            .used_wrapped_lines
            .truncate(index.wrapped_lines_index);
    }

    pub fn finish_frame(&self) {
        let mut prev_frame = self.previous_frame.lock();
        let mut curr_frame = self.current_frame.write();
        std::mem::swap(&mut *prev_frame, &mut *curr_frame);
        curr_frame.lines.clear();
        curr_frame.wrapped_lines.clear();
        curr_frame.used_lines.clear();
        curr_frame.used_wrapped_lines.clear();
    }

    pub fn layout_wrapped_line<Text>(
        &self,
        text: Text,
        font_size: Pixels,
        runs: &[FontRun],
        wrap_width: Option<Pixels>,
        max_lines: Option<usize>,
    ) -> Arc<WrappedLineLayout>
    where
        Text: AsRef<str>,
        SharedString: From<Text>,
    {
        let key = &CacheKeyRef {
            text: text.as_ref(),
            font_size,
            runs,
            wrap_width,
            force_width: None,
        } as &dyn AsCacheKeyRef;

        let current_frame = self.current_frame.upgradable_read();
        if let Some(layout) = current_frame.wrapped_lines.get(key) {
            return layout.clone();
        }

        let previous_frame_entry = self.previous_frame.lock().wrapped_lines.remove_entry(key);
        if let Some((key, layout)) = previous_frame_entry {
            let mut current_frame = RwLockUpgradableReadGuard::upgrade(current_frame);
            current_frame
                .wrapped_lines
                .insert(key.clone(), layout.clone());
            current_frame.used_wrapped_lines.push(key);
            layout
        } else {
            drop(current_frame);
            let text = SharedString::from(text);
            let mut unwrapped_layout =
                self.layout_line::<&SharedString>(&text, font_size, runs, None);
            let wrap_boundaries = match wrap_width {
                // Axolot patch: see `wrap_bidi_line`.
                Some(wrap_width)
                    if unwrapped_layout.width > wrap_width && super::has_rtl(text.as_ref()) =>
                {
                    let (layout, boundaries) =
                        self.wrap_bidi_line(text.as_ref(), font_size, runs, wrap_width, max_lines);
                    unwrapped_layout = Arc::new(layout);
                    boundaries
                }
                Some(wrap_width) => {
                    unwrapped_layout.compute_wrap_boundaries(text.as_ref(), wrap_width, max_lines)
                }
                None => SmallVec::new(),
            };
            let layout = Arc::new(WrappedLineLayout {
                unwrapped_layout,
                wrap_boundaries,
                wrap_width,
            });
            let key = Arc::new(CacheKey {
                text,
                font_size,
                runs: SmallVec::from(runs),
                wrap_width,
                force_width: None,
            });

            let mut current_frame = self.current_frame.write();
            current_frame
                .wrapped_lines
                .insert(key.clone(), layout.clone());
            current_frame.used_wrapped_lines.push(key);

            layout
        }
    }

    pub fn layout_line<Text>(
        &self,
        text: Text,
        font_size: Pixels,
        runs: &[FontRun],
        force_width: Option<Pixels>,
    ) -> Arc<LineLayout>
    where
        Text: AsRef<str>,
        SharedString: From<Text>,
    {
        let key = &CacheKeyRef {
            text: text.as_ref(),
            font_size,
            runs,
            wrap_width: None,
            force_width,
        } as &dyn AsCacheKeyRef;

        let current_frame = self.current_frame.upgradable_read();
        if let Some(layout) = current_frame.lines.get(key) {
            return layout.clone();
        }

        let mut current_frame = RwLockUpgradableReadGuard::upgrade(current_frame);
        if let Some((key, layout)) = self.previous_frame.lock().lines.remove_entry(key) {
            current_frame.lines.insert(key.clone(), layout.clone());
            current_frame.used_lines.push(key);
            layout
        } else {
            let text = SharedString::from(text);
            let mut layout = self
                .platform_text_system
                .layout_line(&text, font_size, runs);
            if super::has_rtl(&text) {
                sort_glyphs_left_to_right(&mut layout);
            }

            if let Some(force_width) = force_width {
                let mut glyph_pos = 0;
                for run in layout.runs.iter_mut() {
                    for glyph in run.glyphs.iter_mut() {
                        if (glyph.position.x - glyph_pos * force_width).abs() > px(1.) {
                            glyph.position.x = glyph_pos * force_width;
                        }
                        glyph_pos += 1;
                    }
                }
            }

            let key = Arc::new(CacheKey {
                text,
                font_size,
                runs: SmallVec::from(runs),
                wrap_width: None,
                force_width,
            });
            let layout = Arc::new(layout);
            current_frame.lines.insert(key.clone(), layout.clone());
            current_frame.used_lines.push(key);
            layout
        }
    }
}

impl LineLayoutCache {
    /// Axolot patch: wraps a line that has right-to-left text (Arabic, Hebrew…). Wrapping the
    /// laid out line (`compute_wrap_boundaries`) goes from left to right on screen, so a
    /// right-to-left paragraph would show its end on the first line. Here the text is cut in
    /// logical order, each piece is laid out on its own (with the paragraph's direction), and the
    /// pieces are put one after the other, each one a wrapped line.
    fn wrap_bidi_line(
        &self,
        text: &str,
        font_size: Pixels,
        runs: &[FontRun],
        wrap_width: Pixels,
        max_lines: Option<usize>,
    ) -> (LineLayout, SmallVec<[WrapBoundary; 1]>) {
        let rtl = super::paragraph_is_rtl(text);
        let measure = |range: Range<usize>| self.lay_out_piece(text, range, rtl, font_size, runs);
        // Where a line may start: after a space, or before a character of a script that breaks
        // anywhere (CJK), never before closing punctuation (as in `compute_wrap_boundaries`).
        let mut starts = Vec::new();
        let mut prev = '\0';
        for (ix, c) in text.char_indices() {
            if ix > 0 && !c.is_whitespace() {
                let after_space = prev.is_whitespace();
                let anywhere = !LineWrapper::is_word_char(c) && LineWrapper::can_break_before(prev, c);
                if after_space || anywhere {
                    starts.push(ix);
                }
            }
            prev = c;
        }
        starts.push(text.len());

        let mut lines: Vec<Range<usize>> = Vec::new();
        let mut start = 0;
        let mut next = 0;
        while start < text.len() {
            if max_lines.is_some_and(|max| lines.len() + 1 >= max) {
                lines.push(start..text.len());
                break;
            }
            while next < starts.len() && starts[next] <= start {
                next += 1;
            }
            // The longest piece that fits; a single word wider than the line goes alone.
            let mut end = starts[next.min(starts.len() - 1)];
            let mut candidate = next;
            while candidate < starts.len() {
                let stop = starts[candidate];
                if candidate > next && measure(start..stop).width > wrap_width {
                    break;
                }
                end = stop;
                candidate += 1;
            }
            lines.push(start..end);
            start = end;
        }

        let mut layout = LineLayout {
            font_size,
            len: text.len(),
            ..Default::default()
        };
        let mut boundaries = SmallVec::new();
        for (ix, range) in lines.into_iter().enumerate() {
            let piece = measure(range);
            let first_run = layout.runs.len();
            let offset = layout.width;
            for mut run in piece.runs {
                for glyph in &mut run.glyphs {
                    glyph.position.x += offset;
                }
                layout.runs.push(run);
            }
            if ix > 0 && layout.runs.len() > first_run {
                boundaries.push(WrapBoundary {
                    run_ix: first_run,
                    glyph_ix: 0,
                });
            }
            layout.width += piece.width;
            layout.ascent = layout.ascent.max(piece.ascent);
            layout.descent = layout.descent.max(piece.descent);
        }
        (layout, boundaries)
    }

    /// Axolot patch: lays out `text[range]` (without its trailing spaces) as one line, in the
    /// paragraph's direction even if the piece starts with a letter of the other one (an RLM or
    /// LRM mark in front, then dropped), with glyph indices into the whole `text`.
    fn lay_out_piece(
        &self,
        text: &str,
        range: Range<usize>,
        rtl: bool,
        font_size: Pixels,
        runs: &[FontRun],
    ) -> LineLayout {
        let piece = text[range.clone()].trim_end();
        let end = range.start + piece.len();
        let mut piece_runs: SmallVec<[FontRun; 4]> = SmallVec::new();
        let mut run_start = 0;
        for run in runs {
            let run_end = run_start + run.len;
            let (a, b) = (run_start.max(range.start), run_end.min(end));
            if a < b {
                piece_runs.push(FontRun {
                    len: b - a,
                    font_id: run.font_id,
                });
            }
            run_start = run_end;
        }
        if piece_runs.is_empty() {
            return LineLayout {
                font_size,
                ..Default::default()
            };
        }
        let mark = if rtl { "\u{200F}" } else { "\u{200E}" };
        let prefix = if super::paragraph_is_rtl(piece) != rtl && !piece.is_empty() {
            mark
        } else {
            ""
        };
        piece_runs[0].len += prefix.len();
        let marked = format!("{prefix}{piece}");
        let mut layout = self
            .platform_text_system
            .layout_line(&marked, font_size, &piece_runs);
        for run in &mut layout.runs {
            run.glyphs.retain(|g| g.index >= prefix.len());
            for glyph in &mut run.glyphs {
                glyph.index = glyph.index - prefix.len() + range.start;
            }
        }
        layout.runs.retain(|r| !r.glyphs.is_empty());
        sort_glyphs_left_to_right(&mut layout);
        layout.len = piece.len();
        layout
    }
}

/// Axolot patch: with right-to-left text the platforms give the glyphs in drawing order, not
/// from left to right (DirectWrite keeps each right-to-left run in logical order; cosmic-text
/// lays a right-to-left paragraph out from its right edge). Wrapping and hit testing expect them
/// from left to right, so they are sorted by x (stable) and grouped again by font.
pub(crate) fn sort_glyphs_left_to_right(layout: &mut LineLayout) {
    let mut last = None;
    let sorted = layout.runs.iter().flat_map(|r| &r.glyphs).all(|g| {
        let ok = last.is_none_or(|x| x <= g.position.x);
        last = Some(g.position.x);
        ok
    });
    if sorted {
        return;
    }
    let mut glyphs: Vec<(FontId, ShapedGlyph)> = layout
        .runs
        .drain(..)
        .flat_map(|r| {
            let font_id = r.font_id;
            r.glyphs.into_iter().map(move |g| (font_id, g))
        })
        .collect();
    glyphs.sort_by(|a, b| a.1.position.x.0.total_cmp(&b.1.position.x.0));
    for (font_id, glyph) in glyphs {
        match layout.runs.last_mut() {
            Some(run) if run.font_id == font_id => run.glyphs.push(glyph),
            _ => layout.runs.push(ShapedRun {
                font_id,
                glyphs: vec![glyph],
            }),
        }
    }
}

/// A run of text with a single font.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct FontRun {
    pub(crate) len: usize,
    pub(crate) font_id: FontId,
}

trait AsCacheKeyRef {
    fn as_cache_key_ref(&self) -> CacheKeyRef<'_>;
}

#[derive(Clone, Debug, Eq)]
struct CacheKey {
    text: SharedString,
    font_size: Pixels,
    runs: SmallVec<[FontRun; 1]>,
    wrap_width: Option<Pixels>,
    force_width: Option<Pixels>,
}

#[derive(Copy, Clone, PartialEq, Eq, Hash)]
struct CacheKeyRef<'a> {
    text: &'a str,
    font_size: Pixels,
    runs: &'a [FontRun],
    wrap_width: Option<Pixels>,
    force_width: Option<Pixels>,
}

impl PartialEq for dyn AsCacheKeyRef + '_ {
    fn eq(&self, other: &dyn AsCacheKeyRef) -> bool {
        self.as_cache_key_ref() == other.as_cache_key_ref()
    }
}

impl Eq for dyn AsCacheKeyRef + '_ {}

impl Hash for dyn AsCacheKeyRef + '_ {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_cache_key_ref().hash(state)
    }
}

impl AsCacheKeyRef for CacheKey {
    fn as_cache_key_ref(&self) -> CacheKeyRef<'_> {
        CacheKeyRef {
            text: &self.text,
            font_size: self.font_size,
            runs: self.runs.as_slice(),
            wrap_width: self.wrap_width,
            force_width: self.force_width,
        }
    }
}

impl PartialEq for CacheKey {
    fn eq(&self, other: &Self) -> bool {
        self.as_cache_key_ref().eq(&other.as_cache_key_ref())
    }
}

impl Hash for CacheKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_cache_key_ref().hash(state);
    }
}

impl<'a> Borrow<dyn AsCacheKeyRef + 'a> for Arc<CacheKey> {
    fn borrow(&self) -> &(dyn AsCacheKeyRef + 'a) {
        self.as_ref() as &dyn AsCacheKeyRef
    }
}

impl AsCacheKeyRef for CacheKeyRef<'_> {
    fn as_cache_key_ref(&self) -> CacheKeyRef<'_> {
        *self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::NoopTextSystem;

    fn glyph(x: f32, index: usize) -> ShapedGlyph {
        ShapedGlyph {
            id: GlyphId(1),
            position: point(px(x), px(0.)),
            index,
            is_emoji: false,
        }
    }

    fn indices(layout: &LineLayout) -> Vec<(usize, Vec<usize>)> {
        layout
            .runs
            .iter()
            .map(|r| (r.font_id.0, r.glyphs.iter().map(|g| g.index).collect()))
            .collect()
    }

    #[test]
    fn test_glyphs_sorted_from_left_to_right() {
        // Axolot patch: as DirectWrite gives `ab גד`, the Hebrew run (another font) in logical
        // order from its right edge.
        let mut layout = LineLayout {
            runs: vec![
                ShapedRun {
                    font_id: FontId(0),
                    glyphs: vec![glyph(0., 0), glyph(10., 1), glyph(20., 2)],
                },
                ShapedRun {
                    font_id: FontId(1),
                    glyphs: vec![glyph(40., 3), glyph(30., 5)],
                },
            ],
            ..Default::default()
        };
        sort_glyphs_left_to_right(&mut layout);
        assert_eq!(indices(&layout), vec![(0, vec![0, 1, 2]), (1, vec![5, 3])]);
    }

    #[test]
    fn test_right_to_left_wraps_in_reading_order() {
        // Axolot patch: NoopTextSystem gives every letter 6px at 10px. Words of 3 letters are
        // 18px; two words and a space (42px) fit in 50px, three don't. The first line must hold
        // the first words of the text (not the last ones, as wrapping on screen would).
        let cache = LineLayoutCache::new(Arc::new(NoopTextSystem));
        let text = "אבג דהו זחט יכל";
        let runs = [FontRun {
            len: text.len(),
            font_id: FontId(0),
        }];
        let layout = cache.layout_wrapped_line(text, px(10.), &runs, Some(px(50.)), None);
        assert_eq!(layout.wrap_boundaries.len(), 1);
        let boundary = layout.wrap_boundaries[0];
        let lines: Vec<Vec<usize>> = {
            let glyphs: Vec<(usize, usize, usize)> = layout
                .unwrapped_layout
                .runs
                .iter()
                .enumerate()
                .flat_map(|(r, run)| {
                    run.glyphs
                        .iter()
                        .enumerate()
                        .map(move |(g, glyph)| (r, g, glyph.index))
                })
                .collect();
            let split = glyphs
                .iter()
                .position(|&(r, g, _)| r == boundary.run_ix && g == boundary.glyph_ix)
                .unwrap();
            vec![
                glyphs[..split].iter().map(|g| g.2).collect(),
                glyphs[split..].iter().map(|g| g.2).collect(),
            ]
        };
        let second = text.find("זחט").unwrap();
        assert!(lines[0].iter().all(|&ix| ix < second), "{lines:?}");
        assert!(lines[1].iter().all(|&ix| ix >= second), "{lines:?}");
        // x goes up from left to right on each line, so `index_for_x` and painting work.
        let xs: Vec<f32> = layout
            .unwrapped_layout
            .runs
            .iter()
            .flat_map(|r| r.glyphs.iter().map(|g| g.position.x.0))
            .collect();
        assert!(xs.windows(2).all(|w| w[0] <= w[1]), "{xs:?}");
        // Short right-to-left text is not wrapped.
        let short_runs = [FontRun {
            len: "אבג".len(),
            font_id: FontId(0),
        }];
        let short = cache.layout_wrapped_line("אבג", px(10.), &short_runs, Some(px(50.)), None);
        assert!(short.wrap_boundaries.is_empty());
    }

    #[test]
    fn test_right_to_left_respects_max_lines() {
        let cache = LineLayoutCache::new(Arc::new(NoopTextSystem));
        let text = "אבג דהו זחט יכל מנס עפצ";
        let runs = [FontRun {
            len: text.len(),
            font_id: FontId(0),
        }];
        let layout = cache.layout_wrapped_line(text, px(10.), &runs, Some(px(20.)), Some(2));
        assert_eq!(layout.wrap_boundaries.len(), 1);
    }
}
