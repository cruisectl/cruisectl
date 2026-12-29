use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use tempfile::TempDir;

use super::known::built_in;
use super::llmfit::{read_computer, read_needs, suited_within};
use super::*;
use crate::ai::Environment;
use crate::domain::local_models::{ModelList, SuitedModels};
use crate::pty::tests::fake::has_sandbox;

const PATIENCE: Duration = Duration::from_secs(30);

fn known(name: &str) -> AgentModel {
    let model = built_in(ModelList::Newest)
        .models
        .into_iter()
        .find(|model| model.name == name);
    model.expect("a model of the list")
}

fn computer(memory: f64, card: Option<f64>) -> SeenComputer {
    SeenComputer {
        memory,
        card: card.map(|memory| seen(CardMemory::Own(memory))),
    }
}

fn seen(memory: CardMemory) -> SeenCard {
    SeenCard {
        name: "A card".into(),
        count: 1,
        memory,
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
    judge(&known(name), computer, &needs(name)).map(|model| model.place)
}

#[test]
fn a_model_that_fits_on_the_card_runs_there() {
    let found = judge(
        &known("qwen3.5:9b"),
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
        card: Some(seen(CardMemory::Shared)),
        ..computer(memory, None)
    };

    assert_eq!(place("qwen3.5:9b", &shared(16.0)), None);
    assert_eq!(place("qwen3.5:9b", &shared(24.0)), Some(ModelPlace::Card));
}

#[test]
fn a_card_that_ollama_does_not_use_or_nobody_knows_does_not_count() {
    for memory in [CardMemory::Unused, CardMemory::Unknown] {
        let computer = SeenComputer {
            card: Some(seen(memory)),
            ..computer(32.0, None)
        };

        let found = judge(&known("qwen3.5:9b"), &computer, &needs("qwen3.5:9b"));

        let found = found.expect("it should suit");
        assert_eq!(found.place, ModelPlace::Memory, "{memory:?}");
        assert!(found.is_slow(), "{memory:?}");
    }
}

/// llmfit says the same speed for all of a card that it knows by its name.
#[test]
fn a_model_with_room_on_the_card_runs_there_whatever_the_speeds_say() {
    let mut needs = needs("qwen3.5:9b");
    needs.ways[0].speed = 86.6;
    needs.ways[1].speed = 86.6;

    let found = judge(&known("qwen3.5:9b"), &computer(31.0, Some(10.0)), &needs);

    assert_eq!(found.expect("it should suit").place, ModelPlace::Card);
}

/// llmfit takes the whole model for one on the card if it finds the card just big enough.
#[test]
fn a_part_in_normal_memory_slows_the_whole_model_down() {
    let mut needs = needs("qwen3.5:9b");
    needs.ways[0].speed = 51.0;
    needs.ways[1].speed = 51.0;

    let found = judge(&known("qwen3.5:9b"), &computer(31.0, Some(8.0)), &needs);

    let found = found.expect("it should suit");
    assert_eq!(found.place, ModelPlace::Both);
    // Of 7.6 GB, 1.1 don't fit, and that part has 2.5 tokens a second.
    assert!((13.0..14.0).contains(&found.speed), "{}", found.speed);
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

    let found = judge(&known("qwen3.5:9b"), &computer(64.0, None), &needs);

    assert_eq!(found, None);
}

#[test]
fn fast_models_come_first_and_of_these_the_biggest() {
    let suited = |name, speed| SuitedModel {
        name: String::from(name),
        download: known(name).download,
        is_small: false,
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

    let names = all.each_ref().map(|found| found.name.as_str());
    assert_eq!(
        names,
        ["qwen3.5:9b", "qwen3.5:4b", "qwen3.8:27b", "gpt-oss:120b"]
    );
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
    assert_eq!(card.memory, CardMemory::Own(10.0));
    assert!((seen.memory - 31.2).abs() < 0.01);
}

#[test]
fn the_name_of_a_card_can_not_change_the_terminal() {
    let text = COMPUTER.replace("NVIDIA GeForce RTX 3080", r"Card\u001b[2J\nmore");

    let seen = read_computer(&text).expect("it should be read");

    let name = seen.card.expect("a card").name;
    assert!(!name.contains(char::is_control), "{name:?}");
}

#[test]
fn a_computer_that_was_not_understood_is_no_small_computer() {
    let no_memory = COMPUTER.replace("total_ram_gb", "other");
    let no_cards = r#"{"system": {"total_ram_gb": 31.2, "has_gpu": true, "gpus": []}}"#;

    for text in [no_memory.as_str(), no_cards, "[]"] {
        assert_eq!(read_computer(text), Err(LlmfitError::Unclear), "{text}");
    }
}

#[test]
fn numbers_that_can_not_be_are_not_understood() {
    let with = |old: &str, new: &str| {
        assert!(COMPUTER.contains(old));
        COMPUTER.replace(old, new)
    };
    for text in [
        with("31.2", "1e300"),
        with("31.2", "-1"),
        with("31.2", "0"),
        with(r#""vram_gb": 10.0"#, r#""vram_gb": -5"#),
        with(r#""vram_gb": 10.0"#, r#""vram_gb": 1e300"#),
        with(r#""count": 1"#, r#""count": 0"#),
        with(r#""count": 1"#, r#""count": 4000000000"#),
    ] {
        assert_eq!(read_computer(&text), Err(LlmfitError::Unclear), "{text}");
    }
    for (old, new) in [("26.2", "1e300"), ("7.118", "-7"), ("5.599", "1e300")] {
        let text = plan("a/b").replace(old, new);
        assert_eq!(
            read_needs("a/b", &text),
            Err(LlmfitError::Unclear),
            "{text}"
        );
    }
}

/// What llmfit says about graphics cards, by their names.
fn cards(cards: &[(&str, &str, bool)]) -> SeenCard {
    let cards = cards.iter().map(|(name, memory, is_shared)| {
        format!(
            r#"{{"name": "{name}", "count": 1, "vram_gb": {memory},
                "unified_memory": {is_shared}}}"#
        )
    });
    let cards: Vec<_> = cards.collect();
    let cards = cards.join(", ");
    let text =
        format!(r#"{{"system": {{"total_ram_gb": 32, "has_gpu": true, "gpus": [{cards}]}}}}"#);
    let seen = read_computer(&text).expect("it should be read");
    seen.card.expect("a card")
}

const IRIS: (&str, &str, bool) = (
    "Intel Alder Lake-P GT2 [Iris Xe Graphics] (integrated)",
    "32",
    true,
);

/// Ollama leaves out those that are built into the processor, with few exceptions.
#[test]
fn only_shared_cards_that_ollama_uses_by_itself_count() {
    for (name, expected) in [
        (IRIS.0, CardMemory::Unused),
        ("AMD Radeon 780M Graphics", CardMemory::Unused),
        ("Radeon 8060S Graphics", CardMemory::Shared),
        ("NVIDIA GB10", CardMemory::Shared),
    ] {
        assert_eq!(cards(&[(name, "32", true)]).memory, expected, "{name}");
    }
}

#[test]
fn a_card_that_can_be_used_counts_more_than_one_that_can_not() {
    let real = ("NVIDIA GeForce RTX 3080", "10", false);
    let unknown = ("Intel Arc A770", "null", false);

    assert_eq!(cards(&[IRIS, real]).memory, CardMemory::Own(10.0));
    assert_eq!(cards(&[real, unknown]).memory, CardMemory::Own(10.0));
    // The user has to hear of the better one.
    let found = cards(&[IRIS, unknown]);
    assert_eq!(found.name, "Intel Arc A770");
    assert_eq!(found.memory, CardMemory::Unknown);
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
        let unknown = r#"{"error": {"kind": "model_not_found", "message": "no"}}"#;
        fs::write(folder.join("unknown"), unknown).expect("write");
        let text = format!(
            "#!/bin/sh\ncd '{}'\n{script}\ncase \"$*\" in\n\
             '--json system') cat system ;;\n\
             *gpt-oss*) cat unknown; exit 1 ;;\n\
             '--json plan '*) sed \"s|NAME|$3|\" plan ;;\n\
             *) echo \"For more information, try '--help'.\" >&2; exit 2 ;;\nesac\n",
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
        suited_within(patience, &self.environment(), async {
            built_in(ModelList::Newest)
        })
        .await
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
    let names: Vec<_> = found
        .models
        .iter()
        .map(|found| found.name.as_str())
        .collect();
    // This llmfit says the same about each of them. But the file of the last one is far bigger,
    // so that about half of it is in normal memory, and slow.
    let expected = [
        "qwen3.5:9b",
        "mimo-v2.6:9b",
        "qwen3.5:4b",
        "devstral-small-2:24b",
    ];
    assert_eq!(names, expected);
    assert_eq!(found.computer, read_computer(COMPUTER).expect("read"));
}

/// New entries of the list meet versions of llmfit that nobody has tried them with.
#[tokio::test]
async fn a_model_that_llmfit_can_not_judge_does_not_hide_the_others() {
    if !has_sandbox() {
        return;
    }
    for answer in [
        "echo '{\"error\": {\"kind\": \"other\", \"message\": \"no\"}}'; exit 1",
        "echo '{\"something\": \"else\"}'; exit 0",
        "echo 'It broke.' >&2; exit 2",
    ] {
        let script = format!("case \"$*\" in *Devstral*) {answer} ;; esac");

        let found = FakeLlmfit::new(&script).ask(PATIENCE).await;

        let found = found.expect("a list");
        let devstral = String::from("devstral-small-2:24b");
        assert!(found.unknown.contains(&devstral), "{answer}: {found:?}");
        assert_eq!(found.models.len(), 3, "{answer}");
    }
}

/// Then the reason isn't one model, and the user has to know it.
#[tokio::test]
async fn an_llmfit_that_fails_for_every_model_says_why() {
    if !has_sandbox() {
        return;
    }
    let script = "case \"$*\" in *plan*) echo 'It broke.' >&2; exit 2 ;; esac";

    let error = FakeLlmfit::new(script).ask(PATIENCE).await;

    assert_eq!(error, Err(LlmfitError::Failed("It broke.".into())));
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

/// Before 1.1.27, this is only a text.
#[tokio::test]
async fn an_older_llmfit_that_does_not_know_a_model_is_understood() {
    if !has_sandbox() {
        return;
    }
    let script = "case \"$*\" in *Devstral*) \
        echo \"Error: No model found matching '$3'.\" >&2; exit 1 ;; esac";

    let found = FakeLlmfit::new(script).ask(PATIENCE).await.expect("a list");

    assert!(
        found.unknown.contains(&"devstral-small-2:24b".into()),
        "{found:?}"
    );
    assert_eq!(found.models.len(), 3);
}

/// 1.0.0 doesn't say how big the file is.
#[tokio::test]
async fn an_llmfit_that_is_too_old_says_which_one_is_needed() {
    if !has_sandbox() {
        return;
    }
    let script = "case \"$*\" in *plan*) sed 's/disk_size_gb/other/' plan; exit ;; esac";

    let error = FakeLlmfit::new(script).ask(PATIENCE).await;

    assert_eq!(error, Err(LlmfitError::Unclear));
    let text = LlmfitError::Unclear.to_string();
    assert!(text.contains("llmfit 1.1.17 or newer"), "{text}");
}

/// It measures how fast the memory is, and two at once would slow each other down.
#[tokio::test]
async fn llmfit_is_asked_one_question_at_a_time() {
    if !has_sandbox() {
        return;
    }
    // Nothing can be written in there, but a file can be locked.
    let script = "exec 9<plan; flock -n 9 || { echo 'two at once' >&2; exit 3; }; sleep 0.05";

    let found = FakeLlmfit::new(script).ask(PATIENCE).await;

    assert!(found.is_ok(), "{found:?}");
}

#[tokio::test]
async fn llmfit_has_no_way_out_and_nothing_to_change() {
    if !has_sandbox() {
        return;
    }
    let mark = format!("cruisectl-test-{}", std::process::id());
    let outside = Path::new("/dev/shm").join(&mark);
    let script = format!(
        "fail() {{ echo \"$1\" >&2; exit 3; }}\n\
         [ \"$(grep -c : /proc/net/dev)\" = 1 ] || fail network\n\
         [ -z \"$CRUISECTL_JIRA_TOKEN\" ] || fail secret\n\
         ! (: >new) 2>/dev/null || fail disk\n\
         (echo left >/dev/shm/{mark}) 2>/dev/null\n\
         for file in /dev/pts/[0-9]*; do [ ! -e \"$file\" ] || fail terminal; done\n\
         grep -q '^CapEff:[[:space:]]*0*$' /proc/self/status || fail rights\n\
         grep -q '^Seccomp:[[:space:]]*2$' /proc/self/status || fail sockets\n"
    );

    let found = FakeLlmfit::new(&script).ask(PATIENCE).await;

    assert!(found.is_ok(), "{found:?}");
    assert!(!outside.exists());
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

    let error = suited_within(PATIENCE, &environment, async {
        panic!("nobody needs the list")
    })
    .await;

    assert_eq!(error, Err(LlmfitError::NotInstalled));
}
