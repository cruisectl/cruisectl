use super::*;

/// The user turns off a kind, and the guide says what belongs to it.
#[test]
fn each_reason_is_of_the_kind_that_the_guide_says() {
    for (why, text, kind) in [
        (Reason::Asks, "claude asks you", Kind::NeedsMe),
        (Reason::Turn, "claude is done with its turn", Kind::NeedsMe),
        (
            Reason::Limit,
            "claude stopped at its usage limit",
            Kind::NeedsMe,
        ),
        (
            Reason::LimitOver,
            "claude waits for you after its usage limit",
            Kind::NeedsMe,
        ),
        (Reason::Stalled, "claude has stalled", Kind::NeedsMe),
        (Reason::Finished, "claude has finished", Kind::Finished),
        (Reason::Failed, "claude failed", Kind::Failed),
        (Reason::YourReview, "your review is wanted", Kind::Review),
        (Reason::Changes, "a colleague wants changes", Kind::Review),
        (
            Reason::Approved,
            "your pull request was approved",
            Kind::Review,
        ),
        (Reason::Comment, "a colleague commented", Kind::Comment),
        (Reason::Pipeline, "a pipeline failed", Kind::Pipeline),
    ] {
        let call = Call {
            from: Caller::DefaultBranch("shop/pay".into()),
            about: "PAY-1".into(),
            agent: Some("claude".into()),
            why,
            since: Timestamp::UNIX_EPOCH,
        };
        assert_eq!(call.to_string(), format!("PAY-1: {text}"));
        assert_eq!(why.kind(), kind, "{text}");
    }
}
