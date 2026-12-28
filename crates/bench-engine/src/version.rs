//! Versions as Arduino packages write them: semantic versions, but also `1.2` and `3.6.1-arduino7`.

use std::cmp::Ordering;

/// Compares two versions. What cannot be read as numbers counts as less than what can.
pub fn compare(a: &str, b: &str) -> Ordering {
    // Two spellings of one version, such as 1.2 and 1.2.0, still need an order.
    order(a, b).then_with(|| a.cmp(b))
}

/// Whether a version meets a condition such as `>=1.0.0 && <2.0.0`. An empty condition is always met.
/// `None` when the condition cannot be read.
pub(crate) fn meets(version: &str, condition: &str) -> Option<bool> {
    let text: String = condition.chars().filter(|c| !c.is_whitespace()).collect();
    if text.is_empty() {
        return Some(true);
    }
    let (met, rest) = either(version, &text)?;
    rest.is_empty().then_some(met)
}

fn either<'a>(version: &str, text: &'a str) -> Option<(bool, &'a str)> {
    let (mut met, mut rest) = both(version, text)?;
    while let Some(next) = rest.strip_prefix("||") {
        let (other, after) = both(version, next)?;
        (met, rest) = (met | other, after);
    }
    Some((met, rest))
}

fn both<'a>(version: &str, text: &'a str) -> Option<(bool, &'a str)> {
    let (mut met, mut rest) = single(version, text)?;
    while let Some(next) = rest.strip_prefix("&&") {
        let (other, after) = single(version, next)?;
        (met, rest) = (met & other, after);
    }
    Some((met, rest))
}

fn single<'a>(version: &str, text: &'a str) -> Option<(bool, &'a str)> {
    if let Some(rest) = text.strip_prefix('!') {
        let (met, rest) = single(version, rest)?;
        return Some((!met, rest));
    }
    if let Some(rest) = text.strip_prefix('(') {
        let (met, rest) = either(version, rest)?;
        return Some((met, rest.strip_prefix(')')?));
    }
    let (sign, rest) = [">=", "<=", ">", "<", "=", "^"]
        .iter()
        .find_map(|s| Some((*s, text.strip_prefix(s)?)))
        .unwrap_or(("=", text));
    let end = rest.find(['&', '|', ')']).unwrap_or(rest.len());
    let (wanted, rest) = rest.split_at(end);
    if !wanted.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let order = order(version, wanted);
    let met = match sign {
        ">=" => order.is_ge(),
        "<=" => order.is_le(),
        ">" => order.is_gt(),
        "<" => order.is_lt(),
        // The first number that is not zero must stay the same.
        "^" => {
            let numbers = |v: &str| -> Vec<u64> {
                let v = v.split(['-', '+']).next().unwrap_or_default();
                v.split('.')
                    .map(|n| n.parse().unwrap_or(0))
                    .chain([0, 0, 0])
                    .take(3)
                    .collect()
            };
            let (have, want) = (numbers(version), numbers(wanted));
            let fixed = want.iter().position(|n| *n != 0).unwrap_or(2) + 1;
            order.is_ge() && have[..fixed] == want[..fixed]
        }
        _ => order.is_eq(),
    };
    Some((met, rest))
}

fn order(a: &str, b: &str) -> Ordering {
    let parts = |v: &str| {
        let v = v.split('+').next().unwrap_or_default();
        let (numbers, pre) = v.split_once('-').map_or((v, None), |(n, p)| (n, Some(p.to_string())));
        let mut numbers: Vec<Option<u64>> = numbers.split('.').map(|n| n.parse().ok()).collect();
        while numbers.len() < 3 {
            numbers.push(Some(0));
        }
        (numbers, pre)
    };
    let ((a_numbers, a_pre), (b_numbers, b_pre)) = (parts(a), parts(b));
    a_numbers.cmp(&b_numbers).then_with(|| match (a_pre, b_pre) {
        (None, None) => Ordering::Equal,
        // 1.0.0-beta comes before 1.0.0.
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => before(&a, &b),
    })
}

fn before(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.split('.'), b.split('.'));
    loop {
        let (x, y) = match (a.next(), b.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => (x, y),
        };
        let order = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(x), Ok(y)) => x.cmp(&y),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            _ => x.cmp(y),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_ordered() {
        let sorted = [
            "r5",
            "0.9",
            "1.0.0-beta.2",
            "1.0.0-beta.10",
            "1.0.0-rc",
            "1.0.0",
            "1.2",
            "1.10.0",
            "4.0.0",
        ];
        for pair in sorted.windows(2) {
            assert_eq!(compare(pair[0], pair[1]), Ordering::Less, "{pair:?}");
        }
    }

    #[test]
    fn conditions_are_read() {
        for (version, condition, met) in [
            ("1.2.0", "", true),
            ("1.2", "=1.2.0", true),
            ("1.2.0", "1.2.0", true),
            ("1.10.0", ">= 1.9.0 && < 2.0.0", true),
            ("2.0.0", ">=1.9.0 && <2.0.0", false),
            ("2.0.0-rc1", ">=2.0.0", false),
            ("3.0.0", "<1.0.0 || (>2.0.0 && !(=3.0.0))", false),
            ("0.3.9", "^0.3.2", true),
            ("0.4.0", "^0.3.2", false),
            ("1.9.0", "^1.2.3", true),
        ] {
            assert_eq!(meets(version, condition), Some(met), "{version} {condition}");
        }
        assert_eq!(meets("1.0.0", ">=banana"), None);
        assert_eq!(meets("1.0.0", "(1.0.0"), None);
    }
}
