//! Finds out which entries of two sources belong together.

/// For each of ours, the place of the one of theirs that belongs to it. `way` tells how far
/// the two are apart, or `None` if they can't belong together.
///
/// There are as many pairs as possible, and among all ways to do that, it is one in which
/// they are closest together. Taking the nearest one first would leave others alone, and
/// taking the first one that fits would mix them up.
pub fn partners(
    ours: usize,
    theirs: usize,
    way: impl Fn(usize, usize) -> Option<i64>,
) -> Vec<Option<usize>> {
    let ways = (0..ours).flat_map(|one| (0..theirs).map(move |other| (one, other)));
    let ways = ways.filter_map(|(one, other)| Some((one, other, way(one, other)?)));
    let mut pairs = Pairs {
        ways: ways.collect(),
        of_ours: vec![None; ours],
        of_theirs: vec![None; theirs],
    };
    while pairs.add_one() {}
    pairs.of_ours
}

struct Pairs {
    /// Every pair that is possible, with how far it is apart.
    ways: Vec<(usize, usize, i64)>,
    of_ours: Vec<Option<usize>>,
    of_theirs: Vec<Option<usize>>,
}

impl Pairs {
    /// Adds a pair where that costs the least. Others can get new partners for it: this is
    /// the shortest augmenting path, found as by Bellman and Ford.
    fn add_one(&mut self) -> bool {
        let is_alone = |partner: &Option<usize>| partner.is_none().then_some(0);
        // What it costs that this one needs a partner, or gets one.
        let mut ours: Vec<Option<i64>> = self.of_ours.iter().map(is_alone).collect();
        let mut theirs: Vec<Option<(i64, usize)>> = vec![None; self.of_theirs.len()];
        let mut has_changed = true;
        while has_changed {
            has_changed = false;
            for &(one, other, way) in &self.ways {
                if self.of_ours[one] == Some(other) {
                    // If somebody else gets it, this pair is no more.
                    let Some((cost, _)) = theirs[other] else {
                        continue;
                    };
                    if ours[one].is_none_or(|known| cost - way < known) {
                        ours[one] = Some(cost - way);
                        has_changed = true;
                    }
                } else if let Some(cost) = ours[one]
                    && theirs[other].is_none_or(|(known, _)| cost + way < known)
                {
                    theirs[other] = Some((cost + way, one));
                    has_changed = true;
                }
            }
        }
        let ends = theirs.iter().zip(&self.of_theirs).enumerate();
        let ends = ends.filter(|(_, (_, partner))| partner.is_none());
        let ends = ends.filter_map(|(place, (cost, _))| Some((cost.as_ref()?.0, place)));
        let Some((_, end)) = ends.min() else {
            return false;
        };
        let mut next = Some(end);
        while let Some(other) = next {
            let Some((_, one)) = theirs[other] else {
                break;
            };
            next = self.of_ours[one].replace(other);
            self.of_theirs[other] = Some(one);
        }
        true
    }
}
