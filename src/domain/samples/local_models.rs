//! Models that suit a computer, with every variant.

use crate::domain::local_models::{
    CardMemory, ModelList, ModelPlace, ModelsPage, SeenCard, SeenComputer, SuitedModel,
    SuitedModels,
};

/// Fails to compile when a variant is added. Then add it below.
const _: fn(CardMemory, ModelPlace, ModelList) = |memory, place, list| {
    match memory {
        CardMemory::Own(_) | CardMemory::Shared | CardMemory::Unused | CardMemory::Unknown => {}
    }
    match place {
        ModelPlace::Card | ModelPlace::Both | ModelPlace::Memory => {}
    }
    match list {
        ModelList::Newest | ModelList::NotLoaded | ModelList::NotUnderstood => {}
    }
};

pub fn suited_models() -> [SuitedModels; 5] {
    let card = |memory| {
        Some(SeenCard {
            name: "A card".into(),
            count: 1,
            memory,
        })
    };
    let places = [ModelPlace::Card, ModelPlace::Both, ModelPlace::Memory];
    let models = places.map(|place| SuitedModel {
        name: "gpt-oss:20b".into(),
        download: 13_793_441_427,
        is_small: false,
        place,
        speed: 28.5,
    });
    [
        (card(CardMemory::Own(10.5)), ModelList::Newest),
        (card(CardMemory::Shared), ModelList::NotLoaded),
        (card(CardMemory::Unused), ModelList::NotUnderstood),
        (card(CardMemory::Unknown), ModelList::Newest),
        (None, ModelList::Newest),
    ]
    .map(|(card, list)| SuitedModels {
        computer: SeenComputer { memory: 31.5, card },
        models: models.to_vec(),
        unknown: vec!["new:1b".into()],
        list,
    })
}

pub fn models_pages() -> [ModelsPage; 5] {
    suited_models().map(|found| ModelsPage {
        found,
        command: "cruisectl models --profile work".into(),
    })
}
