//! [`Sink`]: where a mark reports the points it draws.

use kurbo::{Point, Vec2};
use rustd3_core::color::Rgb;

use crate::scale::{Kind, ScaleRef};

/// A point a mark reported, in figure px.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Reported {
    /// The datum's index.
    pub(crate) index: usize,
    /// Where it is drawn.
    pub(crate) at: Point,
    /// Its x and y in its scales' domains, when both are numbers.
    pub(crate) data: Option<[f64; 2]>,
    /// The x it stands for, from and to, when it stands for a span (a bar).
    pub(crate) across: Option<[f64; 2]>,
}

/// What a curve is: its legend label, its color and its y handle.
#[derive(Debug, Clone)]
pub(crate) struct Series {
    pub(crate) label: Option<String>,
    pub(crate) color: Rgb,
    /// Its y handle, whose axis writes its values.
    pub(crate) y: Option<ScaleRef<()>>,
}

/// Where a mark reports the points it draws, for hit testing: each datum's
/// index and where it is drawn, in the panel's coordinates (the plot area
/// spans `[0, w] × [0, h]`, as when drawing). A mark that is a curve also
/// says what it is ([`series`](Sink::series)), which handle its values are
/// on ([`values_on`](Sink::values_on)) and where its points lie in data
/// ([`push_data`](Sink::push_data)), so a readout gives its value at any x
/// ([`Index::read`](crate::hit::Index::read)). A bar stands for a span of x
/// ([`push_across`](Sink::push_across)), where a readout reads its value.
#[derive(Debug)]
pub struct Sink {
    origin: Vec2,
    points: Vec<Reported>,
    series: Option<Series>,
    y: Option<ScaleRef<()>>,
}

impl Sink {
    /// A sink for a panel whose plot area starts at `origin`, figure px.
    pub(crate) fn new(origin: Point) -> Sink {
        Sink {
            origin: origin.to_vec2(),
            points: Vec::new(),
            series: None,
            y: None,
        }
    }

    /// Reports datum `index` drawn at `at`, in the panel's coordinates.
    pub fn push(&mut self, index: usize, at: Point) {
        self.report(index, at, None, None);
    }

    /// Reports datum `index` drawn at `at`, in the panel's coordinates,
    /// whose x and y are `data` in its scales' domains.
    pub fn push_data(&mut self, index: usize, at: Point, data: [f64; 2]) {
        self.report(index, at, Some(data), None);
    }

    /// Reports datum `index` drawn at `at`, in the panel's coordinates, as
    /// standing for x from `across[0]` to `across[1]` px: a readout at any
    /// x there reads it, as a bar is read anywhere across its width.
    pub fn push_across(&mut self, index: usize, at: Point, across: [f64; 2]) {
        let [a, b] = across.map(|x| x + self.origin.x);
        self.report(index, at, None, Some([a.min(b), a.max(b)]));
    }

    /// Says the mark is a curve a readout reads at any x: its legend label,
    /// if it has one, and the color it is drawn in.
    pub fn series(&mut self, label: Option<String>, color: Rgb) {
        self.series = Some(Series {
            label,
            color,
            y: None,
        });
    }

    /// Says the curve's values are on `y`, so a readout writes them as an
    /// axis of `y` writes its ticks, and names an unlabeled curve by that
    /// axis's title.
    pub fn values_on<S: Kind>(&mut self, y: ScaleRef<S>) {
        self.y = Some(y.erased());
    }

    /// The points reported, in figure px, in order, and what the curve is.
    pub(crate) fn into_parts(self) -> (Vec<Reported>, Option<Series>) {
        let y = self.y;
        let series = self.series.map(|series| Series { y, ..series });
        (self.points, series)
    }

    /// Reports a point, moved to figure px.
    fn report(
        &mut self,
        index: usize,
        at: Point,
        data: Option<[f64; 2]>,
        across: Option<[f64; 2]>,
    ) {
        self.points.push(Reported {
            index,
            at: at + self.origin,
            data,
            across,
        });
    }
}
