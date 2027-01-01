//! `:improve`: an AI rewrites a story that Jira has. What costs nothing comes first, and
//! the change waits here until the user has seen it.

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::check::needs_yes;
use super::consent::{Chosen, Purpose};
use super::notes::check_length;
use super::secrets::ShownSecrets;
use super::suggest::{LookKind, unless_stopped};
use super::{Account, AiDesk, Engine, NO_AI, STOPPED, in_background};
use crate::ai::{Answer, Choice, ImproveAsk, Improved, improve_job, read_improved};
use crate::domain::{AiTarget, OpenStory, StoryAnswer, StoryKey};
use crate::engine::edit::ByAi;
use crate::engine::text::{Label, NOTHING_CHANGED};
use crate::story_draft::Template;

const BAD_ANSWER: &str = "The AI didn't answer as asked, so nothing has changed. Try again.";
const NO_TEMPLATE: &str = "Jira's own template couldn't be read, so the AI may have followed \
                           another one.";

/// What the user wants to be different, and in which story.
pub(in crate::engine) struct Wanted<'a> {
    /// For [`crate::domain::AiRequest::Stop`].
    pub id: Uuid,
    pub key: &'a StoryKey,
    pub note: Option<&'a str>,
    pub agreed: Option<&'a AiTarget>,
}

impl Engine {
    /// The user can stop it from the first moment until the change is there.
    pub(in crate::engine) async fn improve_story(
        &self,
        client: Uuid,
        account: &Account,
        wanted: Wanted<'_>,
    ) -> Result<StoryAnswer, String> {
        let note = wanted.note.map(str::trim).filter(|note| !note.is_empty());
        check_length(note.unwrap_or_default())?;
        let cancel = self.begin_look(wanted.id, LookKind::Improve)?;
        let wanted = Wanted { note, ..wanted };
        let improved = self.improve(client, account, &wanted, &cancel).await;
        self.end_look(wanted.id);
        // What was paid for stays, also if the stop came a moment later.
        improved.map_err(|why| {
            if cancel.is_cancelled() {
                STOPPED.into()
            } else {
                why
            }
        })
    }

    async fn improve(
        &self,
        client: Uuid,
        account: &Account,
        wanted: &Wanted<'_>,
        cancel: &CancellationToken,
    ) -> Result<StoryAnswer, String> {
        let read = || self.story_to_improve(account, wanted.key, wanted.note.is_some());
        let story = unless_stopped(cancel, read()).await?;
        let desk = self.desk().ok_or(NO_AI)?;
        let ai = desk.ai.as_ref().ok_or(NO_AI)?;
        let project = story.project.clone();
        let choose = async |secrets: &ShownSecrets| {
            let rules = desk.rules(&project).await?;
            let purpose = (&*project, Purpose::Improve);
            let chosen = ai.choose(account, purpose, &rules, wanted.agreed, secrets);
            let chosen = chosen.await?;
            self.check_same_login(account)?;
            Ok::<_, String>(chosen)
        };
        // Whoever has to say yes first doesn't wait for other stories. So the question is
        // about all that would be sent.
        let template = self.template_for(account, &story);
        let (template, _) = unless_stopped(cancel, template).await?;
        let secrets = secrets_in(&story, wanted.note, &template);
        if let Chosen::Ask(first) = unless_stopped(cancel, choose(&secrets)).await? {
            return Ok(needs_yes(first));
        }
        let turn = async { Ok::<_, String>(ai.turn.lock().await) };
        let _turn = unless_stopped(cancel, turn).await?;
        // It can have waited for long: the story and the settings may be others by now.
        let story = unless_stopped(cancel, read()).await?;
        let template = self.template_for(account, &story);
        let (template, remarks) = unless_stopped(cancel, template).await?;
        let secrets = secrets_in(&story, wanted.note, &template);
        let choice = match unless_stopped(cancel, choose(&secrets)).await? {
            Chosen::Go { choice, .. } => choice,
            Chosen::Ask(first) => return Ok(needs_yes(first)),
        };
        let key = story.key.clone();
        let program = choice.program.name();
        let log = |result: &str| self.log_improved(program, &key, result);
        let written = rewrite(ai, &choice, (&story, wanted.note), &template, cancel).await;
        let improved = match written {
            _ if cancel.is_cancelled() => {
                log("stopped");
                return Err(STOPPED.into());
            }
            Ok(improved) => improved,
            Err(why) => {
                log("the AI wrote nothing");
                return Err(why);
            }
        };
        let by_ai = ByAi {
            story,
            improved,
            program,
            remarks,
        };
        if let Some(answer) = self.keep_improved(client, account, by_ai).await {
            log("ok, not in Jira yet");
            return Ok(answer);
        }
        log(NOTHING_CHANGED);
        let text = format!("{program} would change nothing in {key}.");
        Ok(StoryAnswer::Done(text))
    }

    /// The form of the team for this work type, and what the user has to know about it.
    async fn template_for(
        &self,
        account: &Account,
        story: &OpenStory,
    ) -> Result<(Template, Vec<String>), String> {
        let desk = self.desk().ok_or(NO_AI)?;
        let form = self.form(account, Some(&story.project), Some(&story.kind));
        let form = form.await;
        let unread = form.is_err().then(|| NO_TEMPLATE.to_string());
        let text = form.ok().and_then(|form| form.text);
        let (template, remarks) = desk.template(&story.project, &story.kind, text).await?;
        Ok((template, unread.into_iter().chain(remarks).collect()))
    }

    /// Without any text of the note, the story or Jira, as the log is kept.
    fn log_improved(&self, program: &str, key: &StoryKey, result: &str) {
        let label = Label {
            what: format!("rewrite a story with {program}"),
            target: Some(key.to_string()),
            done: String::new(),
        };
        self.change(|state| state.log_action(&label, result));
    }
}

fn secrets_in(story: &OpenStory, note: Option<&str>, template: &Template) -> ShownSecrets {
    let input = story.input();
    let texts = [
        ("the title", Some(&*input.title)),
        ("the description", Some(&*input.text)),
        ("your note", note),
        ("the template", Some(&*template.text)),
    ];
    let texts = texts.into_iter();
    ShownSecrets::in_texts(texts.filter_map(|(place, text)| Some((place.into(), text?))))
}

/// Only this gives the text to a program.
async fn rewrite(
    ai: &AiDesk,
    choice: &Choice,
    (story, note): (&OpenStory, Option<&str>),
    template: &Template,
    cancel: &CancellationToken,
) -> Result<Improved, String> {
    let before = story.input();
    let job = improve_job(&ImproveAsk {
        title: &before.title,
        text: &before.text,
        note,
        kind: &story.kind,
        template,
    });
    let reply = ai.programs.run(choice, &job, cancel).await;
    let reply = reply.map_err(|error| error.to_string())?;
    let Answer::Checked(value) = reply.answer else {
        return Err(BAD_ANSWER.into());
    };
    let read = in_background(move || read_improved(&value, &before.title, &before.text));
    read.await?.map_err(|_| BAD_ANSWER.into())
}
