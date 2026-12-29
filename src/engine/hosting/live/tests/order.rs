//! Which repo the form begins with, and what it says about that.

use std::sync::Arc;

use super::before::other_account;
use super::stage::*;
use crate::domain::fixtures::key;
use crate::domain::repo_check::GuideStory;
use crate::domain::{AgentAnswer, AgentOffer, Snapshot};
use crate::protocol::ActionOutcome;

const API: &str = "shop/api";
const USUAL: &str = "The title names shop/api. Your settings have shop/billing-api first for PAY.";
const WENT_ON: &str =
    "The title names shop/api. An agent has worked on this story in shop/billing-api already.";

/// Two repos, of which the first one is for the project of the story.
fn settings(of_usual: &str, of_other: &str) -> String {
    format!(
        "
[[repos]]
path = \"~/billing\"
github = \"shop/billing-api\"
jira_projects = [\"PAY\"]
branch = \"{{key}}\"
agents = [{of_usual}]

[[repos]]
path = \"~/api\"
github = \"shop/api\"
agents = [{of_other}]
"
    )
}

async fn stage(settings: String) -> Stage {
    let stage = Stage::new().await;
    *stage.settings.lock().expect("no panic") = settings;
    stage
}

fn call_story(title: &str, snapshot: &mut Snapshot) {
    let mut stories = snapshot.stories.iter_mut();
    let story = stories.find(|story| story.key == key(STORY));
    story.expect("the story").title = title.into();
}

impl Stage {
    fn call_story(&self, title: &str) {
        let board = self.engine.updates();
        board.send_modify(|board| call_story(title, Arc::make_mut(board)));
    }

    /// The first repo of the form, and why it is that.
    async fn first(&self) -> (String, Option<String>) {
        first(&self.look().await)
    }
}

fn first(offer: &AgentOffer) -> (String, Option<String>) {
    for other in &offer.repos[1..] {
        assert_eq!(other.why_first, None);
    }
    let first = &offer.repos[0];
    (first.name.clone(), first.why_first.clone())
}

fn usual(why: Option<&str>) -> (String, Option<String>) {
    ("shop/billing-api".into(), why.map(Into::into))
}

fn api(why: &str) -> (String, Option<String>) {
    (API.into(), Some(why.into()))
}

#[tokio::test]
async fn the_story_for_the_guide_of_a_repo_begins_there_and_the_form_says_why() {
    let stage = stage(settings("\"claude\"", "\"claude\"")).await;
    assert_eq!(stage.first().await, usual(None));

    let title = GuideStory::of(API).title;
    stage.call_story(&title);
    assert_eq!(stage.first().await, api(USUAL));

    stage.call_story(&format!("[Docs] {title}"));
    assert_eq!(stage.first().await, api(USUAL));

    stage.call_story(&GuideStory::of("shop/billing-api").title);
    assert_eq!(stage.first().await, usual(None), "there is nothing to say");

    // No repo is for the project.
    let of_nobody = settings("\"claude\"", "\"claude\"").replace("PAY", "OPS");
    *stage.settings.lock().expect("no panic") = of_nobody;
    stage.call_story(&title);
    let why = "The title names shop/api. Your settings have shop/billing-api first.";
    assert_eq!(stage.first().await, api(why));
}

/// The work belongs to the repo of the settings then, and so does the choice of the model.
#[tokio::test]
async fn a_title_that_only_mentions_a_repo_does_not_choose_it() {
    let stage = stage(settings("\"claude\"", "\"claude\"")).await;
    for title in [
        "Use the new endpoint of shop/api in the checkout",
        "Move it from shop/web to shop/api",
        "shop/api",
    ] {
        stage.call_story(title);
        assert_eq!(stage.first().await, usual(None), "{title}");
    }
}

/// Everybody who can write in Jira can write such a title.
#[tokio::test]
async fn a_title_does_not_lead_from_a_model_on_this_computer_to_another_one() {
    let here = "\"opencode: ollama/small\"";
    let why = "The title names shop/api. Your settings allow only models on this computer for \
               shop/billing-api, but not for shop/api.";
    let cases = [
        (here, "\"claude\"", usual(Some(why))),
        (here, "", usual(Some(why))),
        (
            here,
            "\"opencode: ollama/small\", \"claude\"",
            usual(Some(why)),
        ),
        (here, here, api(USUAL)),
        ("\"claude\"", here, api(USUAL)),
        (
            "\"opencode: ollama/big:20b-cloud\"",
            "\"claude\"",
            api(USUAL),
        ),
    ];
    for (of_usual, of_other, expected) in cases {
        let stage = stage(settings(of_usual, of_other)).await;
        stage.call_story(&GuideStory::of(API).title);
        assert_eq!(stage.first().await, expected, "{of_usual} and {of_other}");
    }
}

/// As for `:ai`: the limit of one folder is enough.
#[tokio::test]
async fn a_limit_of_one_folder_counts_for_the_whole_repo() {
    let more = "\n[[repos]]\npath = \"~/folder\"\ngithub = \"shop/billing-api\"\n\
                agents = [\"claude\"]\n";
    let settings = settings("\"opencode: ollama/small\"", "\"claude\"") + more;
    let stage = stage(settings).await;
    stage.call_story(&GuideStory::of(API).title);
    assert_eq!(stage.first().await.0, "shop/billing-api");
}

#[tokio::test]
async fn the_other_repos_keep_their_order() {
    let more = "\n[[repos]]\npath = \"~/folder\"\ngithub = \"shop/web\"\n";
    let stage = stage(settings("\"claude\"", "\"claude\"") + more).await;
    stage.call_story(&GuideStory::of("shop/web").title);
    let offer = stage.look().await;
    let names: Vec<_> = offer.repos.iter().map(|repo| &*repo.name).collect();
    assert_eq!(names, ["shop/web", "shop/billing-api", "shop/api"]);
}

/// The title can have changed since.
#[tokio::test]
async fn a_repo_in_which_an_agent_has_worked_on_the_story_stays_first() {
    let stage = stage(settings("\"claude\"", "\"claude\"")).await;
    stage.fake.now().script = "true".into();
    let session = stage.start().await;
    stage.until_put_away(session).await;
    assert_eq!(stage.first().await, usual(None));

    stage.call_story(&GuideStory::of(API).title);
    assert_eq!(stage.first().await, usual(Some(WENT_ON)));

    let mut start = stage.seen().await;
    let offer = stage.look().await;
    let api_now = offer.repo(API).expect("it is there");
    start.repo = API.into();
    start.branch = api_now.branch.clone().expect("a branch");
    start.prepare = api_now.prepare.clone();
    let started = stage.begin_with(start).await;
    let AgentAnswer::Started(session) = started else {
        panic!("{started:?}");
    };
    stage.until_put_away(session).await;
    // Jira has the old title.
    stage.call_story(&GuideStory::of(API).title);
    assert_eq!(stage.first().await, api(USUAL), "one has worked there too");

    // The user has chosen that repo for the story before.
    let of_usual = settings("\"opencode: ollama/small\"", "\"claude\"");
    *stage.settings.lock().expect("no panic") = of_usual;
    assert_eq!(stage.first().await, api(USUAL));
}

#[tokio::test]
async fn a_repo_in_which_an_agent_works_by_itself_stays_first() {
    let mut stage = stage(settings("\"claude\"", "\"claude\"")).await;
    stage.run().await;
    let taken = stage.hand_over(STORY).await;
    assert!(matches!(taken, ActionOutcome::Done(_)), "{taken:?}");
    stage.call_story(&GuideStory::of(API).title);
    assert_eq!(stage.first().await, usual(Some(WENT_ON)));
    let had_agent = |account, repo| stage.engine.had_agent(account, &key(STORY), repo);
    let (account, other) = (stage.account(), Some(other_account()));
    assert!(had_agent(account.as_ref(), "shop/billing-api"));
    assert!(had_agent(account.as_ref(), "Shop/Billing-API"));
    assert!(
        !had_agent(other.as_ref(), "shop/billing-api"),
        "another story with the same key"
    );
    stage.stop().await;
}

/// Else an agent would write the guide of one repo in another one.
#[tokio::test]
async fn if_the_folder_of_the_repo_is_missing_the_form_says_so() {
    let missing = "\n[[repos]]\npath = \"~/away\"\ngithub = \"shop/web\"\nagents = [\"claude\"]\n";
    let settings = settings("\"claude\"", "\"claude\"") + missing;
    let stage = stage(settings).await;
    stage.call_story(&GuideStory::of("shop/web").title);
    let offer = stage.look().await;

    assert_eq!(offer.repos.len(), 3);
    let (name, why_first) = first(&offer);
    assert_eq!(name, "shop/web");
    let first = &offer.repos[0];
    let why = "The folder ~/away of shop/web is missing. Connect its disk, or correct the path in \
               your settings.";
    assert_eq!(first.why_not(), Some(why));
    assert_eq!(
        why_first.as_deref(),
        Some("The title names shop/web. Your settings have shop/billing-api first for PAY.")
    );

    *stage.settings.lock().expect("no panic") = missing.into();
    assert_eq!(stage.look().await.repos[0].why_not(), Some(why));
}

/// Only the user chooses another one.
#[tokio::test]
async fn the_form_does_not_pass_over_the_usual_repo_if_its_folder_is_missing() {
    let why = "The folder ~/away of shop/billing-api is missing. Connect its disk, or correct the \
               path in your settings.";
    let of_pay =
        settings("\"opencode: ollama/small\"", "\"claude\"").replace("~/billing", "~/away");
    // Without a repo for the project, the first one is the usual one.
    for settings in [of_pay.clone(), of_pay.replace("PAY", "OPS")] {
        let stage = stage(settings).await;
        let offer = stage.look().await;
        assert_eq!(first(&offer), usual(None));
        assert_eq!(offer.repos[0].why_not(), Some(why));
        assert_eq!(offer.repos[1].name, API);
        assert_eq!(offer.repos[1].why_not(), None, "the user can choose it");
    }

    let stage = stage(of_pay).await;
    stage.call_story(&GuideStory::of(API).title);
    let limit = "The title names shop/api. Your settings allow only models on this computer for \
                 shop/billing-api, but not for shop/api.";
    let offer = stage.look().await;
    assert_eq!(first(&offer), usual(Some(limit)));
    assert_eq!(offer.repos[0].why_not(), Some(why));
}

const UNNAMED: &str = "The folder ~/away is missing, so nobody can tell which repo it has. Connect \
                       its disk, or correct the path in your settings.";

/// Only the folder could say which repo it has.
#[tokio::test]
async fn a_missing_folder_without_a_name_keeps_its_place_too() {
    let here = "\"opencode: ollama/small\"";
    let of_pay = settings(here, "\"claude\"").replace("~/billing", "~/away");
    let of_pay = of_pay.replace("github = \"shop/billing-api\"\n", "");
    let away = |why: Option<&str>| ("~/away".to_owned(), why.map(Into::into));
    for settings in [of_pay.clone(), of_pay.replace("PAY", "OPS")] {
        let stage = stage(settings).await;
        let offer = stage.look().await;
        assert_eq!(first(&offer), away(None));
        assert_eq!(offer.repos[0].why_not(), Some(UNNAMED));
        assert_eq!(offer.repos[1].name, API);
        assert_eq!(offer.repos[1].why_not(), None, "the user can choose it");
    }

    let stage = stage(of_pay.clone()).await;
    stage.call_story(&GuideStory::of(API).title);
    let limit = "The title names shop/api. Your settings allow only models on this computer for \
                 ~/away, but not for shop/api.";
    assert_eq!(stage.first().await, away(Some(limit)));

    let other = of_pay.replace(here, "\"claude\"");
    *stage.settings.lock().expect("no panic") = other;
    let why = "The title names shop/api. Your settings have ~/away first for PAY.";
    assert_eq!(stage.first().await, api(why));
}

#[tokio::test]
async fn a_missing_folder_without_a_name_does_not_go_before_the_repo_of_the_project() {
    let away = "[[repos]]\npath = \"~/away\"\nagents = [\"claude\"]\n";
    let settings = away.to_owned() + &settings("\"claude\"", "\"claude\"");
    let stage = stage(settings).await;
    let offer = stage.look().await;
    let names: Vec<_> = offer.repos.iter().map(|repo| &*repo.name).collect();
    assert_eq!(names, ["shop/billing-api", "~/away", API]);
}

#[tokio::test]
async fn if_all_folders_are_missing_the_form_names_them() {
    let away = "[[repos]]\npath = \"~/away\"\nagents = [\"claude\"]\n";
    let stage = stage(away.into()).await;
    let offer = stage.look().await;
    assert_eq!(offer.repos.len(), 1);
    assert_eq!(offer.repos[0].why_not(), Some(UNNAMED));
}

/// On this system they are two folders, and only one of them is for the story.
#[tokio::test]
async fn folders_whose_names_differ_only_in_case_are_two() {
    let away = |name: &str, project: &str| {
        format!("\n[[repos]]\npath = \"~/{name}\"\njira_projects = [\"{project}\"]\n")
    };
    let settings = settings("\"claude\"", "\"claude\"").replace("[\"PAY\"]", "[\"OPS\"]");
    let stage = stage(settings + &away("Away", "OPS") + &away("away", "PAY")).await;
    let offer = stage.look().await;
    let names: Vec<_> = offer.repos.iter().map(|repo| &*repo.name).collect();
    assert_eq!(names, ["~/away", "shop/billing-api", "shop/api", "~/Away"]);
}

/// The work folders are found under exactly this name.
#[tokio::test]
async fn a_repo_has_the_name_of_the_folder_that_is_there() {
    let away =
        "[[repos]]\npath = \"~/away\"\ngithub = \"Shop/Billing-API\"\nagents = [\"claude\"]\n";
    let settings = away.to_owned() + &settings("\"claude\"", "\"claude\"");
    let settings = settings.replace("jira_projects = [\"PAY\"]\n", "");
    let stage = stage(settings).await;
    let offer = stage.look().await;
    let names: Vec<_> = offer.repos.iter().map(|repo| &*repo.name).collect();
    assert_eq!(names, ["shop/billing-api", API]);
    assert_eq!(offer.repos[0].why_not(), None, "its other folder is there");
}

/// Nothing starts there, so the name of a branch doesn't matter.
#[tokio::test]
async fn github_is_only_asked_about_repos_whose_folder_is_there() {
    let away = "\n[[repos]]\npath = \"~/away\"\n";
    let settings = settings("\"claude\"", "\"claude\"") + away + "github = \"shop/web\"\n" + away;
    let stage = stage(settings.replacen("~/away\"\ngithub", "~/gone\"\ngithub", 1)).await;
    assert_eq!(stage.look().await.repos.len(), 4);
    let mut asked = stage.fake.asked_about.lock().expect("no panic").clone();
    asked.sort();
    assert_eq!(asked, [API, "shop/billing-api"]);
}

#[tokio::test]
async fn a_repo_with_a_missing_folder_keeps_its_place() {
    let away = |name: &str, project: &str| {
        format!(
            "\n[[repos]]\npath = \"~/{name}\"\ngithub = \"shop/{name}\"\njira_projects = [\"{project}\"]\n"
        )
    };
    let settings = [
        away("one", "OPS"),
        settings("\"claude\"", "\"claude\""),
        away("two", "OPS"),
        away("three", "PAY"),
    ];
    let stage = stage(settings.concat()).await;
    let offer = stage.look().await;
    let names: Vec<_> = offer.repos.iter().map(|repo| &*repo.name).collect();
    let wanted = [
        "shop/billing-api",
        "shop/three",
        "shop/one",
        "shop/api",
        "shop/two",
    ];
    assert_eq!(names, wanted);
}

#[tokio::test]
async fn the_demo_begins_with_the_repo_of_the_guide_too() {
    let demo = Stage::without_agents().await;
    demo.engine.start_demo(&demo.fake.folder).await;
    let title = GuideStory::of(API).title;
    demo.engine.updates().send_modify(|board| {
        let board = Arc::make_mut(board);
        let mut other = board.repos[0].clone();
        other.id = API.into();
        board.repos.push(other);
        call_story(&title, board);
    });
    assert_eq!(demo.first().await, api("The title names shop/api."));
    demo.stop().await;
}
