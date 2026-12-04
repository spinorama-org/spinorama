use crate::catalog::{Catalog, Metric, Summary};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub(crate) struct Filter {
    pub(crate) brand: String,
    pub(crate) shape: String,
    pub(crate) power: String,
    pub(crate) quality: String,
}

impl Filter {
    fn matches_quality(&self, test: impl Fn(&str) -> bool) -> bool {
        self.quality.is_empty() || self.quality.split(',').any(|quality| test(quality.trim()))
    }

    fn matches_category(&self, row: Summary<'_>) -> bool {
        [
            (&self.brand, row.brand),
            (&self.shape, row.shape),
            (&self.power, row.power),
        ]
        .iter()
        .all(|(wanted, actual)| wanted.is_empty() || wanted.eq_ignore_ascii_case(actual))
    }

    fn matches(&self, row: Summary<'_>) -> bool {
        self.matches_category(row)
            && self.matches_quality(|quality| quality.eq_ignore_ascii_case(row.quality))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Rank {
    Recent,
    Name,
    Metric(Metric),
}

impl Rank {
    pub(crate) fn uses_relevance(self, query: &str) -> bool {
        self == Self::Recent && !query.is_empty()
    }

    pub(crate) fn label(self, query: &str) -> &'static str {
        match self {
            Self::Recent if self.uses_relevance(query) => "Relevance",
            Self::Recent => "Latest review",
            Self::Name => "Brand and model",
            Self::Metric(metric) => metric.label(),
        }
    }

    pub(crate) fn score(self, row: Summary<'_>) -> f64 {
        match self {
            Self::Recent => row.latest_review_date(),
            Self::Name => 0.0,
            Self::Metric(metric @ (Metric::F3 | Metric::F6 | Metric::Flatness)) => {
                -row.value(metric).unwrap_or(1000.0)
            }
            Self::Metric(Metric::Price) => row.value(Metric::Price).unwrap_or(-1.0),
            Self::Metric(Metric::Sensitivity) => row.sensitivity_at_one_meter().unwrap_or(0.0),
            Self::Metric(
                metric @ (Metric::Weight | Metric::Width | Metric::Height | Metric::Depth),
            ) => row.sorted_size_value(metric).unwrap_or(0.0),
            Self::Metric(metric)
                if Metric::SCORES.contains(&metric) && !row.score_is_meaningful() =>
            {
                -10.0
            }
            Self::Metric(metric) => row.value(metric).unwrap_or(-10.0),
        }
    }
}

pub(crate) fn sort_speaker_rows(rows: &mut [Summary<'_>], sort: Rank, reverse: bool) {
    sort_rows_by(rows, |row| sort.score(row));
    if (sort != Rank::Name) != reverse {
        rows.reverse();
    }
}

pub(crate) fn sort_rows_by<'a>(rows: &mut [Summary<'a>], score: impl Fn(Summary<'a>) -> f64) {
    // Use the same record ID as search.js for tie ordering.
    rows.sort_by_cached_key(|&row| {
        (
            Ordered(score(row)),
            crate::catalog_search::website_id(row.name),
        )
    });
}

// Scores are finite. Use total ordering to sort once per catalogue row.
#[derive(Clone, Copy, Debug)]
struct Ordered(f64);
impl PartialEq for Ordered {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Ordered {}
impl Ord for Ordered {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}
impl PartialOrd for Ordered {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Group {
    #[default]
    All,
    Brand,
    Shape,
    Power,
    Quality,
}

impl Group {
    pub(crate) const CHOICES: &[Self] = &[
        Self::All,
        Self::Brand,
        Self::Shape,
        Self::Power,
        Self::Quality,
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Brand => "Brand",
            Self::Shape => "Shape",
            Self::Power => "Power",
            Self::Quality => "Quality",
        }
    }

    pub(crate) fn value(self, row: Summary<'_>) -> &str {
        match self {
            Self::All => "All speakers",
            Self::Brand => row.brand,
            Self::Shape => row.shape,
            Self::Power => row.power,
            Self::Quality => row.quality,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Kind {
    #[default]
    Scatter,
    Histogram,
    Box,
    Violin,
    Bar,
}

impl Kind {
    pub(crate) const CHOICES: &[Self] = &[
        Self::Scatter,
        Self::Histogram,
        Self::Box,
        Self::Violin,
        Self::Bar,
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Scatter => "Scatter",
            Self::Histogram => "Histogram",
            Self::Box => "Box plot",
            Self::Violin => "Violin plot",
            Self::Bar => "Bar",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum Scale {
    #[default]
    Linear,
    Log,
}

impl Scale {
    pub(crate) fn position(self, value: f64) -> Option<f64> {
        let scaled = self.coordinate(value);
        scaled.is_finite().then_some(scaled)
    }

    fn coordinate(self, value: f64) -> f64 {
        match self {
            Self::Linear => value,
            Self::Log => value.log10(),
        }
    }
    pub(crate) fn value(self, position: f64) -> f64 {
        match self {
            Self::Linear => position,
            Self::Log => 10_f64.powf(position),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) enum View {
    #[default]
    Value,
    Distribution,
    Components,
    Custom,
}

impl View {
    pub(crate) const CHOICES: &[Self] = &[
        Self::Value,
        Self::Distribution,
        Self::Components,
        Self::Custom,
    ];
    pub(crate) const COMPONENTS: &[Metric] = &[
        Metric::Lfx,
        Metric::NbdOn,
        Metric::NbdRoom,
        Metric::SmoothRoom,
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Value => "Value & Pareto",
            Self::Distribution => "Score distribution",
            Self::Components => "Score components",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct BinOptions {
    pub(crate) count: usize,
    pub(crate) width: Option<f64>,
    pub(crate) start: Option<f64>,
    pub(crate) end: Option<f64>,
}

impl Default for BinOptions {
    fn default() -> Self {
        Self {
            count: 20,
            width: None,
            start: None,
            end: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct Query {
    pub(crate) view: View,
    pub(crate) component: Metric,
    pub(crate) subwoofer: bool,
    pub(crate) kind: Kind,
    pub(crate) x: Metric,
    pub(crate) y: Metric,
    pub(crate) x_scale: Scale,
    pub(crate) y_scale: Scale,
    pub(crate) group: Group,
    pub(crate) bins: BinOptions,
    pub(crate) trend: bool,
    pub(crate) pareto: bool,
    pub(crate) price_range: (Option<f64>, Option<f64>),
    pub(crate) score_range: (Option<f64>, Option<f64>),
}

impl Default for Query {
    fn default() -> Self {
        Self {
            view: View::Value,
            component: Metric::Lfx,
            subwoofer: false,
            kind: Kind::Scatter,
            x: Metric::Score,
            y: Metric::Score,
            x_scale: Scale::Linear,
            y_scale: Scale::Linear,
            group: Group::All,
            bins: BinOptions::default(),
            trend: false,
            pareto: false,
            price_range: (None, None),
            score_range: (None, None),
        }
    }
}

type XY = (f64, f64);

#[derive(Clone, Debug)]
pub(crate) struct Sample {
    pub(crate) name: String,
    pub(crate) xy: XY,
}

#[derive(Debug)]
pub(crate) struct Member {
    pub(crate) name: String,
    pub(crate) value: f64,
}

#[derive(Debug)]
pub(crate) struct Bin {
    pub(crate) lower: f64,
    pub(crate) upper: f64,
    pub(crate) members: Vec<Member>,
}

#[derive(Debug)]
pub(crate) enum Marks {
    Points(Vec<Sample>),
    Columns(Vec<Sample>),
    Line(Vec<XY>),
    Bins {
        metric: Metric,
        bins: Vec<Bin>,
    },
    Box {
        summary: DistributionSummary,
    },
    Violin {
        points: Vec<XY>,
        summary: DistributionSummary,
    },
}

#[derive(Debug)]
pub(crate) struct DistributionSummary {
    pub(crate) center: f64,
    pub(crate) quantiles: [f64; 5],
    pub(crate) members: Vec<Member>,
}

#[derive(Debug)]
pub(crate) struct Series {
    pub(crate) label: String,
    pub(crate) marks: Marks,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Axis {
    pub(crate) label: &'static str,
    pub(crate) scale: Scale,
    // Coordinates are transformed once, before drawing and hit testing.
    pub(crate) domain: XY,
}

#[derive(Debug)]
pub(crate) struct Chart {
    pub(crate) x: Axis,
    pub(crate) y: Axis,
    pub(crate) series: Vec<Series>,
    pub(crate) sample_count: usize,
    pub(crate) frontier: Vec<Sample>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Aggregate {
    Bin { series: usize, index: usize },
    Group { series: usize },
}

#[derive(Debug)]
pub(crate) struct AggregateMembers<'a> {
    pub(crate) label: &'a str,
    pub(crate) metric: &'static str,
    pub(crate) bounds: Option<(f64, f64)>,
    pub(crate) members: &'a [Member],
}

impl Chart {
    pub(crate) fn speaker_points(&self) -> impl Iterator<Item = &Sample> {
        self.series.iter().flat_map(|series| match &series.marks {
            Marks::Points(points) | Marks::Columns(points) => points.as_slice(),
            _ => &[],
        })
    }

    pub(crate) fn categories(&self) -> impl Iterator<Item = (usize, f64, &str)> {
        self.series
            .iter()
            .enumerate()
            .filter_map(|(index, series)| match &series.marks {
                Marks::Box { summary } | Marks::Violin { summary, .. } => {
                    Some((index, summary.center, series.label.as_str()))
                }
                _ => None,
            })
    }

    pub(crate) fn aggregate(&self, aggregate: Aggregate) -> Option<AggregateMembers<'_>> {
        let series = self.series.get(match aggregate {
            Aggregate::Bin { series, .. } | Aggregate::Group { series } => series,
        })?;
        let (metric, bounds, members) = match (aggregate, &series.marks) {
            (Aggregate::Bin { index, .. }, Marks::Bins { metric, bins }) => {
                let bin = bins.get(index)?;
                (metric.label(), Some((bin.lower, bin.upper)), &bin.members)
            }
            (
                Aggregate::Group { .. },
                Marks::Box { summary, .. } | Marks::Violin { summary, .. },
            ) => (self.y.label, None, &summary.members),
            _ => return None,
        };
        Some(AggregateMembers {
            label: &series.label,
            metric,
            bounds,
            members,
        })
    }
}

impl Query {
    pub(crate) fn chart(self, catalog: &Catalog, filter: &Filter) -> Result<Chart, String> {
        let rows = || catalog.summaries().filter(|&row| filter.matches(row));
        if self.view == View::Distribution {
            let groups = [
                (Metric::Score, Metric::ScoreSub),
                (Metric::ScoreEq, Metric::ScoreEqSub),
            ]
            .map(|(base, with_sub)| {
                let metric = if self.subwoofer { with_sub } else { base };
                let values = rows()
                    .filter(|row| row.value(base).is_some_and(|score| score != 0.0))
                    .filter_map(|row| {
                        Some(Member {
                            name: row.name.to_owned(),
                            value: row.value(metric)?,
                        })
                    })
                    .collect();
                (metric.label().to_owned(), metric, values)
            });
            let bins = BinOptions {
                start: Some(0.0),
                end: Some(10.0),
                ..BinOptions::default()
            };
            return histogram(Metric::Score.label(), groups.into_iter(), bins);
        }
        let (x, y, sx, sy, kind, group) = match self.view {
            View::Value => (
                Metric::Price,
                Metric::Score,
                Scale::Log,
                Scale::Linear,
                Kind::Scatter,
                Group::All,
            ),
            View::Components => (
                Metric::Score,
                self.component,
                Scale::Linear,
                Scale::Linear,
                Kind::Scatter,
                Group::All,
            ),
            _ => (
                self.x,
                self.y,
                self.x_scale,
                self.y_scale,
                self.kind,
                self.group,
            ),
        };
        let sx = if matches!(kind, Kind::Scatter | Kind::Bar) {
            sx
        } else {
            Scale::Linear
        };
        let sy = if kind == Kind::Histogram {
            Scale::Linear
        } else {
            sy
        };
        let mut group_index = HashMap::new();
        let mut grouped = Vec::<(String, Vec<Sample>)>::new();
        for row in rows() {
            let (Some(a), Some(b)) = (row.value(x), row.value(y)) else {
                continue;
            };
            if self.view == View::Components && a == 0.0 {
                continue;
            }
            if self.view == View::Value
                && (a <= 0.0
                    || b == 0.0
                    || !inside(a, self.price_range, (0.0, f64::INFINITY))
                    || !inside(b, self.score_range, (0.0, 10.0)))
            {
                continue;
            }
            let (Some(x_coord), Some(y_coord)) = (sx.position(a), sy.position(b)) else {
                continue;
            };
            let group = group.value(row);
            let label = if group.is_empty() { "Unknown" } else { group };
            // The site assigns colors and orders tied points by first group occurrence.
            let index = *group_index.entry(label).or_insert_with(|| {
                let index = grouped.len();
                grouped.push((label.to_owned(), Vec::new()));
                index
            });
            grouped[index].1.push(Sample {
                name: row.name.to_owned(),
                // Match the website by estimating density in the source units.
                xy: (
                    x_coord,
                    if matches!(kind, Kind::Box | Kind::Violin) {
                        b
                    } else {
                        y_coord
                    },
                ),
            });
        }
        match kind {
            Kind::Histogram => histogram(
                x.label(),
                grouped.into_iter().map(|(label, points)| {
                    (
                        label,
                        x,
                        points
                            .into_iter()
                            .map(|point| Member {
                                name: point.name,
                                value: sx.value(point.xy.0),
                            })
                            .collect(),
                    )
                }),
                self.bins,
            ),
            Kind::Box | Kind::Violin => distributions(kind, y.label(), sy, grouped),
            Kind::Scatter | Kind::Bar => {
                let all: Vec<_> = grouped.iter().flat_map(|(_, points)| points).collect();
                let mut x_domain =
                    extent(all.iter().map(|p| p.xy.0)).ok_or("No samples match these filters.")?;
                let mut y_domain =
                    extent(all.iter().map(|p| p.xy.1)).ok_or("No samples match these filters.")?;
                if kind == Kind::Bar && sy == Scale::Linear {
                    y_domain.0 = y_domain.0.min(0.0);
                }
                x_domain = pad(x_domain);
                y_domain = if self.view == View::Value {
                    (0.0, 10.0)
                } else {
                    pad(y_domain)
                };
                if kind == Kind::Bar
                    && sy == Scale::Linear
                    && y_domain.0 < 0.0
                    && all.iter().all(|p| p.xy.1 >= 0.0)
                {
                    y_domain.0 = 0.0;
                }
                let count = all.len();
                let mut lines = Vec::new();
                let mut frontier = Vec::new();
                if self.view == View::Value || (self.view == View::Custom && self.pareto) {
                    frontier = pareto(
                        all.iter()
                            .copied()
                            .filter(|p| self.view != View::Value || p.xy.1 > 0.0),
                        true,
                    );
                    lines.push(frontier_line("Pareto (best value)", &frontier));
                    if self.view == View::Custom {
                        let worst = pareto(all.iter().copied(), false);
                        lines.push(frontier_line("Pareto (worst value)", &worst));
                    }
                }
                if self.view == View::Custom
                    && self.trend
                    && let Some(line) = regression(&all)
                {
                    lines.push(Series {
                        label: "Trend line".into(),
                        marks: Marks::Line(line),
                    });
                }
                let mut series: Vec<_> = grouped
                    .into_iter()
                    .map(|(label, points)| Series {
                        label,
                        marks: if kind == Kind::Bar {
                            Marks::Columns(points)
                        } else {
                            Marks::Points(points)
                        },
                    })
                    .collect();
                series.extend(lines);
                Ok(Chart {
                    x: axis(x.label(), sx, x_domain),
                    y: axis(y.label(), sy, y_domain),
                    series,
                    sample_count: count,
                    frontier,
                })
            }
        }
    }
}

fn axis(label: &'static str, scale: Scale, domain: XY) -> Axis {
    Axis {
        label,
        scale,
        domain,
    }
}
fn inside(v: f64, range: (Option<f64>, Option<f64>), default: XY) -> bool {
    v >= range.0.unwrap_or(default.0) && v <= range.1.unwrap_or(default.1)
}

fn extent(values: impl IntoIterator<Item = f64>) -> Option<XY> {
    values
        .into_iter()
        .filter(|v| v.is_finite())
        .fold(None, |ext, v| {
            Some(ext.map_or((v, v), |(lo, hi): XY| (lo.min(v), hi.max(v))))
        })
}

fn pad((lo, hi): XY) -> XY {
    let space = if lo < hi {
        (hi - lo) * 0.04
    } else {
        lo.abs().max(1.0) * 0.04
    };
    (lo - space, hi + space)
}

fn pareto<'a>(points: impl Iterator<Item = &'a Sample>, maximize: bool) -> Vec<Sample> {
    let mut points: Vec<_> = points.collect();
    let order = |a: f64, b: f64| a.partial_cmp(&b).unwrap_or_else(|| a.total_cmp(&b));
    points.sort_by(|a, b| {
        order(a.xy.0, b.xy.0)
            .then_with(|| {
                if maximize {
                    order(b.xy.1, a.xy.1)
                } else {
                    order(a.xy.1, b.xy.1)
                }
            })
            .then_with(|| a.name.cmp(&b.name))
    });
    let mut frontier: Vec<Sample> = Vec::new();
    for point in points {
        if frontier.last().is_none_or(|last| {
            let improves = if maximize {
                point.xy.1 > last.xy.1
            } else {
                point.xy.1 < last.xy.1
            };
            improves || point.xy == last.xy
        }) {
            frontier.push(point.clone());
        }
    }
    frontier
}

fn frontier_line(label: &str, samples: &[Sample]) -> Series {
    let mut coordinates: Vec<_> = samples.iter().map(|sample| sample.xy).collect();
    coordinates.dedup();
    Series {
        label: label.into(),
        marks: Marks::Line(coordinates),
    }
}

fn regression(points: &[&Sample]) -> Option<Vec<XY>> {
    let (min, max) = extent(points.iter().map(|p| p.xy.0))?;
    if min == max {
        return None;
    }
    let count = points.len() as f64;
    let x = points.iter().map(|p| p.xy.0).sum::<f64>() / count;
    let y = points.iter().map(|p| p.xy.1).sum::<f64>() / count;
    let variance = points.iter().map(|p| (p.xy.0 - x).powi(2)).sum::<f64>();
    let covariance = points
        .iter()
        .map(|p| (p.xy.0 - x) * (p.xy.1 - y))
        .sum::<f64>();
    let slope = covariance / variance;
    Some(vec![
        (min, y + (min - x) * slope),
        (max, y + (max - x) * slope),
    ])
}

fn histogram(
    label: &'static str,
    groups: impl Iterator<Item = (String, Metric, Vec<Member>)>,
    bins: BinOptions,
) -> Result<Chart, String> {
    let groups: Vec<_> = groups.collect();
    let (lo, hi) = extent(
        groups
            .iter()
            .flat_map(|(_, _, members)| members.iter().map(|member| member.value)),
    )
    .ok_or("No samples match these filters.")?;
    let left = bins.start.unwrap_or(lo);
    let right = bins.end.unwrap_or(if hi == lo {
        hi + lo.abs().max(1.0) * 0.01
    } else {
        hi
    });
    if right <= left {
        return Err("Histogram end must be greater than its start.".into());
    }
    let count = bins
        .width
        .map_or(bins.count, |width| ((right - left) / width).ceil() as usize);
    if !(1..=200).contains(&count) {
        return Err("Choose between 1 and 200 histogram bins.".into());
    }
    let width = bins.width.unwrap_or((right - left) / count as f64);
    let mut edges: Vec<_> = (0..count).map(|i| left + i as f64 * width).collect();
    edges.push(right);
    let mut max = 1;
    let mut sample_count = 0;
    let series = groups
        .into_iter()
        .map(|(label, metric, members)| {
            let mut bins: Vec<_> = edges
                .windows(2)
                .map(|edge| Bin {
                    lower: edge[0],
                    upper: edge[1],
                    members: Vec::new(),
                })
                .collect();
            for member in members
                .into_iter()
                .filter(|member| member.value >= left && member.value <= right)
            {
                let idx = edges[1..]
                    .partition_point(|edge| *edge < member.value)
                    .min(count - 1);
                bins[idx].members.push(member);
            }
            for bin in &bins {
                max = max.max(bin.members.len());
                sample_count += bin.members.len();
            }
            Series {
                label,
                marks: Marks::Bins { metric, bins },
            }
        })
        .collect();
    Ok(Chart {
        x: axis(label, Scale::Linear, (left, right)),
        y: axis("Count", Scale::Linear, (0.0, max as f64)),
        series,
        sample_count,
        frontier: Vec::new(),
    })
}

fn distributions(
    kind: Kind,
    label: &'static str,
    scale: Scale,
    groups: Vec<(String, Vec<Sample>)>,
) -> Result<Chart, String> {
    let domain = extent(groups.iter().flat_map(|(_, points)| points).map(|p| p.xy.1))
        .map(|(lo, hi)| (scale.coordinate(lo), scale.coordinate(hi)))
        .ok_or("No samples match these filters.")?;
    let total = groups.iter().map(|(_, points)| points.len()).sum();
    let count = groups.len() as f64;
    let series = groups
        .into_iter()
        .enumerate()
        .map(|(index, (label, points))| {
            let mut y: Vec<_> = points.iter().map(|point| point.xy.1).collect();
            y.sort_by(f64::total_cmp);
            let center = index as f64 + 0.5;
            let n = y.len();
            let summary = DistributionSummary {
                center,
                quantiles: [y[0], y[n / 4], y[n / 2], y[3 * n / 4], y[n - 1]]
                    .map(|value| scale.coordinate(value)),
                members: points
                    .into_iter()
                    .map(|point| Member {
                        name: point.name,
                        value: point.xy.1,
                    })
                    .collect(),
            };
            let marks = if kind == Kind::Box {
                Marks::Box { summary }
            } else {
                Marks::Violin {
                    points: density(center, &y, y[0], y[n - 1], scale),
                    summary,
                }
            };
            Series { label, marks }
        })
        .collect();
    Ok(Chart {
        x: axis("", Scale::Linear, (0.0, count)),
        y: axis(label, scale, pad(domain)),
        series,
        sample_count: total,
        frontier: Vec::new(),
    })
}

fn density(center: f64, values: &[f64], lo: f64, hi: f64, scale: Scale) -> Vec<XY> {
    let count = values.len() as f64;
    let mean = values.iter().sum::<f64>() / count;
    let sd = (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / count).sqrt();
    let span = hi - lo;
    let bandwidth = (1.06 * if sd > 0.0 { sd } else { 1.0 } * count.powf(-0.2))
        .max(if span > 0.0 { span / 50.0 } else { 1.0 });
    let density: Vec<_> = (0..=40)
        .map(|i| {
            let y = lo + span * (f64::from(i) / 40.0);
            let density = values
                .iter()
                .map(|v| (-0.5 * ((y - v) / bandwidth).powi(2)).exp())
                .sum::<f64>();
            (density, scale.coordinate(y))
        })
        .collect();
    let largest = density.iter().map(|p| p.0).fold(0.0, f64::max);
    density
        .iter()
        .map(|&(d, y)| (center - d / largest * 0.42, y))
        .chain(
            density
                .iter()
                .rev()
                .map(|&(d, y)| (center + d / largest * 0.42, y)),
        )
        .collect()
}

#[cfg(test)]
pub(crate) const FIXTURE: &str = r#"{
  "A Pair": {"brand":"A","shape":"bookshelves","type":"passive","price":"200","amount":"pair","default_measurement":"alt","measurements":{"asr":{"origin":"ASR","quality":"high","pref_rating":{"pref_score":9.0}},"alt":{"origin":"Vendor","quality":"high","pref_rating":{"pref_score":4.0,"pref_score_wsub":6.0,"lfx_hz":53},"pref_rating_eq":{"pref_score":6.0,"pref_score_wsub":7.0},"estimates":{"ref_3dB":54.0}}}},
  "B Single": {"brand":"B","shape":"bookshelves","type":"active","price":"100","amount":"each","default_measurement":"asr","measurements":{"asr":{"origin":"ASR","quality":"high","pref_rating":{"pref_score":5.0,"pref_score_wsub":8.0,"lfx_hz":48},"pref_rating_eq":{"pref_score":7.0,"pref_score_wsub":8.0},"estimates":{"ref_3dB":48.0}}}},
  "C Tied": {"brand":"B","shape":"floorstanders","price":"125","amount":"each","default_measurement":"asr","measurements":{"asr":{"origin":"ASR","quality":"high","pref_rating":{"pref_score":5.0,"pref_score_wsub":6.0,"lfx_hz":43},"estimates":{"ref_3dB":43.0}}}},
  "D Better": {"brand":"D","shape":"floorstanders","price":"250","amount":"each","default_measurement":"asr","measurements":{"asr":{"origin":"ASR","quality":"high","pref_rating":{"pref_score":8.0,"lfx_hz":35},"estimates":{"ref_3dB":35.0}}}},
  "E No score": {"brand":"D","shape":"bookshelves","price":"50","amount":"each","default_measurement":"asr","measurements":{"asr":{"origin":"ASR","quality":"high"}}},
  "F Free": {"brand":"F","shape":"bookshelves","price":"0","amount":"each","default_measurement":"asr","measurements":{"asr":{"origin":"ASR","quality":"low","pref_rating":{"pref_score":9.0,"lfx_hz":30}}}}
}"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn bin_counts(bins: &[Bin]) -> Vec<(f64, f64, usize)> {
        bins.iter()
            .map(|bin| (bin.lower, bin.upper, bin.members.len()))
            .collect()
    }

    #[test]
    fn ranking_uses_the_published_default_and_keeps_score_ties_stable() {
        let catalog: Catalog = serde_json::from_str(FIXTURE).unwrap();
        let mut search = crate::speaker_search::SpeakerSearch {
            quality: [true, false, false, false],
            sort: Rank::Metric(Metric::Score),
            ..Default::default()
        };
        let values = search.search(&catalog, "").unwrap();
        let names: Vec<_> = values.iter().map(|row| row.name).collect();
        assert_eq!(
            names,
            ["D Better", "C Tied", "B Single", "A Pair", "E No score"]
        );
        assert_eq!(values[3].value(Metric::Price), Some(100.0));
        search.sort = Rank::Metric(Metric::F3);
        assert_eq!(
            search.search(&catalog, "single b").unwrap()[0].name,
            "B Single"
        );
    }

    #[test]
    fn pareto_excludes_missing_rows_and_prefers_the_best_score_at_each_price() {
        let catalog: Catalog = serde_json::from_str(FIXTURE).unwrap();
        let chart = Query::default()
            .chart(&catalog, &Filter::default())
            .unwrap();
        assert_eq!(chart.sample_count, 4);
        let names: Vec<_> = chart
            .frontier
            .iter()
            .map(|sample| sample.name.as_str())
            .collect();
        assert_eq!(names, ["B Single", "D Better"]);
        assert_eq!(chart.x.scale.value(chart.frontier[0].xy.0), 100.0);
        let filtered = Query {
            price_range: (Some(101.0), None),
            ..Default::default()
        }
        .chart(&catalog, &Filter::default())
        .unwrap();
        assert_eq!(filtered.sample_count, 2);
        assert_eq!(filtered.frontier[0].name, "C Tied");
    }

    #[test]
    fn score_components_plot_the_published_default_against_the_score() {
        let catalog: Catalog = serde_json::from_str(FIXTURE).unwrap();
        let chart = Query {
            view: View::Components,
            component: Metric::Lfx,
            ..Default::default()
        }
        .chart(&catalog, &Filter::default())
        .unwrap();
        assert_eq!(chart.x.label, Metric::Score.label());
        assert_eq!(chart.y.label, Metric::Lfx.label());
        assert_eq!(chart.speaker_points().next().unwrap().xy, (4.0, 53.0));
    }

    #[test]
    fn score_distribution_uses_fixed_bounds_and_requires_each_base_score() {
        let catalog: Catalog = serde_json::from_str(
            r#"{
            "A": {"default_measurement":"m", "measurements":{"m":{"origin":"ASR",
                "pref_rating":{"pref_score":4,"pref_score_wsub":6},
                "pref_rating_eq":{"pref_score":0,"pref_score_wsub":9}}}},
            "B": {"default_measurement":"m", "measurements":{"m":{"origin":"ASR",
                "pref_rating":{"pref_score":0,"pref_score_wsub":8},
                "pref_rating_eq":{"pref_score":5,"pref_score_wsub":10}}}},
            "C": {"default_measurement":"m", "measurements":{"m":{"origin":"ASR",
                "pref_rating":{"pref_score":7,"pref_score_wsub":10.5}}}}
        }"#,
        )
        .unwrap();
        let chart = Query {
            view: View::Distribution,
            subwoofer: true,
            ..Default::default()
        }
        .chart(&catalog, &Filter::default())
        .unwrap();
        assert_eq!(chart.x.domain, (0.0, 10.0));
        assert_eq!(chart.sample_count, 2);
        for (series, (expected, name, metric)) in chart.series.iter().zip([
            ((5.5, 6.0, 1), "A", Metric::ScoreSub),
            ((9.5, 10.0, 1), "B", Metric::ScoreEqSub),
        ]) {
            let Marks::Bins {
                metric: actual_metric,
                bins,
            } = &series.marks
            else {
                panic!("expected a histogram");
            };
            assert_eq!(*actual_metric, metric);
            assert_eq!(bins.len(), 20);
            let counts = bin_counts(bins);
            assert_eq!(counts[0], (0.0, 0.5, 0));
            let members = bins.iter().flat_map(|bin| &bin.members).collect::<Vec<_>>();
            assert_eq!(
                counts
                    .into_iter()
                    .filter(|bin| bin.2 > 0)
                    .collect::<Vec<_>>(),
                [expected]
            );
            assert_eq!(members.len(), 1);
            assert_eq!(members[0].name, name);
            assert_eq!(members[0].value, expected.1);
        }
    }

    #[test]
    fn custom_histogram_counts_boundary_samples_once_and_respects_bin_controls() {
        let catalog: Catalog = serde_json::from_str(FIXTURE).unwrap();
        let query = Query {
            view: View::Custom,
            kind: Kind::Histogram,
            x: Metric::Price,
            bins: BinOptions {
                count: 2,
                width: Some(100.0),
                start: Some(0.0),
                end: Some(200.0),
            },
            ..Default::default()
        };
        let chart = query.chart(&catalog, &Filter::default()).unwrap();
        let Marks::Bins { bins, .. } = &chart.series[0].marks else {
            panic!("expected histogram");
        };
        assert_eq!(bin_counts(bins), [(0.0, 100.0, 3), (100.0, 200.0, 1)]);
        assert_eq!(
            bins[0]
                .members
                .iter()
                .map(|member| member.name.as_str())
                .collect::<Vec<_>>(),
            ["A Pair", "B Single", "F Free"]
        );
        assert_eq!(bins[1].members[0].name, "C Tied");
        assert_eq!(chart.sample_count, 4);
    }

    #[test]
    fn grouped_distributions_keep_site_order_and_the_plotted_five_number_summary() {
        let catalog: Catalog = serde_json::from_str(FIXTURE).unwrap();
        for kind in [Kind::Box, Kind::Violin] {
            let chart = Query {
                view: View::Custom,
                kind,
                group: Group::Power,
                ..Default::default()
            }
            .chart(&catalog, &Filter::default())
            .unwrap();
            let labels: Vec<_> = chart
                .series
                .iter()
                .map(|series| series.label.as_str())
                .collect();
            assert_eq!(labels, ["passive", "active", "Unknown"]);
            let summary = match &chart.series[2].marks {
                Marks::Box { summary, .. } | Marks::Violin { summary, .. } => summary,
                _ => panic!("expected a grouped distribution"),
            };
            assert_eq!(summary.members.len(), 3);
            assert_eq!(
                summary
                    .members
                    .iter()
                    .map(|member| (member.name.as_str(), member.value))
                    .collect::<Vec<_>>(),
                [("C Tied", 5.0), ("D Better", 8.0), ("F Free", 9.0)]
            );
            assert_eq!(summary.quantiles, [5.0, 5.0, 8.0, 9.0, 9.0]);
        }
    }

    #[test]
    fn log_violin_outline_matches_the_website_in_price_units() {
        let catalog: Catalog =
            serde_json::from_str(include_str!("../tests/fixtures/statistics.json")).unwrap();
        let chart = Query {
            view: View::Custom,
            kind: Kind::Violin,
            x: Metric::Score,
            y: Metric::Price,
            y_scale: Scale::Log,
            ..Default::default()
        }
        .chart(
            &catalog,
            &Filter {
                brand: "Test".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let Marks::Violin { points, summary } = &chart.series[0].marks else {
            panic!("expected a violin");
        };
        // The website polygon for prices 10, 50, 100, and 1000, expressed in
        // category-width and log10(price) coordinates before viewport layout.
        let expected = [
            (0.08431916842685161, 1.0),
            (0.142993490100029, 2.41077723337721),
            (0.28857153620946085, 2.7032913781186614),
            (0.3485195172396721, 2.8765065042658815),
            (0.3526917538242501, 3.0),
        ];
        for (index, (x, y)) in [0, 10, 20, 30, 40].into_iter().zip(expected) {
            let (actual_x, actual_y) = points[index];
            assert!(
                (actual_x - x).abs() < 1e-12 && (actual_y - y).abs() < 1e-12,
                "point {index}: {:?}",
                points[index]
            );
        }
        let mut prices: Vec<_> = summary.members.iter().map(|member| member.value).collect();
        prices.sort_by(f64::total_cmp);
        assert_eq!(prices, [10.0, 50.0, 100.0, 1000.0]);
    }

    #[test]
    fn log_chart_drops_nonpositive_axes_and_builds_both_frontiers() {
        let catalog: Catalog = serde_json::from_str(FIXTURE).unwrap();
        let query = Query {
            view: View::Custom,
            x: Metric::Price,
            x_scale: Scale::Log,
            group: Group::Shape,
            trend: true,
            pareto: true,
            ..Default::default()
        };
        let chart = query.chart(&catalog, &Filter::default()).unwrap();
        assert_eq!(chart.sample_count, 4);
        assert_eq!(
            chart
                .series
                .iter()
                .filter(|s| matches!(s.marks, Marks::Line(_)))
                .count(),
            3
        );
        for kind in [Kind::Box, Kind::Violin, Kind::Bar] {
            let chart = Query { kind, ..query }
                .chart(&catalog, &Filter::default())
                .unwrap();
            assert!(!chart.series.is_empty());
        }
    }

    #[test]
    fn custom_chart_matches_the_website_histogram_edges_and_counts() {
        let catalog: Catalog =
            serde_json::from_str(include_str!("../tests/fixtures/statistics.json")).unwrap();
        let filter = Filter {
            brand: "Test".into(),
            ..Default::default()
        };
        for width in [None, Some(50.0)] {
            let chart = Query {
                view: View::Custom,
                kind: Kind::Histogram,
                x: Metric::Price,
                bins: BinOptions {
                    count: 2,
                    width,
                    start: Some(0.0),
                    end: Some(100.0),
                },
                ..Default::default()
            }
            .chart(&catalog, &filter)
            .unwrap();
            let Marks::Bins { bins, .. } = &chart.series[0].marks else {
                panic!("expected histogram");
            };
            assert_eq!(bin_counts(bins), [(0.0, 50.0, 3), (50.0, 100.0, 1)]);
            assert_eq!(chart.sample_count, 4);
        }
    }

    #[test]
    fn custom_chart_matches_the_website_trend_and_frontiers_on_log_axes() {
        let catalog: Catalog =
            serde_json::from_str(include_str!("../tests/fixtures/statistics.json")).unwrap();
        let filter = Filter {
            brand: "Test".into(),
            ..Default::default()
        };
        let chart = Query {
            view: View::Custom,
            x: Metric::Price,
            x_scale: Scale::Log,
            y_scale: Scale::Log,
            trend: true,
            pareto: true,
            ..Default::default()
        }
        .chart(&catalog, &filter)
        .unwrap();
        let mut points: Vec<_> = chart.speaker_points().collect();
        points.sort_by(|left, right| left.xy.0.total_cmp(&right.xy.0));
        let names: Vec<_> = points.iter().map(|point| point.name.as_str()).collect();
        assert_eq!(names, ["Test Pair", "Test Hundred", "Test Thousand"]);
        let line = |label| {
            chart
                .series
                .iter()
                .find_map(|series| match &series.marks {
                    Marks::Line(values) if series.label == label => Some(values.as_slice()),
                    _ => None,
                })
                .unwrap()
        };
        let coordinates: Vec<_> = points.iter().map(|point| point.xy).collect();
        assert_eq!(line("Pareto (best value)"), coordinates);
        assert_eq!(line("Pareto (worst value)"), &coordinates[..1]);
        let trend = line("Trend line");
        assert_eq!(trend.len(), 2);
        for (actual, expected) in trend.iter().zip([coordinates[0], coordinates[2]]) {
            assert!((actual.0 - expected.0).abs() < 1e-9);
            assert!((actual.1 - expected.1).abs() < 1e-9);
        }
    }

    #[test]
    fn pareto_keeps_equal_value_models_and_matches_website_frontiers() {
        let catalog: Catalog =
            serde_json::from_str(include_str!("../tests/fixtures/statistics.json")).unwrap();
        let filter = Filter {
            brand: "Tie".into(),
            ..Default::default()
        };
        for view in [View::Value, View::Custom] {
            let chart = Query {
                view,
                x: Metric::Price,
                group: Group::Shape,
                pareto: true,
                ..Default::default()
            }
            .chart(&catalog, &filter)
            .unwrap();
            assert_eq!(chart.speaker_points().count(), 6);
            let names: Vec<_> = chart
                .frontier
                .iter()
                .map(|sample| sample.name.as_str())
                .collect();
            assert_eq!(names, ["Tie B High", "Tie C Equal", "Tie E Top"]);
            if view == View::Custom {
                let lines: Vec<_> = chart
                    .series
                    .iter()
                    .filter_map(|series| match &series.marks {
                        Marks::Line(points) => Some(points.as_slice()),
                        _ => None,
                    })
                    .collect();
                assert_eq!(lines, [&[(100.0, 7.0), (200.0, 8.0)][..], &[(100.0, 2.0)]]);
            }
        }
    }
}
