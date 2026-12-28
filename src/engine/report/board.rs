//! What the engine knows of stories, columns and pull requests without asking anybody.

use std::collections::HashMap;

use crate::domain::report::{StoryLine, To};
use crate::domain::{PrId, StatusId, StoryKey, StoryService};
use crate::engine::state::State;
use crate::engine::text::one_line;

#[derive(Default)]
pub struct Board {
    /// The site in Jira, if anybody knows it. Entries of the log are from there or not.
    pub site: Option<String>,
    pub service: StoryService,
    pub stories: Vec<StoryLine>,
    /// The columns, and then the statuses, by the names that the log has for them. Each
    /// comes with the names of its statuses, or none if not all of them are known.
    pub places: Vec<(String, Vec<String>)>,
    /// The title and the story of each pull request.
    pub prs: HashMap<PrId, (String, Option<StoryKey>)>,
}

impl Board {
    pub fn of(state: &State) -> Self {
        let site = state.whose.account.as_ref().map(|x| x.site.clone());
        let board = &state.board;
        let line = |key: &StoryKey, title: &str| StoryLine {
            key: key.clone(),
            title: Some(title.into()),
            link: site.as_ref().and_then(|site| key.page_on(site)),
        };
        let stories = board.stories.iter();
        let names: HashMap<&StatusId, &str> = stories
            .clone()
            .map(|story| (&story.status.id, story.status.name.as_str()))
            .collect();
        let columns = board.columns.iter().map(|column| {
            let statuses = column.statuses.iter();
            let statuses = statuses.map(|id| names.get(id).map(|name| (*name).into()));
            let statuses: Option<Vec<String>> = statuses.collect();
            (one_line(&column.name), statuses.unwrap_or_default())
        });
        let statuses = names
            .values()
            .map(|name| (one_line(name), vec![(*name).into()]));
        let prs = state.github.data.prs.iter();
        Self {
            stories: stories
                .map(|story| line(&story.key, &story.title))
                .collect(),
            places: columns.chain(statuses).collect(),
            prs: prs
                .map(|pr| (pr.id.clone(), (pr.title.clone(), pr.story.clone())))
                .collect(),
            site,
            service: state.service(),
        }
    }

    /// `None` if this is no column and no status, such as a sprint, or a column that has
    /// another name by now.
    pub fn place(&self, name: &str) -> Option<To> {
        let mut places = self.places.iter();
        let (name, statuses) = places.find(|(known, _)| known == name)?;
        Some(To::Column {
            name: name.clone(),
            statuses: statuses.clone(),
        })
    }
}
