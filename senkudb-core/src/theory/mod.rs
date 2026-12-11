//! Relational theory: attribute closure, candidate keys, minimal cover,
//! normal forms, lossless-join checks and decomposition algorithms.

use crate::error::{Result, SenkuError};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// A set of attribute names, always stored upper-case.
pub type AttrSet = BTreeSet<String>;

/// One functional dependency `lhs -> rhs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fd {
    pub lhs: AttrSet,
    pub rhs: AttrSet,
}

impl Fd {
    pub fn new(lhs: &[&str], rhs: &[&str]) -> Self {
        Fd {
            lhs: lhs.iter().map(|a| a.to_ascii_uppercase()).collect(),
            rhs: rhs.iter().map(|a| a.to_ascii_uppercase()).collect(),
        }
    }

    pub fn from_sets(lhs: AttrSet, rhs: AttrSet) -> Self {
        Fd { lhs, rhs }
    }

    /// True when every right-hand attribute also occurs on the left.
    pub fn is_trivial(&self) -> bool {
        self.rhs.is_subset(&self.lhs)
    }
}

impl fmt::Display for Fd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} -> {}", set_text(&self.lhs), set_text(&self.rhs))
    }
}

/// A relation schema used by the decomposition algorithms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schema {
    pub name: String,
    pub attributes: AttrSet,
}

impl Schema {
    pub fn new(name: impl Into<String>, attributes: &[&str]) -> Self {
        Schema {
            name: name.into(),
            attributes: attributes.iter().map(|a| a.to_ascii_uppercase()).collect(),
        }
    }

    pub fn from_set(name: impl Into<String>, attributes: AttrSet) -> Self {
        Schema {
            name: name.into(),
            attributes,
        }
    }

    pub fn contains(&self, fd: &Fd) -> bool {
        fd.lhs.is_subset(&self.attributes) && fd.rhs.is_subset(&self.attributes)
    }
}

impl fmt::Display for Schema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.name, set_text(&self.attributes))
    }
}

/// The strongest normal form a schema satisfies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NormalForm {
    First,
    Second,
    Third,
    Bcnf,
}

impl NormalForm {
    pub fn label(self) -> &'static str {
        match self {
            NormalForm::First => "1NF",
            NormalForm::Second => "2NF",
            NormalForm::Third => "3NF",
            NormalForm::Bcnf => "BCNF",
        }
    }
}

impl fmt::Display for NormalForm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Render an attribute set as `{A, B}`.
pub fn set_text(set: &AttrSet) -> String {
    if set.is_empty() {
        "{}".to_string()
    } else {
        format!("{{{}}}", set.iter().cloned().collect::<Vec<_>>().join(", "))
    }
}

fn normalise_fd(fd: &Fd) -> Fd {
    Fd {
        lhs: fd.lhs.iter().map(|a| a.to_ascii_uppercase()).collect(),
        rhs: fd.rhs.iter().map(|a| a.to_ascii_uppercase()).collect(),
    }
}

/// Split every FD so that each right-hand side is a single attribute.
pub fn split_rhs(fds: &[Fd]) -> Vec<Fd> {
    let mut out = Vec::new();
    for fd in fds {
        let fd = normalise_fd(fd);
        if fd.rhs.is_empty() {
            continue;
        }
        for attr in &fd.rhs {
            out.push(Fd::from_sets(
                fd.lhs.clone(),
                [attr.clone()].into_iter().collect(),
            ));
        }
    }
    out
}

/// Attribute closure: everything implied by `attrs` under `fds`.
pub fn closure(attrs: &AttrSet, fds: &[Fd]) -> AttrSet {
    let mut result: AttrSet = attrs.iter().map(|a| a.to_ascii_uppercase()).collect();
    loop {
        let mut changed = false;
        for fd in fds {
            let lhs: AttrSet = fd.lhs.iter().map(|a| a.to_ascii_uppercase()).collect();
            if lhs.is_subset(&result) {
                for attr in &fd.rhs {
                    if result.insert(attr.to_ascii_uppercase()) {
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            return result;
        }
    }
}

/// True when `attrs` is a superkey of `attributes`.
pub fn is_superkey(attrs: &AttrSet, attributes: &AttrSet, fds: &[Fd]) -> bool {
    closure(attrs, fds).is_superset(attributes)
}

/// All candidate keys, smallest first.
pub fn candidate_keys(attributes: &AttrSet, fds: &[Fd]) -> Vec<AttrSet> {
    let attrs: Vec<String> = attributes.iter().cloned().collect();
    let n = attrs.len();
    if n > 16 {
        // Avoid exponential blow-up on absurd schemas; use the standard
        // "grow from a core" heuristic instead of full enumeration.
        return heuristic_keys(attributes, fds);
    }
    let mut found: Vec<AttrSet> = Vec::new();
    let limit: u64 = 1u64 << n;
    for mask in 1u64..limit {
        let candidate: AttrSet = attrs
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1u64 << i) != 0)
            .map(|(_, a)| a.clone())
            .collect();
        if closure(&candidate, fds).is_superset(attributes)
            && !found.iter().any(|existing| existing.is_subset(&candidate))
        {
            found.push(candidate);
        }
    }
    found.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    found
}

fn heuristic_keys(attributes: &AttrSet, fds: &[Fd]) -> Vec<AttrSet> {
    let mut core: AttrSet = attributes.clone();
    for fd in fds {
        for attr in &fd.rhs {
            core.remove(attr);
        }
    }
    let base = closure(&core, fds);
    if base.is_superset(attributes) {
        return vec![core];
    }
    let mut extra: AttrSet = attributes.difference(&base).cloned().collect();
    let mut keys = Vec::new();
    for attr in &extra {
        let mut candidate = core.clone();
        candidate.insert(attr.clone());
        if closure(&candidate, fds).is_superset(attributes) {
            keys.push(candidate);
        }
    }
    if keys.is_empty() {
        extra.extend(core.iter().cloned());
        keys.push(extra);
    }
    keys
}

/// A minimal (canonical) cover: single-attribute right-hand sides, no
/// extraneous left-hand attributes and no redundant dependencies.
pub fn canonical_cover(fds: &[Fd]) -> Vec<Fd> {
    let mut current = split_rhs(fds);
    // Remove extraneous left-hand attributes.
    let mut i = 0;
    while i < current.len() {
        let fd = current[i].clone();
        let mut lhs: Vec<String> = fd.lhs.iter().cloned().collect();
        lhs.sort();
        let mut changed = false;
        for attr in &lhs {
            let mut reduced: AttrSet = fd.lhs.clone();
            reduced.remove(attr);
            let fds_without: Vec<Fd> = current
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, f)| f.clone())
                .collect();
            let closure_of_reduced = closure(&reduced, &fds_without);
            if closure_of_reduced.is_superset(&fd.rhs) {
                current[i].lhs = reduced;
                changed = true;
                break;
            }
        }
        if !changed {
            i += 1;
        }
    }
    // Remove redundant dependencies.
    let mut j = 0;
    while j < current.len() {
        let fd = current[j].clone();
        let rest: Vec<Fd> = current
            .iter()
            .enumerate()
            .filter(|(k, _)| *k != j)
            .map(|(_, f)| f.clone())
            .collect();
        if closure(&fd.lhs, &rest).is_superset(&fd.rhs) {
            current.remove(j);
        } else {
            j += 1;
        }
    }
    // Merge dependencies with the same left-hand side.
    let mut merged: BTreeMap<Vec<String>, AttrSet> = BTreeMap::new();
    for fd in current {
        let key: Vec<String> = fd.lhs.iter().cloned().collect();
        merged.entry(key).or_default().extend(fd.rhs);
    }
    merged
        .into_iter()
        .map(|(lhs, rhs)| Fd::from_sets(lhs.into_iter().collect(), rhs))
        .collect()
}

/// Alias for [`canonical_cover`].
pub fn minimal_cover(fds: &[Fd]) -> Vec<Fd> {
    canonical_cover(fds)
}

/// Determine the strongest normal form satisfied by a schema.
pub fn normal_form(attributes: &AttrSet, fds: &[Fd]) -> NormalForm {
    let keys = candidate_keys(attributes, fds);
    let primes: AttrSet = keys.iter().flat_map(|k| k.iter().cloned()).collect();
    let cover = canonical_cover(fds);

    let bcnf = cover.iter().all(|fd| {
        fd.is_trivial() || is_superkey(&fd.lhs, attributes, fds) || fd.rhs.is_subset(&fd.lhs)
    });
    if bcnf {
        return NormalForm::Bcnf;
    }

    let third = cover.iter().all(|fd| {
        fd.is_trivial() || is_superkey(&fd.lhs, attributes, fds) || fd.rhs.is_subset(&primes)
    });
    if third {
        return NormalForm::Third;
    }

    let mut second = true;
    for key in &keys {
        for prime in key {
            let mut partial = key.clone();
            partial.remove(prime);
            if partial.is_empty() {
                continue;
            }
            let implied = closure(&partial, fds);
            if implied
                .iter()
                .any(|a| !primes.contains(a) && attributes.contains(a))
            {
                second = false;
                break;
            }
        }
        if !second {
            break;
        }
    }
    if second {
        NormalForm::Second
    } else {
        NormalForm::First
    }
}

/// Lossless-join test using the tableau (chase) method.
pub fn is_lossless_join(decomposition: &[Schema], attributes: &AttrSet, fds: &[Fd]) -> bool {
    if decomposition.is_empty() {
        return false;
    }
    let attrs: Vec<String> = attributes.iter().cloned().collect();
    // Each cell is either a distinguished variable (the attribute itself) or
    // a non-distinguished variable tagged with the row and column.
    let mut cells: Vec<Vec<String>> = Vec::with_capacity(decomposition.len());
    for (i, schema) in decomposition.iter().enumerate() {
        let mut row = Vec::with_capacity(attrs.len());
        for (j, attr) in attrs.iter().enumerate() {
            if schema.attributes.contains(attr) {
                row.push(format!("#{j}"));
            } else {
                row.push(format!("b{i}_{j}"));
            }
        }
        cells.push(row);
    }

    loop {
        let mut changed = false;
        for fd in split_rhs(fds) {
            let lhs_cols: Vec<usize> = fd
                .lhs
                .iter()
                .filter_map(|a| attrs.iter().position(|x| x == a))
                .collect();
            let rhs_cols: Vec<usize> = fd
                .rhs
                .iter()
                .filter_map(|a| attrs.iter().position(|x| x == a))
                .collect();
            if lhs_cols.is_empty() || rhs_cols.is_empty() {
                continue;
            }
            // Group rows by their values on the left-hand columns.
            let mut groups: BTreeMap<Vec<String>, Vec<usize>> = BTreeMap::new();
            for (i, row) in cells.iter().enumerate() {
                let key: Vec<String> = lhs_cols.iter().map(|c| row[*c].clone()).collect();
                groups.entry(key).or_default().push(i);
            }
            for (_key, rows) in groups {
                if rows.len() < 2 {
                    continue;
                }
                for col in &rhs_cols {
                    let values: Vec<String> =
                        rows.iter().map(|r| cells[*r][*col].clone()).collect();
                    let target = preferred_value(&values);
                    for row in &rows {
                        if cells[*row][*col] != target {
                            let old = cells[*row][*col].clone();
                            replace_cell(&mut cells, &old, &target);
                            changed = true;
                        }
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }

    cells
        .iter()
        .any(|row| (0..attrs.len()).all(|j| row[j] == format!("#{j}")))
}

fn preferred_value(values: &[String]) -> String {
    values
        .iter()
        .find(|v| v.starts_with('#'))
        .cloned()
        .unwrap_or_else(|| values[0].clone())
}

fn replace_cell(cells: &mut [Vec<String>], old: &str, new: &str) {
    for row in cells.iter_mut() {
        for cell in row.iter_mut() {
            if cell == old {
                *cell = new.to_string();
            }
        }
    }
}

/// True when every FD can be enforced inside one of the decomposed schemas.
pub fn preserves_dependencies(decomposition: &[Schema], fds: &[Fd]) -> bool {
    let mut projected: Vec<Fd> = Vec::new();
    for schema in decomposition {
        for fd in fds {
            let lhs: AttrSet = fd.lhs.intersection(&schema.attributes).cloned().collect();
            if lhs.is_empty() {
                continue;
            }
            let implied = closure(&lhs, fds);
            let rhs: AttrSet = implied
                .intersection(&schema.attributes)
                .filter(|a| !lhs.contains(*a))
                .cloned()
                .collect();
            if !rhs.is_empty() {
                projected.push(Fd::from_sets(lhs, rhs));
            }
        }
    }
    fds.iter()
        .all(|fd| closure(&fd.lhs, &projected).is_superset(&fd.rhs))
}

/// 3NF synthesis: dependency-preserving, lossless decomposition.
pub fn decompose_3nf(name: &str, attributes: &AttrSet, fds: &[Fd]) -> Vec<Schema> {
    let cover = canonical_cover(fds);
    let mut schemas: Vec<Schema> = Vec::new();

    for fd in &cover {
        let attrs: AttrSet = fd.lhs.union(&fd.rhs).cloned().collect();
        if attrs.is_empty() {
            continue;
        }
        if let Some(existing) = schemas
            .iter_mut()
            .find(|s| s.attributes == attrs || attrs.is_subset(&s.attributes))
        {
            existing.attributes.extend(attrs);
        } else if !schemas.iter().any(|s| s.attributes.is_superset(&attrs)) {
            schemas.push(Schema::from_set(name.to_string(), attrs));
        }
    }

    let keys = candidate_keys(attributes, fds);
    if !schemas
        .iter()
        .any(|s| keys.iter().any(|key| key.is_subset(&s.attributes)))
    {
        if let Some(key) = keys.first() {
            schemas.push(Schema::from_set(name.to_string(), key.clone()));
        }
    }

    // A schema not covered by any other schema is needed; drop the rest.
    let mut kept: Vec<Schema> = Vec::new();
    for (i, schema) in schemas.iter().enumerate() {
        let redundant = schemas.iter().enumerate().any(|(j, other)| {
            j != i
                && other.attributes.is_superset(&schema.attributes)
                && (other.attributes.len() > schema.attributes.len() || j < i)
        });
        if !redundant {
            kept.push(schema.clone());
        }
    }
    if kept.is_empty() {
        kept.push(Schema::from_set(name.to_string(), attributes.clone()));
    }
    let covered: AttrSet = kept
        .iter()
        .flat_map(|s| s.attributes.iter().cloned())
        .collect();
    let leftover: AttrSet = attributes.difference(&covered).cloned().collect();
    if !leftover.is_empty() {
        if let Some(first) = kept.first_mut() {
            first.attributes.extend(leftover);
        }
    }
    kept.sort_by(|a, b| a.attributes.cmp(&b.attributes));
    for (i, schema) in kept.iter_mut().enumerate() {
        schema.name = format!("{name}_{}", i + 1);
    }
    kept
}

/// BCNF decomposition by repeatedly splitting on a violating dependency.
pub fn decompose_bcnf(name: &str, attributes: &AttrSet, fds: &[Fd]) -> Vec<Schema> {
    let cover = canonical_cover(fds);
    let mut result: Vec<Schema> = Vec::new();
    let mut queue: Vec<Schema> = vec![Schema::from_set(name.to_string(), attributes.clone())];

    while let Some(schema) = queue.pop() {
        if schema.attributes.is_empty() {
            continue;
        }
        let local: Vec<Fd> = cover
            .iter()
            .filter(|fd| schema.contains(fd))
            .cloned()
            .collect();
        let violation = local.iter().find(|fd| {
            !fd.rhs.is_subset(&fd.lhs) && !is_superkey(&fd.lhs, &schema.attributes, &local)
        });
        let Some(fd) = violation.cloned() else {
            result.push(schema);
            continue;
        };
        let left: AttrSet = fd.lhs.union(&fd.rhs).cloned().collect();
        let mut right = schema.attributes.clone();
        for attr in &fd.rhs {
            right.remove(attr);
        }
        if left.is_empty() || right.is_empty() || left.is_superset(&schema.attributes) {
            result.push(schema);
            continue;
        }
        let base = schema.name.clone();
        queue.push(Schema::from_set(format!("{base}_a"), left));
        queue.push(Schema::from_set(format!("{base}_b"), right));
    }

    result.sort_by(|a, b| a.attributes.cmp(&b.attributes));
    for (i, schema) in result.iter_mut().enumerate() {
        schema.name = format!("{name}_{}", i + 1);
    }
    result
}

/// Reject an FD that mentions attributes outside the schema.
pub fn validate_fds(attributes: &AttrSet, fds: &[Fd]) -> Result<()> {
    for fd in fds {
        for attr in fd.lhs.iter().chain(fd.rhs.iter()) {
            if !attributes.contains(attr) {
                return Err(SenkuError::Sql(format!(
                    "functional dependency {fd} mentions unknown attribute '{attr}'"
                )));
            }
        }
        if fd.lhs.is_empty() {
            return Err(SenkuError::Sql(
                "functional dependency needs a non-empty left-hand side".into(),
            ));
        }
    }
    Ok(())
}
