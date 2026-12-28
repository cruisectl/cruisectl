//! The hours in which the user wants to hear nothing.

use jiff::civil::Time;

/// The same every day. The end belongs to the day after if it is the earlier one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quiet {
    from: Time,
    to: Time,
}

impl Quiet {
    /// Reads `22:00-07:00`. `None` also if there is no time between them.
    pub fn parse(text: &str) -> Option<Self> {
        let (from, to) = text.split_once('-')?;
        let (from, to) = (time(from)?, time(to)?);
        (from != to).then_some(Self { from, to })
    }

    pub fn contains(&self, time: Time) -> bool {
        if self.from < self.to {
            self.from <= time && time < self.to
        } else {
            self.from <= time || time < self.to
        }
    }
}

/// A day can also end at `24:00`.
fn time(text: &str) -> Option<Time> {
    let (hour, minute) = text.trim().split_once(':')?;
    let is_number = |x: &str, digits: &[usize]| {
        digits.contains(&x.len()) && x.bytes().all(|byte| byte.is_ascii_digit())
    };
    if !is_number(hour, &[1, 2]) || !is_number(minute, &[2]) {
        return None;
    }
    match (hour.parse().ok()?, minute.parse().ok()?) {
        (24, 0) => Some(Time::midnight()),
        (hour, minute) => Time::new(hour, minute, 0, 0).ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet(text: &str) -> Quiet {
        Quiet::parse(text).expect("a span")
    }

    fn at(hour: i8, minute: i8) -> Time {
        Time::constant(hour, minute, 59, 0)
    }

    #[test]
    fn the_night_goes_over_midnight() {
        let night = quiet("22:00-07:30");
        for (hour, minute) in [(22, 0), (23, 59), (0, 0), (7, 29)] {
            assert!(night.contains(at(hour, minute)), "{hour}:{minute}");
        }
        for (hour, minute) in [(21, 59), (7, 30), (12, 0)] {
            assert!(!night.contains(at(hour, minute)), "{hour}:{minute}");
        }
    }

    #[test]
    fn a_break_is_on_one_day() {
        let lunch = quiet("12:00-13:00");
        assert!(lunch.contains(at(12, 0)) && lunch.contains(at(12, 59)));
        for hour in [0, 11, 13, 23] {
            assert!(!lunch.contains(at(hour, 0)), "{hour}");
        }
    }

    #[test]
    fn a_time_can_be_written_in_the_usual_ways() {
        assert_eq!(quiet("22:00 - 7:00"), quiet("22:00-07:00"));
        assert_eq!(quiet("20:15-24:00"), quiet("20:15-00:00"));
        assert!(quiet("20:15-24:00").contains(at(23, 59)));
    }

    #[test]
    fn what_is_no_span_is_none() {
        for wrong in [
            "",
            "22:00",
            "22-7",
            "22:00-25:00",
            "22:00-24:01",
            "22:60-07:00",
            "22:0-07:00",
            "+2:00-07:00",
            "22:00-07:00-08:00",
            "10pm-7am",
            "22:00-22:00",
            "00:00-24:00",
        ] {
            assert_eq!(Quiet::parse(wrong), None, "{wrong}");
        }
    }
}
