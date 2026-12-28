use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use tempfile::TempDir;

use super::llmfit::{read_computer, read_needs, suited_within};
use super::*;
use crate::ai::Environment;
use crate::pty::tests::fake::has_sandbox;

const PATIENCE: Duration = Duration::from_secs(30);

fn known(name: &str) -> &'static AgentModel {
    let model = KNOWN.iter().find(|model| model.name == name);
    model.expect("a model of the list")
}

fn computer(memory: f64, card: Option<f64>) -> SeenComputer {
    SeenComputer {
        memory,
        card: card.map(|memory| SeenCard {
            name: "A card".into(),
            count: 1,
            memory,
        }),
        is_shared: false,
    }
}

fn way(place: ModelPlace, memory: f64, speed: f64) -> Way {
    Way {
        place,
        memory,
        speed,
    }
}

/// What llmfit 1.1.28 says about two of them and a graphics card with 10 GB.
fn needs(name: &str) -> Needs {
    let (file, card, normal, speeds) = match name {
        "gpt-oss:20b" => (11.503, 14.143, 14.143, [71.7, 35.8, 6.8]),
        "qwen3.5:9b" => (5.599, 7.118, 7.667, [26.2, 13.1, 2.5]),
        other => panic!("{other}"),
    };
    Needs {
        file,
        ways: vec![
            way(ModelPlace::Card, card, speeds[0]),
            way(ModelPlace::Both, normal, speeds[1]),
            way(ModelPlace::Memory, normal, speeds[2]),
        ],
    }
}

fn place(name: &str, computer: &SeenComputer) -> Option<ModelPlace> {
    judge(known(name), computer, &needs(name)).map(|model| model.place)
}

#[test]
fn a_model_that_fits_on_the_card_runs_there() {
    let found = judge(
        known("qwen3.5:9b"),
        &computer(31.0, Some(10.0)),
        &needs("qwen3.5:9b"),
    );

    let found = found.expect("it should suit");
    assert_eq!(found.place, ModelPlace::Card);
    assert!((found.speed - 26.2).abs() < 0.01);
    assert!(!found.is_slow());
}

/// The file of Ollama is bigger than the one that llmfit counts, and the screen needs some.
#[test]
fn a_card_that_llmfit_finds_just_big_enough_is_too_small() {
    let small = computer(31.0, Some(8.0));

    assert_eq!(place("qwen3.5:9b", &small), Some(ModelPlace::Both));
}

#[test]
fn a_model_that_is_too_big_for_the_card_uses_both_memories() {
    let small = computer(31.0, Some(10.0));
    let big = computer(31.0, Some(24.0));

    assert_eq!(place("gpt-oss:20b", &small), Some(ModelPlace::Both));
    assert_eq!(place("gpt-oss:20b", &big), Some(ModelPlace::Card));
}

#[test]
fn without_a_card_only_normal_memory_counts() {
    assert_eq!(
        place("gpt-oss:20b", &computer(32.0, None)),
        Some(ModelPlace::Memory)
    );
    assert_eq!(place("gpt-oss:20b", &computer(24.0, None)), None);
}

/// Ollama and the agent need normal memory even if the whole model is on the card.
#[test]
fn a_big_card_alone_is_not_enough() {
    assert_eq!(place("qwen3.5:9b", &computer(8.0, Some(24.0))), None);
}

#[test]
fn a_card_without_memory_of_its_own_shares_all_of_it() {
    let shared = |memory| SeenComputer {
        is_shared: true,
        ..computer(memory, Some(memory))
    };

    assert_eq!(place("qwen3.5:9b", &shared(16.0)), None);
    assert_eq!(place("qwen3.5:9b", &shared(24.0)), Some(ModelPlace::Card));
}

#[test]
fn cards_of_the_same_kind_count_together() {
    let mut two = computer(64.0, Some(10.0));
    assert_eq!(place("gpt-oss:20b", &two), Some(ModelPlace::Both));

    two.card.as_mut().expect("a card").count = 2;

    assert_eq!(place("gpt-oss:20b", &two), Some(ModelPlace::Card));
}

#[test]
fn a_model_that_hardly_moves_does_not_suit() {
    let mut needs = needs("qwen3.5:9b");
    needs.ways[2].speed = 1.9;

    let found = judge(known("qwen3.5:9b"), &computer(64.0, None), &needs);

    assert_eq!(found, None);
}

#[test]
fn fast_models_come_first_and_of_these_the_biggest() {
    let suited = |name, speed| SuitedModel {
        model: known(name),
        place: ModelPlace::Card,
        speed,
    };
    let mut all = [
        suited("gpt-oss:120b", 4.0),
        suited("qwen3.8:27b", 6.0),
        suited("qwen3.5:4b", 50.0),
        suited("qwen3.5:9b", 26.0),
    ];

    sort(&mut all);

    let names = all.map(|found| found.model.name);
    assert_eq!(
        names,
        ["qwen3.5:9b", "qwen3.5:4b", "qwen3.8:27b", "gpt-oss:120b"]
    );
}

#[test]
fn the_list_has_each_model_once_and_the_biggest_first() {
    assert!(KNOWN.is_sorted_by(|one, next| one.download >= next.download));
    for (at, model) in KNOWN.iter().enumerate() {
        let others = &KNOWN[at + 1..];
        assert!(others.iter().all(|other| other.name != model.name));
        assert!(
            others
                .iter()
                .all(|other| other.in_llmfit != model.in_llmfit)
        );
        // Without a tag, Ollama could mean another one some day.
        assert!(model.name.contains(':'), "{}", model.name);
    }
}

const COMPUTER: &str = r#"{
  "providers": {},
  "system": {
    "available_ram_gb": 24.1, "backend": "CUDA", "cpu_name": "A processor",
    "gpu_count": 1, "gpu_name": "NVIDIA GeForce RTX 3080", "gpu_vram_gb": 10.0,
    "gpus": [
      {"name": "Built in", "count": 1, "vram_gb": 0.5, "unified_memory": false},
      {"name": "NVIDIA GeForce RTX 3080", "count": 1, "vram_gb": 10.0, "unified_memory": false}
    ],
    "has_gpu": true, "total_ram_gb": 31.2, "unified_memory": false
  }
}"#;

#[test]
fn the_card_with_the_most_memory_counts() {
    let seen = read_computer(COMPUTER).expect("it should be read");

    let card = seen.card.expect("a card");
    assert_eq!(card.name, "NVIDIA GeForce RTX 3080");
    assert!((card.memory - 10.0).abs() < 0.01);
    assert!((seen.memory - 31.2).abs() < 0.01);
}

#[test]
fn the_name_of_a_card_can_not_change_the_terminal() {
    let text = COMPUTER.replace("NVIDIA GeForce RTX 3080", r"Card\u001b[2J\nmore");

    let seen = read_computer(&text).expect("it should be read");

    let name = seen.card.expect("a card").name;
    assert!(!name.contains(char::is_control), "{name:?}");
}

/// A card whose memory nobody knows isn't the same as no card.
#[test]
fn a_computer_that_was_not_understood_is_no_small_computer() {
    let no_memory = COMPUTER.replace("total_ram_gb", "other");
    let no_size = COMPUTER.replace(r#""vram_gb": 10.0"#, r#""vram_gb": null"#);
    let no_size = no_size.replace(r#""vram_gb": 0.5"#, r#""vram_gb": null"#);

    for text in [no_memory.as_str(), &no_size, "[]"] {
        assert_eq!(read_computer(text), Err(LlmfitError::Unclear), "{text}");
    }
}

/// Shortened from what llmfit 1.1.28 says.
fn plan(name: &str) -> String {
    let path = |path, memory, speed| {
        format!(
            r#"{{"path": "{path}", "feasible": true, "estimated_tps": {speed},
                "minimum": {{"cpu_cores": 4, {memory}}}}}"#
        )
    };
    let paths = [
        path("gpu", r#""ram_gb": 8.0, "vram_gb": 7.118"#, 26.2),
        path("cpu_offload", r#""ram_gb": 7.667, "vram_gb": 2.0"#, 13.1),
        path("cpu_only", r#""ram_gb": 7.667, "vram_gb": null"#, 2.5),
    ];
    let paths = paths.join(", ");
    format!(r#"{{"model_name": "{name}", "disk_size_gb": 5.599, "run_paths": [{paths}]}}"#)
}

#[test]
fn what_a_model_needs_is_read() {
    let found = read_needs("Qwen/Qwen3.5-9B", &plan("Qwen/Qwen3.5-9B"));

    assert_eq!(found, Ok(Some(needs("qwen3.5:9b"))));
}

/// llmfit also takes a part of a name.
#[test]
fn an_answer_about_another_model_does_not_count() {
    let other = plan("Somebody/Qwen3.5-9B-Tuned");

    assert_eq!(read_needs("Qwen/Qwen3.5-9B", &other), Ok(None));
}

#[test]
fn a_way_that_is_not_possible_is_left_out() {
    let text = plan("a/b").replacen("true", "false", 1);

    let found = read_needs("a/b", &text).expect("it should be read");
    let found = found.expect("the same model");

    let places: Vec<_> = found.ways.iter().map(|way| way.place).collect();
    assert_eq!(places, [ModelPlace::Both, ModelPlace::Memory]);
}

#[test]
fn needs_without_numbers_are_not_read_as_none() {
    let text = plan("a/b").replace("vram_gb", "other");

    assert_eq!(read_needs("a/b", &text), Err(LlmfitError::Unclear));
}

/// A made-up llmfit in a folder of its own.
struct FakeLlmfit(TempDir);

impl FakeLlmfit {
    /// `script` runs before the answers.
    fn new(script: &str) -> Self {
        let fake = Self(TempDir::new().expect("temp dir"));
        let folder = fake.0.path();
        fs::write(folder.join("system"), COMPUTER).expect("write");
        fs::write(folder.join("plan"), plan("NAME")).expect("write");
        let text = format!(
            "#!/bin/sh\n{script}\ncase \"$*\" in\n\
             *' system') cat '{0}/system' ;;\n\
             *gpt-oss*) echo '{{\"error\": {{\"kind\": \"model_not_found\", \"message\": \"no\"}}}}'; exit 1 ;;\n\
             *) while [ \"$1\" != plan ]; do shift; done\n\
             sed \"s|NAME|$2|\" '{0}/plan' ;;\nesac\n",
            folder.display()
        );
        write_program(&folder.join("llmfit"), &text);
        fake
    }

    fn environment(&self) -> Environment {
        let path = format!("{}:/usr/bin:/bin", self.0.path().display());
        let variables = [
            ("PATH", path.as_str()),
            ("HOME", "/"),
            ("CRUISECTL_JIRA_TOKEN", "secret"),
        ];
        variables
            .into_iter()
            .map(|(name, value)| (name.into(), value.into()))
            .collect()
    }

    async fn ask(&self, patience: Duration) -> Result<SuitedModels, LlmfitError> {
        suited_within(patience, &self.environment()).await
    }
}

/// Written by another process, or a test that starts one at the same time could hold it open.
fn write_program(file: &Path, text: &str) {
    let script = "printf %s \"$1\" >\"$2\" && chmod 700 \"$2\"";
    let mut command = Command::new("/bin/sh");
    command.args(["-c", script, "sh", text]).arg(file);
    assert!(command.status().expect("should run").success());
}

#[tokio::test]
async fn models_that_suit_are_found_and_unknown_ones_are_named() {
    if !has_sandbox() {
        return;
    }
    let found = FakeLlmfit::new("").ask(PATIENCE).await.expect("a list");

    assert_eq!(found.unknown, ["gpt-oss:120b", "gpt-oss:20b"]);
    let names: Vec<_> = found.models.iter().map(|found| found.model.name).collect();
    // This llmfit says the same about each of them, so only the size of the file differs.
    let small = ["qwen3.5:9b", "mimo-v2.6:9b", "qwen3.5:4b"];
    assert_eq!(names, [&["devstral-small-2:24b"], &small[..]].concat());
    assert_eq!(found.computer, read_computer(COMPUTER).expect("read"));
}

/// Another version of llmfit may refuse something about a single model.
#[tokio::test]
async fn a_model_that_llmfit_refuses_does_not_hide_the_others() {
    if !has_sandbox() {
        return;
    }
    let script = "case \"$*\" in *Devstral*) \
        echo '{\"error\": {\"kind\": \"other\", \"message\": \"no\"}}'; exit 1 ;; esac";

    let found = FakeLlmfit::new(script).ask(PATIENCE).await.expect("a list");

    assert!(found.unknown.contains(&"devstral-small-2:24b"), "{found:?}");
    assert_eq!(found.models.len(), 3);
}

#[tokio::test]
async fn an_llmfit_that_judges_no_model_is_not_understood() {
    if !has_sandbox() {
        return;
    }
    let script = "case \"$*\" in *plan*) \
        echo '{\"error\": {\"kind\": \"other\", \"message\": \"no\"}}'; exit 1 ;; esac";

    let found = FakeLlmfit::new(script).ask(PATIENCE).await;

    assert_eq!(found, Err(LlmfitError::Unclear));
}

#[tokio::test]
async fn llmfit_gets_no_network_no_secret_and_no_disk_to_write_on() {
    if !has_sandbox() {
        return;
    }
    let script = "fail() { echo \"$1\" >&2; exit 3; }\n\
        [ \"$(grep -c : /proc/net/dev)\" = 1 ] || fail network\n\
        [ -z \"$CRUISECTL_JIRA_TOKEN\" ] || fail secret\n\
        ! (: >\"$(dirname \"$0\")/new\") 2>/dev/null || fail disk\n";

    let found = FakeLlmfit::new(script).ask(PATIENCE).await;

    assert!(found.is_ok(), "{found:?}");
}

#[tokio::test]
async fn an_error_of_llmfit_is_shown_without_signs_for_the_terminal() {
    if !has_sandbox() {
        return;
    }
    let script = "printf 'first\\nno \\033[2Jidea\\n' >&2; exit 1";

    let error = FakeLlmfit::new(script).ask(PATIENCE).await;

    let Err(LlmfitError::Failed(why)) = error else {
        panic!("{error:?}");
    };
    assert!(why.starts_with("no ") && why.ends_with("idea"), "{why:?}");
    assert!(!why.contains(char::is_control), "{why:?}");
}

#[tokio::test]
async fn an_llmfit_that_hangs_is_stopped() {
    if !has_sandbox() {
        return;
    }
    let start = Instant::now();

    let error = FakeLlmfit::new("sleep 1000 & wait")
        .ask(Duration::from_secs(1))
        .await;

    assert_eq!(error, Err(LlmfitError::TooSlow));
    assert!(start.elapsed() < Duration::from_secs(20));
}

#[tokio::test]
async fn an_llmfit_that_writes_without_an_end_is_stopped() {
    if !has_sandbox() {
        return;
    }
    let error = FakeLlmfit::new("exec yes").ask(PATIENCE).await;

    assert_eq!(error, Err(LlmfitError::Unclear));
}

#[tokio::test]
async fn without_llmfit_nothing_is_asked() {
    let folder = TempDir::new().expect("temp dir");
    let path = folder.path().as_os_str().to_owned();
    let environment = [("PATH".into(), path)].into_iter().collect();

    let error = suited_within(PATIENCE, &environment).await;

    assert_eq!(error, Err(LlmfitError::NotInstalled));
}
