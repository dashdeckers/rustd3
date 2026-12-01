//! Hit testing for hover: the points marks draw, in a bucket grid per
//! panel. [`Figure::hits`](crate::Figure::hits) builds an [`Index`] from
//! what each mark reports to a [`Sink`] in
//! [`Mark::hits`](crate::mark::Mark::hits).
//!
//! ```
//! use rustd3_core::scale;
//! use rustd3_figure::kurbo::{Point, Size};
//! use rustd3_figure::mark::dots;
//! use rustd3_figure::{Figure, Held, Target};
//!
//! let mut fig = Figure::new();
//! let x = fig.scale(scale::linear().domain([0.0, 10.0]));
//! let y = fig.scale(scale::linear().domain([0.0, 10.0]));
//! fig.panel(0, 0).mark(dots([(2.0, 3.0), (7.0, 5.0)], x, y));
//! # #[cfg(feature = "fonts")] {
//! let mut cache = rustd3_figure::cache::Cache::default();
//! let size = Size::new(640.0, 480.0);
//! let r = fig.resolve(size, &mut cache, &Held::default(), Target::Vector);
//! let index = fig.hits(&r, &mut cache);
//! let area = r.get_plot_areas()[0];
//! let near = Point::new(area.x0 + 0.7 * area.width(), area.y0 + 0.5 * area.height());
//! let hit = index.nearest(near, 8.0).expect("the second dot");
//! assert_eq!((hit.panel, hit.mark, hit.index), (0, 0, 1));
//! # }
//! ```

mod grid;
mod sink;

use std::cell::RefCell;

pub(crate) use grid::Grid;
use kurbo::Point;
use rustd3_core::color::Rgb;
use sink::Reported;
pub use sink::Sink;

use crate::axis;
use crate::cache::Cache;
use crate::figure::{Figure, Resolved};
use crate::mark::Ctx;
use crate::text::Text;

/// A point a mark drew, found near a position. Plain data.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Hit {
    /// The panel's index, in the order of first use.
    pub panel: usize,
    /// The mark's index in its panel, in insertion order.
    pub mark: usize,
    /// The datum's index in the mark's data (a sample's index in its
    /// recording).
    pub index: usize,
    /// Where the point is drawn, figure px.
    pub at: Point,
    /// Its distance from the position asked about, px.
    pub distance: f64,
}

/// The points a figure's marks draw, per panel in a uniform grid of 32 px
/// buckets.
///
/// ```
/// # #[cfg(feature = "fonts")] {
/// use rustd3_core::scale;
/// use rustd3_figure::kurbo::Size;
/// use rustd3_figure::mark::dots;
/// use rustd3_figure::{Figure, Held, Target};
/// use rustd3_figure::cache::Cache;
///
/// let mut fig = Figure::new();
/// let (x, y) = (fig.fit(scale::linear()), fig.fit(scale::linear()));
/// fig.panel(0, 0).mark(dots([(0.0, 0.0), (1.0, 1.0)], x, y));
/// let mut cache = Cache::default();
/// let resolved = fig.resolve(Size::new(320.0, 240.0), &mut cache, &Held::default(), Target::Vector);
/// let index = fig.hits(&resolved, &mut cache);
/// assert_eq!(index.len(), 2);
/// let far = index.nearest((-100.0, -100.0).into(), 12.0);
/// assert!(far.is_none());
/// # }
/// ```
#[derive(Debug, Clone, Default)]
pub struct Index {
    panels: Vec<Grid>,
    /// Per panel, its plot area and its curves, for readouts.
    curves: Vec<(kurbo::Rect, Vec<Curve>)>,
}

/// A curve a mark reported ([`Sink::series`]): its mark, label, color, the
/// table position of its y handle, and its points sorted by x.
#[derive(Debug, Clone)]
struct Curve {
    mark: usize,
    label: Option<String>,
    color: Rgb,
    y: Option<usize>,
    points: Vec<Reported>,
}

/// What the curves of the panel under a position show at its x
/// ([`Index::read`], written by [`Figure::read`]). Plain data.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Readout {
    /// The panel's index, in the order of first use.
    pub panel: usize,
    /// The position read at, figure px.
    pub at: Point,
    /// The title of the panel's first horizontal axis, as plain text.
    pub label: Option<String>,
    /// The position's x as that axis writes its ticks.
    pub text: Option<String>,
    /// Each curve that spans the position's x, in mark order.
    pub readings: Vec<Reading>,
}

/// One curve at a readout's x. Plain data.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Reading {
    /// The mark's index in its panel, in insertion order.
    pub mark: usize,
    /// Its legend label: its key, when it is a string, and else the title
    /// of the axis its values are on.
    pub label: Option<String>,
    /// The color it is drawn in.
    pub color: Rgb,
    /// The curve at the readout's x, figure px, between the two points
    /// it passes through on either side (a bar: at its value end).
    pub at: Point,
    /// That place in the data, x and y, interpolated as the curve is drawn
    /// straight between them; `None` for a curve on scales whose domain
    /// is not numbers, and for bars.
    pub data: Option<[f64; 2]>,
    /// Its value there as the axis its values are on writes its ticks.
    pub text: Option<String>,
}

impl Figure<'_> {
    /// The points the marks of `resolved`'s panels draw, in figure px, with
    /// each panel's points in a grid of 32 px buckets.
    ///
    /// Each mark reports its points in
    /// [`Mark::hits`](crate::mark::Mark::hits). Dots report every point
    /// drawn. Lines and areas report the points they pass through inside
    /// the plot area; a thinned one reports its kept samples, read through
    /// `cache`'s M4 memo, so a figure drawn with the same cache queries
    /// nothing again. Bars and histogram bars report the center of each
    /// bar's value end inside the plot area (the top of a vertical bar, the
    /// right end of a horizontal one). Rects that say something
    /// ([`Rect::tip`](crate::mark::Rect::tip)) report the middle of each
    /// rectangle inside the plot area. Rules, ribbons, densities and other
    /// rects report none. Lines, areas, vertical bars and histogram bars
    /// also report their label, color, values and data, which
    /// [`Index::read`] reads at any x.
    pub fn hits(&self, resolved: &Resolved, cache: &mut Cache) -> Index {
        let (text, frame) = cache.start();
        let frame = RefCell::new(frame);
        let ids = self.ids();
        let mut panels = Vec::new();
        let mut curves = Vec::new();
        for (i, (panel, area)) in self
            .panels()
            .iter()
            .zip(resolved.get_plot_areas())
            .enumerate()
        {
            let taken = RefCell::new(Vec::new());
            let ctx = Ctx::new(resolved, self.get_theme(), *area, text, &frame, &taken);
            let mut points = Vec::new();
            let mut lines = Vec::new();
            for (j, mark) in panel.marks().iter().enumerate() {
                let mut sink = Sink::new(area.origin());
                mark.hits(&ctx.at(i, j), &mut sink);
                let (reported, series) = sink.into_parts();
                if let Some(series) = series {
                    let mut points: Vec<Reported> = reported
                        .iter()
                        .filter(|p| p.at.is_finite())
                        .copied()
                        .collect();
                    points.sort_by(|a, b| a.at.x.total_cmp(&b.at.x));
                    lines.push(Curve {
                        mark: j,
                        label: series.label,
                        color: series.color,
                        y: series.y.and_then(|h| h.of(&ids)),
                        points,
                    });
                }
                points.extend(reported.into_iter().map(|p| (j, p.index, p.at)));
            }
            panels.push(Grid::new(*area, points));
            curves.push((*area, lines));
        }
        cache.end(frame.into_inner());
        Index { panels, curves }
    }

    /// What mark `mark` of panel `panel` says of its item `index`, as a
    /// [`Hit`] names them: a name and a value per line, from the mark's
    /// [`tip`](crate::mark::Mark::tip) (`.tip(words)` on dots, lines, bars
    /// and rects). Empty when it says nothing or there is no such mark.
    ///
    /// ```
    /// use rustd3_core::scale;
    /// use rustd3_figure::Figure;
    /// use rustd3_figure::mark::bar_y;
    ///
    /// let mut fig = Figure::new();
    /// let x = fig.scale(scale::band(["a", "b"]));
    /// let y = fig.fit(scale::linear());
    /// let counts = [3.0, 5.0];
    /// fig.panel(0, 0).mark(
    ///     bar_y([("a", counts[0]), ("b", counts[1])], x, y)
    ///         .tip(move |i| vec![("count".into(), counts[i].to_string())]),
    /// );
    /// assert_eq!(fig.tip(0, 0, 1), [("count".to_owned(), "5".to_owned())]);
    /// assert!(fig.tip(0, 1, 0).is_empty());
    /// ```
    #[must_use]
    pub fn tip(&self, panel: usize, mark: usize, index: usize) -> Vec<(String, String)> {
        self.panels()
            .get(panel)
            .and_then(|p| p.marks().get(mark))
            .map_or_else(Vec::new, |m| m.tip(index))
    }

    /// [`Index::read`] of `index`, built from `resolved`, at `at`, with its
    /// names and values written. The readout's x is named by the title of
    /// the panel's first horizontal axis and written as that axis writes
    /// its ticks. Each curve's value is written by the panel's vertical
    /// axis on the handle its values are on
    /// ([`Sink::values_on`]), and a curve without a key is named by that
    /// axis's title. Numbers are written in the tick format at the axis's
    /// tick count, in the figure's locale and without the axis's offset;
    /// an instant is rounded to the unit of the axis's tick interval and
    /// written as such a tick (the hour for ticks every 3 hours); an axis
    /// with `.format` writes with it. Values on band and point scales are
    /// not written. A `resolved` of another figure reads without names and
    /// values.
    ///
    /// ```
    /// # #[cfg(feature = "fonts")] {
    /// use rustd3_core::scale;
    /// use rustd3_figure::kurbo::{Point, Size};
    /// use rustd3_figure::mark::line;
    /// use rustd3_figure::{Figure, Held, Target, axis};
    ///
    /// let mut fig = Figure::new();
    /// let x = fig.scale(scale::linear().domain([0.0, 10.0]));
    /// let y = fig.scale(scale::linear().domain([0.0, 100.0]));
    /// fig.panel(0, 0)
    ///     .mark(line([(0.0, 0.0), (10.0, 100.0)], x, y))
    ///     .axis(axis::bottom(x).label("speed"))
    ///     .axis(axis::left(y).label("level"));
    /// let mut cache = rustd3_figure::cache::Cache::default();
    /// let r = fig.resolve(Size::new(640.0, 480.0), &mut cache, &Held::default(), Target::Vector);
    /// let index = fig.hits(&r, &mut cache);
    /// let area = r.get_plot_areas()[0];
    /// let at = Point::new(area.x0 + 0.25 * area.width(), area.center().y);
    /// let read = fig.read(&r, &index, at).expect("inside the plot area");
    /// assert_eq!((read.label.as_deref(), read.text.as_deref()), (Some("speed"), Some("2.5")));
    /// let level = &read.readings[0];
    /// assert_eq!((level.label.as_deref(), level.text.as_deref()), (Some("level"), Some("25")));
    /// # }
    /// ```
    #[must_use]
    pub fn read(&self, resolved: &Resolved, index: &Index, at: Point) -> Option<Readout> {
        let (mut readout, ys) = index.reading(at)?;
        let ids = self.ids();
        let (Some(panel), Some(&area)) = (
            self.panels().get(readout.panel),
            resolved.get_plot_areas().get(readout.panel),
        ) else {
            return Some(readout);
        };
        if *resolved.figure() != ids {
            return Some(readout);
        }
        let axes = panel.axes();
        let count = |k: usize| resolved.get_plan(readout.panel, k).map(|p| p.count);
        let title = |t: Option<&Text>| t.map(Text::plain).filter(|t| !t.is_empty());
        if let Some(k) = axes.iter().position(|a| axis::across(a.orient())) {
            let a = &axes[k];
            readout.label = title(a.title());
            readout.text =
                count(k).and_then(|n| a.write(resolved, area.width(), n, at.x - area.x0));
        }
        for (reading, y) in readout.readings.iter_mut().zip(ys) {
            let on = axes
                .iter()
                .position(|a| !axis::across(a.orient()) && y.is_some() && a.scale().of(&ids) == y);
            let Some(k) = on else {
                continue;
            };
            let a = &axes[k];
            let px = reading.at.y - area.y0;
            reading.text = count(k).and_then(|n| a.write(resolved, area.height(), n, px));
            if reading.label.is_none() {
                reading.label = title(a.title());
            }
        }
        Some(readout)
    }
}

impl Index {
    /// The point nearest `at` (figure px) within `radius` px, edges
    /// included. Of equally near points, the one reported first wins, in
    /// panel, then mark, then point order.
    #[must_use]
    pub fn nearest(&self, at: Point, radius: f64) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        for (panel, grid) in self.panels.iter().enumerate() {
            if let Some((mark, index, p, distance)) = grid.nearest(at, radius)
                && best.is_none_or(|b| distance < b.distance)
            {
                best = Some(Hit {
                    panel,
                    mark,
                    index,
                    at: p,
                    distance,
                });
            }
        }
        best
    }

    /// What the curves of the panel whose plot area holds `at` (figure px,
    /// edges included) show at its x: each line's and area's place, data,
    /// label and color there, straight between the two points it passes
    /// through on either side, and each bar's whose width spans the x. A
    /// curve that does not span the x is left out. `None` outside every
    /// plot area. Curves read their points inside the plot area, as hit
    /// testing does, so a readout follows the zoomed view. Names and values
    /// are left to [`Figure::read`], which writes them.
    #[must_use]
    pub fn read(&self, at: Point) -> Option<Readout> {
        self.reading(at).map(|(readout, _)| readout)
    }

    /// The number of points indexed.
    pub fn len(&self) -> usize {
        self.panels.iter().map(Grid::len).sum()
    }

    /// Whether no point is indexed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// [`read`](Index::read), with the table position of each reading's y
    /// handle.
    fn reading(&self, at: Point) -> Option<(Readout, Vec<Option<usize>>)> {
        if !at.is_finite() {
            return None;
        }
        let inside =
            |r: &kurbo::Rect| (r.x0..=r.x1).contains(&at.x) && (r.y0..=r.y1).contains(&at.y);
        let panel = self.curves.iter().position(|(area, _)| inside(area))?;
        let (readings, ys) = self.curves[panel]
            .1
            .iter()
            .filter_map(|curve| Some((curve.at(at.x)?, curve.y)))
            .unzip();
        let readout = Readout {
            panel,
            at,
            label: None,
            text: None,
            readings,
        };
        Some((readout, ys))
    }
}

impl Curve {
    /// The curve at `x` figure px: a bar whose width spans `x`, or else
    /// the line between the last point at or left of it and the first right
    /// of it; `None` when it does not span `x`.
    fn at(&self, x: f64) -> Option<Reading> {
        let reading = |at, data| Reading {
            mark: self.mark,
            label: self.label.clone(),
            color: self.color,
            at,
            data,
            text: None,
        };
        if self.points.iter().any(|p| p.across.is_some()) {
            let bar = self
                .points
                .iter()
                .find(|p| p.across.is_some_and(|[a, b]| (a..=b).contains(&x)))?;
            return Some(reading(Point::new(x, bar.at.y), bar.data));
        }
        let after = self.points.partition_point(|p| p.at.x <= x);
        let a = self.points.get(after.checked_sub(1)?)?;
        let (p, data) = match self.points.get(after) {
            Some(b) => {
                let t = (x - a.at.x) / (b.at.x - a.at.x);
                let data = a
                    .data
                    .zip(b.data)
                    .map(|(da, db)| [0, 1].map(|k| da[k] + t * (db[k] - da[k])));
                (a.at.lerp(b.at, t), data)
            }
            None if a.at.x == x => (a.at, a.data),
            None => return None,
        };
        Some(reading(p, data))
    }
}
