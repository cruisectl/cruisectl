use super::*;

#[test]
fn a_period_goes_from_midnight_to_midnight_where_the_user_is() {
    let period = period();

    assert_eq!(period.starts(), at("2026-12-06T23:00:00Z"));
    assert_eq!(period.ends(), at("2026-12-09T23:00:00Z"));
    assert!(period.contains(period.starts()));
    assert!(!period.contains(period.ends()));
}

#[test]
fn a_period_that_makes_no_sense_is_refused() {
    let of = |first: &str, last: &str| Period::of_days(date(first), date(last), &zone());

    let backwards = of("2026-12-09", "2026-12-08");
    assert_eq!(backwards, Err(PeriodProblem::Backwards));
    let now = at("2026-12-09T12:00:00Z");
    let empty = Period::around(now, now, &zone());
    assert_eq!(empty, Err(PeriodProblem::Backwards));
    let too_far = Period::of_days(Date::MAX, Date::MAX, &zone());
    assert_eq!(too_far, Err(PeriodProblem::TooFar));
}

#[test]
fn a_quarter_of_a_year_fits_also_if_the_clocks_go_back() {
    let of = |first: &str, last: &str| Period::of_days(date(first), date(last), &zone());

    let quarter = of("2026-10-01", "2026-12-31").expect("a quarter");
    assert_eq!(quarter.days(&zone()).len(), 92);
    let too_long = of("2026-10-01", "2027-01-01");
    assert_eq!(too_long, Err(PeriodProblem::TooLong));
}

#[test]
fn a_period_that_makes_no_sense_is_not_read_either() {
    let json = serde_json::to_string(&period()).expect("write");
    let again: Period = serde_json::from_str(&json).expect("read");
    assert_eq!(again, period());

    let endless = json.replace("2026-12-09", "9000-12-09");
    let error = serde_json::from_str::<Period>(&endless).expect_err("too long");
    assert!(error.to_string().contains("92 days"), "{error}");
}

#[test]
fn a_sprint_that_starts_at_noon_has_the_whole_day() {
    let starts = at("2026-12-07T11:00:00Z");
    let ends = at("2026-12-09T15:00:00Z");

    assert_eq!(Period::around(starts, ends, &zone()), Ok(period()));
}

#[test]
fn a_period_that_ends_at_midnight_has_no_day_more() {
    let period = period();

    let same = Period::around(period.starts(), period.ends(), &zone());
    assert_eq!(same, Ok(period));
}

#[test]
fn sources_read_a_little_more_than_the_period() {
    let to_read = period().to_read();

    assert_eq!(to_read.start, at("2026-12-06T22:58:00Z"));
    assert_eq!(to_read.end, at("2026-12-09T23:02:00Z"));
}

#[test]
fn of_a_long_time_the_last_days_can_be_taken() {
    let of = |starts: &str, ends: &str| Period::end_of(at(starts), at(ends), &zone());

    let (period, is_cut) = of("2026-01-05T11:00:00Z", "2026-12-31T11:00:00Z").expect("a period");
    let days = period.days(&zone());
    assert_eq!((days.len(), days.last()), (92, Some(&date("2026-12-31"))));
    assert!(is_cut);

    let quarter = of("2026-10-01T11:00:00Z", "2026-12-31T11:00:00Z").expect("a period");
    assert_eq!((quarter.0.days(&zone()).len(), quarter.1), (92, false));
    let backwards = of("2026-12-09T12:00:00Z", "2026-12-08T12:00:00Z");
    assert_eq!(backwards, Err(PeriodProblem::Backwards));
}
