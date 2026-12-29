//! A `cfg` predicate, parsed far enough to substitute feature atoms and drop what becomes constant.

use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Predicate {
    True,
    False,
    /// A leaf kept verbatim, such as `unix` or `feature = "x"`.
    Atom(String),
    Not(Box<Predicate>),
    All(Vec<Predicate>),
    Any(Vec<Predicate>),
}

impl Predicate {
    /// Parse the predicate at the start of `input`, returning it with the unread remainder.
    pub(super) fn parse(input: &str) -> Option<(Self, &str)> {
        let input = input.trim_start();
        let name_end = input
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(input.len());
        let (name, rest) = input.split_at(name_end);
        if name.is_empty() {
            return None;
        }
        let rest = rest.trim_start();
        if let Some(value) = rest.strip_prefix('=') {
            let value = value.trim_start().strip_prefix('"')?;
            let end = value.find('"')?;
            let atom = format!("{name} = \"{}\"", &value[..end]);
            return Some((Self::Atom(atom), &value[end + 1..]));
        }
        let Some(mut rest) = rest.strip_prefix('(') else {
            let leaf = match name {
                "true" => Self::True,
                "false" => Self::False,
                _ => Self::Atom(name.to_string()),
            };
            return Some((leaf, rest));
        };
        let mut operands = Vec::new();
        loop {
            rest = rest.trim_start();
            if let Some(after) = rest.strip_prefix(')') {
                rest = after;
                break;
            }
            let (operand, after) = Self::parse(rest)?;
            operands.push(operand);
            rest = after.trim_start();
            rest = rest.strip_prefix(',').unwrap_or(rest);
        }
        let node = match name {
            "all" => Self::All(operands),
            "any" => Self::Any(operands),
            "not" if operands.len() == 1 => Self::Not(Box::new(operands.remove(0))),
            _ => return None,
        };
        Some((node, rest))
    }

    /// The predicate with every atom named in `replacements` replaced and constants folded away, or
    /// `None` when it names none of them.
    pub(super) fn substitute(&self, replacements: &BTreeMap<String, Self>) -> Option<Self> {
        match self {
            Self::True | Self::False => None,
            Self::Atom(atom) => {
                let feature = atom.strip_prefix("feature = \"")?.strip_suffix('"')?;
                replacements.get(feature).cloned()
            }
            Self::Not(operand) => Some(match operand.substitute(replacements)? {
                Self::True => Self::False,
                Self::False => Self::True,
                other => Self::Not(Box::new(other)),
            }),
            Self::All(operands) => fold(operands, replacements, &Self::True, &Self::False).map(Self::wrap_all),
            Self::Any(operands) => fold(operands, replacements, &Self::False, &Self::True).map(Self::wrap_any),
        }
    }

    fn wrap_all(operands: Result<Vec<Self>, Self>) -> Self {
        match operands {
            Err(constant) => constant,
            Ok(mut operands) if operands.len() == 1 => operands.remove(0),
            Ok(operands) if operands.is_empty() => Self::True,
            Ok(operands) => Self::All(operands),
        }
    }

    fn wrap_any(operands: Result<Vec<Self>, Self>) -> Self {
        match operands {
            Err(constant) => constant,
            Ok(mut operands) if operands.len() == 1 => operands.remove(0),
            Ok(operands) if operands.is_empty() => Self::False,
            Ok(operands) => Self::Any(operands),
        }
    }

    pub(super) fn render(&self) -> String {
        let list = |operands: &[Self]| operands.iter().map(Self::render).collect::<Vec<_>>().join(", ");
        match self {
            Self::True => "true".to_string(),
            Self::False => "false".to_string(),
            Self::Atom(atom) => atom.clone(),
            Self::Not(operand) => format!("not({})", operand.render()),
            Self::All(operands) => format!("all({})", list(operands)),
            Self::Any(operands) => format!("any({})", list(operands)),
        }
    }
}

/// Substitute into the operands of `all` or `any`, dropping `neutral` ones. `Err` carries the
/// `decisive` constant that settles the whole node; `None` means nothing was replaced.
fn fold(
    operands: &[Predicate],
    replacements: &BTreeMap<String, Predicate>,
    neutral: &Predicate,
    decisive: &Predicate,
) -> Option<Result<Vec<Predicate>, Predicate>> {
    let substituted: Vec<Option<Predicate>> = operands.iter().map(|o| o.substitute(replacements)).collect();
    if substituted.iter().all(Option::is_none) {
        return None;
    }
    let mut kept = Vec::new();
    for (operand, replacement) in operands.iter().zip(substituted) {
        let operand = replacement.unwrap_or_else(|| operand.clone());
        if operand == *decisive {
            return Some(Err(operand));
        }
        if operand != *neutral {
            kept.push(operand);
        }
    }
    Some(Ok(kept))
}
