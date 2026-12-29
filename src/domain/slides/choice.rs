//! What the user has decided about the slides.

use std::mem;

use super::{DemoMaterial, Slide, SlideText, suggest};
use crate::domain::StoryKey;
use crate::domain::report::{ReportOf, StoryLine};

/// Which stories get a slide, in which order, and with which texts. It only knows them, so
/// that newer facts can come from [`DemoMaterial`] at any time.
#[derive(Debug, Default)]
pub struct SlideChoice {
    /// The sprint or the days that `chosen` is from.
    of: Option<ReportOf>,
    /// Also those that aren't finished any more: they can be again before the demo.
    chosen: Vec<StoryLine>,
    /// Whether the user has chosen anything. Else the newest suggestion counts.
    is_own: bool,
    /// What the user has chosen for other sprints and days.
    others: Vec<(ReportOf, Vec<StoryLine>)>,
    /// With texts of the user, also those of stories without a slide.
    changed: Vec<Slide>,
    /// The last ones that an AI has written, as it wrote them.
    by_ai: Vec<Slide>,
    /// As they are in a file.
    saved: Vec<Slide>,
}

/// Slides whose texts an AI writes now.
#[derive(Debug)]
pub struct SentSlides {
    /// The user can go to other days meanwhile.
    of: Option<ReportOf>,
    chosen: Vec<StoryLine>,
    pub slides: Vec<Slide>,
    material: DemoMaterial,
}

impl SentSlides {
    /// The usual days go on with each day.
    pub fn go_on(&mut self, before: &ReportOf, now: &ReportOf) {
        if self.of.as_ref() == Some(before) {
            self.of = Some(now.clone());
        }
    }
}

impl SlideChoice {
    /// The slides are about something else now. The texts are for a story, so they stay, and
    /// what the user has chosen is there again on the way back.
    pub fn turn_to(&mut self, of: &ReportOf) {
        if self.of.as_ref() == Some(of) {
            return;
        }
        let chosen = mem::take(&mut self.chosen);
        if let Some(before) = self.of.replace(of.clone()).filter(|_| self.is_own) {
            self.others.push((before, chosen));
        }
        let kept = self.others.iter().position(|(other, _)| other == of);
        let kept = kept.map(|place| self.others.remove(place).1);
        self.is_own = kept.is_some();
        self.chosen = kept.unwrap_or_default();
    }

    /// The usual days go on with each day, and what the user has chosen for them stays.
    pub fn go_on(&mut self, before: &ReportOf, now: &ReportOf) {
        let others = self.others.iter_mut().map(|(of, _)| of);
        let all = others.chain(&mut self.of);
        all.filter(|of| *of == before)
            .for_each(|of| *of = now.clone());
    }

    /// Whether the user has chosen anything for this.
    pub fn is_own_for(&self, of: &ReportOf) -> bool {
        let is_now = self.is_own && self.of.as_ref() == Some(of);
        is_now || self.others.iter().any(|(other, _)| other == of)
    }

    /// There is newer material.
    pub fn follow(&mut self, material: &DemoMaterial) {
        if self.is_own {
            return;
        }
        let picks = suggest(material).picks.into_iter();
        let lines = picks.filter_map(|pick| {
            let mut stories = material.stories.iter();
            let candidate = stories.find(|candidate| candidate.story.key == pick.key)?;
            Some(candidate.story.clone())
        });
        self.chosen = lines.collect();
    }

    fn place(&self, key: &StoryKey) -> Option<usize> {
        self.chosen.iter().position(|line| line.key == *key)
    }

    pub fn has(&self, key: &StoryKey) -> bool {
        self.place(key).is_some()
    }

    /// Gives the story a slide at the end, or takes its slide away. Its text stays.
    pub fn toggle(&mut self, story: &StoryLine) {
        self.is_own = true;
        match self.place(&story.key) {
            Some(place) => {
                self.chosen.remove(place);
            }
            None => self.chosen.push(story.clone()),
        }
    }

    /// Whether the slide could go there.
    pub fn move_by(&mut self, key: &StoryKey, steps: isize) -> bool {
        let Some(from) = self.place(key) else {
            return false;
        };
        let to = from.checked_add_signed(steps);
        let Some(to) = to.filter(|to| *to < self.chosen.len()) else {
            return false;
        };
        self.is_own = true;
        let line = self.chosen.remove(from);
        self.chosen.insert(to, line);
        true
    }

    /// Whether the first of these two has its slide before the other one.
    pub fn is_before(&self, first: &StoryKey, other: &StoryKey) -> bool {
        self.place(first) < self.place(other)
    }

    /// All that were chosen. [`deck`](super::deck) takes out what isn't finished any more.
    pub fn slides(&self, material: &DemoMaterial) -> Vec<Slide> {
        let slides = self.chosen.iter();
        slides.map(|story| self.slide(story, material)).collect()
    }

    /// The slide that the story has or would have.
    pub fn slide(&self, story: &StoryLine, material: &DemoMaterial) -> Slide {
        let mut changed = self.changed.iter();
        if let Some(slide) = changed.find(|slide| slide.story.key == story.key) {
            return slide.clone();
        }
        usual(story, material)
    }

    /// The user has written this. It also decides that the suggestion is the right one.
    pub fn edit(&mut self, slide: Slide, material: &DemoMaterial) {
        self.is_own = true;
        self.put(slide, material);
    }

    fn put(&mut self, slide: Slide, material: &DemoMaterial) {
        self.changed.retain(|old| old.story.key != slide.story.key);
        if !slide.has_same_text(&usual(&slide.story, material)) {
            self.changed.push(slide);
        }
    }

    pub fn is_changed(&self, key: &StoryKey) -> bool {
        self.changed.iter().any(|slide| slide.story.key == *key)
    }

    /// The stories whose text the user has written or changed. One of an AI isn't theirs, as
    /// long as it is as it was.
    pub fn of_user(&self) -> Vec<StoryKey> {
        let own = self.changed.iter().filter(|slide| {
            let mut by_ai = self.by_ai.iter();
            !by_ai.any(|ai| ai.story.key == slide.story.key && ai.has_same_text(slide))
        });
        own.map(|slide| slide.story.key.clone()).collect()
    }

    /// Remembers these slides for the time until an AI has written their texts.
    pub fn send(&self, slides: Vec<Slide>, material: &DemoMaterial) -> SentSlides {
        SentSlides {
            of: self.of.clone(),
            chosen: self.chosen.clone(),
            slides,
            material: material.clone(),
        }
    }

    /// An AI has written these for the slides that were sent. Returns the stories that have
    /// the new text now: what the user has changed meanwhile stays.
    pub fn place_texts(&mut self, sent: &SentSlides, texts: Vec<SlideText>) -> Vec<StoryKey> {
        let mut placed = Vec::new();
        for text in texts {
            let mut slides = sent.slides.iter();
            let Some(before) = slides.find(|slide| slide.story.key == text.key) else {
                continue;
            };
            if !self.is_as_sent(before, &sent.material) {
                continue;
            }
            let slide = Slide {
                better: text.better,
                for_whom: text.for_whom,
                show: text.show,
                ..before.clone()
            };
            self.by_ai.retain(|old| old.story.key != text.key);
            self.by_ai.push(slide.clone());
            self.put(slide, &sent.material);
            placed.push(text.key);
        }
        if !placed.is_empty() {
            self.keep_choice(sent);
        }
        placed
    }

    /// Whether the user has left its text alone since then. A new title in Jira is no reason to
    /// throw away what was paid for.
    fn is_as_sent(&self, before: &Slide, material: &DemoMaterial) -> bool {
        let mut changed = self.changed.iter();
        match changed.find(|slide| slide.story.key == before.story.key) {
            Some(now) => now.has_same_text(before),
            None => before.has_same_text(&usual(&before.story, material)),
        }
    }

    /// The texts belong to these stories, so another suggestion doesn't replace them any more.
    fn keep_choice(&mut self, sent: &SentSlides) {
        if self.of == sent.of {
            self.is_own = true;
            return;
        }
        let Some(of) = &sent.of else {
            return;
        };
        if !self.is_own_for(of) {
            let chosen = sent.chosen.clone();
            self.others.push((of.clone(), chosen));
        }
    }

    /// The keys of those whose text is only here.
    pub fn unsaved(&self) -> Vec<&str> {
        let is_saved = |slide: &Slide| {
            let mut saved = self.saved.iter();
            saved.any(|file| file.story.key == slide.story.key && file.has_same_text(slide))
        };
        let unsaved = self.changed.iter().filter(|slide| !is_saved(slide));
        unsaved.map(|slide| slide.story.key.0.as_str()).collect()
    }

    /// A file has these slides.
    pub fn saved(&mut self, slides: &[Slide]) {
        for slide in slides {
            self.saved.retain(|old| old.story.key != slide.story.key);
            self.saved.push(slide.clone());
        }
    }
}

/// Without any text of the user.
fn usual(story: &StoryLine, material: &DemoMaterial) -> Slide {
    let mut stories = material.stories.iter();
    let candidate = stories.find(|candidate| candidate.story.key == story.key);
    candidate.map_or_else(|| Slide::bare(story), Slide::of)
}
