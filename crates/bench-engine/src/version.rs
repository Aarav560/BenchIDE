//! Versions as Arduino packages write them: semantic versions, but also `1.2` and `3.6.1-arduino7`.

use std::cmp::Ordering;

/// Compares two versions. What cannot be read as numbers counts as less than what can.
pub fn compare(a: &str, b: &str) -> Ordering {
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
    a_numbers
        .cmp(&b_numbers)
        .then_with(|| match (a_pre, b_pre) {
            (None, None) => Ordering::Equal,
            // 1.0.0-beta comes before 1.0.0.
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => before(&a, &b),
        })
        .then_with(|| a.cmp(b))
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
}
