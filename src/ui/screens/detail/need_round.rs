use crate::domain::ItemRef;

/// The page of an entry that needs the user, opened on the way through all of them.
pub struct NeedRound {
    /// The page can be about something else, such as the story of a pull request.
    pub item: ItemRef,
    /// The entries that the user has been at in this round, this one included.
    pub seen: Vec<ItemRef>,
}
