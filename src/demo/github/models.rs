//! Local models that would suit a computer with a graphics card.

use crate::domain::local_models::{
    CardMemory, ModelList, ModelPlace, ModelsPage, SeenCard, SeenComputer, SuitedModel,
    SuitedModels,
};

pub(super) fn page() -> ModelsPage {
    ModelsPage {
        found: suited(),
        command: "cruisectl models".into(),
    }
}

fn suited() -> SuitedModels {
    let model = |name: &str, download, place, speed| SuitedModel {
        name: name.into(),
        download,
        is_small: false,
        place,
        speed,
    };
    let small = |name, download, speed| SuitedModel {
        is_small: true,
        ..model(name, download, ModelPlace::Card, speed)
    };
    SuitedModels {
        computer: SeenComputer {
            memory: 32.0,
            card: Some(SeenCard {
                name: "NVIDIA GeForce RTX 3080".into(),
                count: 1,
                memory: CardMemory::Own(10.0),
            }),
        },
        models: vec![
            model("gpt-oss:20b", 13_793_441_427, ModelPlace::Both, 21.0),
            small("qwen3.5:9b", 6_550_825_373, 27.0),
            small("qwen3.5:4b", 3_324_173_757, 48.0),
            model(
                "devstral-small-2:24b",
                15_177_373_679,
                ModelPlace::Both,
                5.0,
            ),
        ],
        unknown: Vec::new(),
        list: ModelList::Newest,
    }
}
