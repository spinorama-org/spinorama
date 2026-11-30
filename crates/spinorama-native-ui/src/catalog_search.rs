use std::collections::BTreeMap;

mod bitap;
use bitap::Bitap;

type Scores<'a> = BTreeMap<&'a str, f64>;

pub(crate) fn scores<'a>(
    records: impl Iterator<Item = (&'a str, [&'a str; 4])>,
    query: &str,
) -> Option<Scores<'a>> {
    if query.is_empty() {
        return None;
    }
    // Use the same query characters as the website's URL search box.
    let query: String = query
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '&' {
                c
            } else {
                ' '
            }
        })
        .collect();
    if query.trim().is_empty() {
        return Some(records.map(|(name, _)| (name, 100.0)).collect());
    }

    let index = Index(
        records
            .map(|(name, fields)| Record {
                name,
                fields: fields.map(Field::new),
            })
            .collect(),
    );
    let words: Vec<_> = query.trim().split(' ').collect();
    let mut matches = index.rank(words.clone());
    if matches.is_empty() && words.len() > 1 {
        let clauses: Vec<_> = words
            .iter()
            .map(|word| Clause::new(Fields::BrandOrModel, Mode::Include, word))
            .collect();
        matches = index.search(&clauses);
    }
    if let Some(minimum) = matches.values().copied().reduce(f64::min) {
        // search.js drops weak matches when there is a substantially better one.
        if minimum < 1e-6 {
            if matches.len() > 5 {
                matches.retain(|_, score| *score < 0.01);
            }
        } else {
            matches.retain(|_, score| *score <= minimum * 100.0);
        }
    }
    Some(matches)
}

pub(crate) fn model_from_name<'a>(name: &'a str, brand: &str) -> &'a str {
    name.strip_prefix(brand)
        .and_then(|suffix| suffix.strip_prefix(' '))
        .unwrap_or(name)
}

pub(crate) fn website_id(name: &str) -> String {
    name.replace(['\'', '.', '+', '&', ' ', '|'], "-")
}

struct Index<'a>(Vec<Record<'a>>);

struct Record<'a> {
    name: &'a str,
    fields: [Field; 4],
}

struct Field {
    text: String,
    units: Vec<u16>,
    weight: f64,
}

impl Field {
    fn new(text: &str) -> Self {
        let words = text
            .split(|ch: char| ch.is_ascii_whitespace() || ch == '\u{a0}')
            .filter(|word| !word.is_empty())
            .count();
        // Fuse rounds its field norm to three decimal places and divides the
        // key weights evenly across brand, model, type, and shape.
        let norm = (1000.0 / (words.max(1) as f64).sqrt()).round() / 1000.0;
        let text = text.to_lowercase();
        let units = text.encode_utf16().collect();
        Self {
            text,
            units,
            weight: norm / 4.0,
        }
    }
}

#[derive(Clone, Copy)]
enum Fields {
    Brand,
    Model,
    BrandOrModel,
    All,
}

impl Fields {
    fn select(self, fields: &[Field; 4]) -> &[Field] {
        match self {
            Self::Brand => &fields[..1],
            Self::Model => &fields[1..2],
            Self::BrandOrModel => &fields[..2],
            Self::All => fields,
        }
    }
}

impl<'a> Index<'a> {
    fn search(&self, clauses: &[Clause]) -> Scores<'a> {
        self.0
            .iter()
            .filter_map(|record| {
                let score = clauses
                    .iter()
                    .try_fold(1.0, |score, clause| Some(score * clause.score(record)?))?;
                Some((record.name, score))
            })
            .collect()
    }

    fn known(&self, fields: Fields, word: &str) -> bool {
        !word.is_empty()
            && self.0.iter().any(|record| {
                fields
                    .select(&record.fields)
                    .iter()
                    .any(|field| field.text == word)
            })
    }

    fn one(&self, word: &str) -> Scores<'a> {
        let word = word.to_ascii_lowercase();
        let mode = if self.known(Fields::BrandOrModel, &word) {
            Mode::Prefix
        } else {
            Mode::Fuzzy
        };
        self.search(&[Clause::new(Fields::All, mode, &word)])
    }

    fn two(&self, first: &str, second: &str) -> Scores<'a> {
        use Fields::{All, Brand, Model};
        use Mode::{Fuzzy, Include};
        if self.known(Brand, first) {
            for field in [Brand, Model]
                .into_iter()
                .filter(|&field| self.known(field, second))
            {
                let exact = self.search(&[
                    Clause::new(Brand, Include, first),
                    Clause::new(field, Include, second),
                ]);
                if !exact.is_empty() {
                    return exact;
                }
            }
        }
        let spaced = format!("{first} {second}");
        for combined in [&spaced, &format!("{first}{second}")] {
            if self.known(Fields::BrandOrModel, combined) {
                return self.one(combined);
            }
        }
        for field in [Model, Brand] {
            let matches = self.search(&[
                Clause::new(field, Fuzzy, first),
                Clause::new(Model, Fuzzy, second),
            ]);
            if !matches.is_empty() {
                return matches;
            }
        }
        self.search(&[Clause::new(All, Fuzzy, &spaced)])
    }

    fn rank(&self, words: Vec<&str>) -> Scores<'a> {
        let mut words: Vec<_> = words.into_iter().map(std::borrow::Cow::Borrowed).collect();
        while words.len() > 2 {
            // Search combines a known two-word brand or model before trying the
            // first word as a brand with the remaining words as a model.
            let pair = (0..2).find_map(|i| {
                let pair = format!("{} {}", words[i], words[i + 1]);
                self.known(Fields::BrandOrModel, &pair).then_some((i, pair))
            });
            if let Some((i, pair)) = pair {
                words.splice(i..i + 2, [std::borrow::Cow::Owned(pair)]);
            } else if self.known(Fields::Brand, &words[0]) {
                return self.two(&words[0], &words[1..].join(" "));
            } else {
                return self.search(&[Clause::new(Fields::All, Mode::Fuzzy, &words.join(" "))]);
            }
        }
        match words.as_slice() {
            [first, second, ..] => self.two(first, second),
            [word] => self.one(word),
            [] => Scores::new(),
        }
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Fuzzy,
    Prefix,
    Include,
}

enum Term {
    Fuzzy(Bitap),
    Prefix(String),
    Include(String),
}

struct Clause {
    fields: Fields,
    terms: Vec<Term>,
}

impl Clause {
    fn new(fields: Fields, mode: Mode, text: &str) -> Self {
        let text = text.to_ascii_lowercase();
        let terms = text
            .split_ascii_whitespace()
            .enumerate()
            .map(|(index, word)| match (index, mode) {
                (0, Mode::Prefix) => Term::Prefix(word.into()),
                (0, Mode::Include) => Term::Include(word.into()),
                _ => Term::Fuzzy(Bitap::new(word)),
            })
            .collect();
        Self { fields, terms }
    }

    fn score(&self, record: &Record<'_>) -> Option<f64> {
        self.fields
            .select(&record.fields)
            .iter()
            .filter_map(|field| self.field_score(field))
            .reduce(|left, right| left * right)
    }

    fn field_score(&self, field: &Field) -> Option<f64> {
        if self.terms.is_empty() || field.text.trim().is_empty() {
            return None;
        }
        let sum = self.terms.iter().try_fold(0.0, |sum, term| {
            let score = match term {
                Term::Fuzzy(pattern) => pattern.score(&field.units),
                Term::Prefix(prefix) => field.text.starts_with(prefix).then_some(0.0),
                Term::Include(word) => field.text.contains(word).then_some(0.0),
            }?;
            Some(sum + score)
        })?;
        let score = sum / self.terms.len() as f64;
        let score = if score == 0.0 { f64::EPSILON } else { score };
        Some(score.powf(field.weight))
    }
}
