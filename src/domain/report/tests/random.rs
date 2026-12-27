//! The best pairs, compared with trying all of them.

use fastrand::Rng;

use super::super::pairs::partners;

/// How many pairs there can be at most, and how far their ends are apart then.
fn best(ways: &[Vec<Option<i64>>], taken: &mut Vec<usize>) -> (usize, i64) {
    let Some((first, rest)) = ways.split_first() else {
        return (0, 0);
    };
    let mut found = best(rest, taken);
    for (place, way) in first.iter().enumerate() {
        let Some(way) = way.filter(|_| !taken.contains(&place)) else {
            continue;
        };
        taken.push(place);
        let (count, sum) = best(rest, taken);
        taken.pop();
        let (count, sum) = (count + 1, sum + way);
        if count > found.0 || (count == found.0 && sum < found.1) {
            found = (count, sum);
        }
    }
    found
}

#[test]
fn as_many_pairs_as_possible_with_the_shortest_way() {
    let mut random = Rng::with_seed(11);
    for _ in 0..3000 {
        let (ours, theirs) = (random.usize(0..6), random.usize(0..6));
        let mut way = || (random.u8(0..5) > 1).then(|| random.i64(0..9));
        let mut row = || (0..theirs).map(|_| way()).collect::<Vec<_>>();
        let ways: Vec<_> = (0..ours).map(|_| row()).collect();

        let partners = partners(ours, theirs, |one, other| ways[one][other]);

        let mut seen = Vec::new();
        let mut sum = 0;
        for (one, other) in partners.iter().enumerate() {
            if let Some(other) = *other {
                assert!(!seen.contains(&other), "{other} twice in {ways:?}");
                seen.push(other);
                sum += ways[one][other].expect("a pair that can be one");
            }
        }
        assert_eq!((seen.len(), sum), best(&ways, &mut Vec::new()), "{ways:?}");
    }
}

/// Nobody does so much within two minutes, but nothing may take forever.
#[test]
fn hundreds_at_the_same_time_take_a_moment() {
    let partners = partners(300, 300, |one, other| {
        let way = one.abs_diff(other);
        (way < 5).then(|| i64::try_from(way).expect("a small number"))
    });

    assert!((0..300).all(|place| partners[place] == Some(place)));
}
