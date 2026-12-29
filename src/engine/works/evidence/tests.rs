use std::os::unix::fs::{PermissionsExt, symlink};

use serde_json::json;
use tempfile::TempDir;

use super::*;

const WORK: WorkId = WorkId(Uuid::from_u128(1));
const STEP: Uuid = Uuid::from_u128(2);

fn part(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
    let length = u32::try_from(data.len()).expect("a small part");
    let mut sum = flate2::Crc::new();
    sum.update(&kind);
    sum.update(data);
    let (length, sum) = (length.to_be_bytes(), sum.sum().to_be_bytes());
    [&length[..], &kind, data, &sum].concat()
}

fn size([width, height]: [u32; 2]) -> Vec<u8> {
    let sides = [width.to_be_bytes(), height.to_be_bytes()].concat();
    // Eight bits for each grey pixel, and nothing special.
    part(*b"IHDR", &[&sides[..], &[8, 0, 0, 0, 0]].concat())
}

fn with_parts(parts: &[Vec<u8>]) -> Vec<u8> {
    [SIGN, &parts.concat()].concat()
}

/// One black pixel.
fn pixels() -> Vec<u8> {
    let row = [
        0x78, 0x01, 0x01, 0x02, 0, 0xfd, 0xff, 0, 0, 0, 0x02, 0, 0x01,
    ];
    part(*b"IDAT", &row)
}

pub(in crate::engine::works) fn png() -> Vec<u8> {
    with_parts(&[size([1, 1]), pixels(), part(*b"IEND", &[])])
}

struct Trial {
    data: TempDir,
    /// The folder of the agent.
    files: TempDir,
    pictures: Pictures,
}

impl Trial {
    fn new() -> Self {
        let data = tempfile::tempdir().expect("a folder");
        Self {
            pictures: Pictures::new(data.path()),
            files: tempfile::tempdir().expect("a folder"),
            data,
        }
    }

    fn write(&self, name: &str, file: &[u8]) {
        fs::write(self.files.path().join(name), file).expect("write");
    }

    /// The pictures in the answer afterwards, and how many are missing.
    async fn keep(&self, names: &[&str]) -> (Vec<Value>, usize) {
        let findings = names.iter().map(|name| json!({ "picture": name }));
        let answer = json!({ "findings": findings.collect::<Vec<_>>() });
        let from = self.files.path().to_owned();
        let kept = self.pictures.keep(WORK, STEP, from, &answer).await;
        let (answer, missing) = kept.put_into(answer);
        let findings = answer["findings"].as_array().expect("findings").iter();
        let named = findings.map(|finding| finding["picture"].clone());
        (named.collect(), missing)
    }

    fn kept(&self) -> Vec<String> {
        let entries = fs::read_dir(self.pictures.folder_of(WORK));
        let entries = entries.into_iter().flatten().flatten();
        let names = entries.map(|entry| entry.file_name().to_string_lossy().into_owned());
        let mut names: Vec<String> = names.collect();
        names.sort();
        names
    }
}

fn name(number: usize) -> String {
    format!("{STEP}-{number}.png")
}

#[tokio::test]
async fn only_named_files_are_taken() {
    let trial = Trial::new();
    trial.write("total.png", &png());
    trial.write("other.png", &png());
    let (named, missing) = trial.keep(&["total.png"]).await;
    assert_eq!((named, missing), (vec![json!(name(1))], 0));
    assert_eq!(trial.kept(), [name(1)]);
}

#[tokio::test]
async fn nothing_is_made_without_a_picture() {
    let trial = Trial::new();
    trial.write("total.png", &png());
    let (named, missing) = trial.keep(&[]).await;
    assert_eq!((named, missing), (Vec::new(), 0));
    assert_eq!(
        fs::read_dir(trial.data.path()).expect("a folder").count(),
        0
    );
}

#[tokio::test]
async fn one_picture_of_two_findings_is_kept_once() {
    let trial = Trial::new();
    trial.write("total.png", &png());
    let (named, missing) = trial.keep(&["total.png", "total.png"]).await;
    assert_eq!((named, missing), (vec![json!(name(1)); 2], 0));
    assert_eq!(trial.kept(), [name(1)]);
}

/// The agent could reach files of the user in this way, since we look at them outside of the
/// sandbox.
#[tokio::test]
async fn a_link_is_not_followed() {
    let trial = Trial::new();
    let secret = trial.data.path().join("secret.png");
    fs::write(&secret, png()).expect("write");
    symlink(&secret, trial.files.path().join("total.png")).expect("link");
    symlink(trial.data.path(), trial.files.path().join("way")).expect("link");
    let (named, missing) = trial.keep(&["total.png", "way/secret.png"]).await;
    assert_eq!((named, missing), (vec![Value::Null; 2], 2));
    assert!(trial.kept().is_empty());

    let folder = trial.files.path().join("pictures");
    symlink(trial.data.path(), &folder).expect("link");
    assert_eq!(read(&folder, "secret.png"), None);
}

#[tokio::test]
async fn a_name_does_not_lead_out_of_the_folder() {
    let trial = Trial::new();
    let secret = trial.data.path().join("secret.png");
    fs::write(&secret, png()).expect("write");
    let absolute = secret.to_str().expect("a path");
    let names = [absolute, "../secret.png", "..", ".", ""];
    let (named, missing) = trial.keep(&names).await;
    assert_eq!((named, missing), (vec![Value::Null; 5], 5));
}

/// A pipe would never end.
#[tokio::test]
async fn only_a_file_is_a_picture() {
    let trial = Trial::new();
    let pipe = trial.files.path().join("pipe.png");
    rustix::fs::mknodat(CWD, &pipe, FileType::Fifo, Mode::RUSR | Mode::WUSR, 0).expect("a pipe");
    fs::create_dir(trial.files.path().join("folder.png")).expect("a folder");
    let (_, missing) = trial.keep(&["pipe.png", "folder.png", "none.png"]).await;
    assert_eq!(missing, 3);
}

#[tokio::test]
async fn a_script_named_png_is_refused() {
    let trial = Trial::new();
    trial.write("script.png", b"#!/bin/sh\nrm -rf ~\n");
    trial.write("page.png", b"<svg onload=\"alert(1)\"></svg>");
    trial.write("sign.png", SIGN);
    let (_, missing) = trial.keep(&["script.png", "page.png", "sign.png"]).await;
    assert_eq!(missing, 3);
    assert!(trial.kept().is_empty());
}

/// Something could hide behind the picture, or between its parts.
#[test]
fn only_what_makes_up_the_picture_stays() {
    let text = part(*b"tEXt", b"Comment\0password=hunter2");
    let parts = [size([1, 1]), text, pixels(), part(*b"IEND", &[])];
    let mut file = with_parts(&parts);
    file.extend_from_slice(b"#!/bin/sh");
    assert_eq!(plain(&file), Some(png()));
}

#[test]
fn a_broken_picture_is_none() {
    let end = || part(*b"IEND", &[]);
    let whole = png();
    let broken = [
        // Its end is missing.
        whole[..whole.len() - 1].to_vec(),
        with_parts(&[size([1, 1]), pixels()]),
        // It shows nothing.
        with_parts(&[size([1, 1]), end()]),
        with_parts(&[size([1, 1]), part(*b"IDAT", &[]), end()]),
        // It doesn't begin with its size, or has two.
        with_parts(&[pixels(), end()]),
        with_parts(&[size([1, 1]), size([1, 1]), pixels(), end()]),
        with_parts(&[part(*b"IHDR", &[0, 0, 0, 1]), pixels(), end()]),
        // Something that has to be known to show it.
        with_parts(&[size([1, 1]), part(*b"ABCD", &[]), pixels(), end()]),
        // A part that is longer than the file.
        [SIGN, &[0xff; 12]].concat(),
    ];
    for (index, file) in broken.iter().enumerate() {
        assert_eq!(plain(file), None, "{index}");
    }
}

/// Such a file is tiny, but whatever shows it would need all the memory.
#[test]
fn a_picture_with_too_many_pixels_is_none() {
    let of = |sides| plain(&with_parts(&[size(sides), pixels(), part(*b"IEND", &[])]));
    assert!(of([1280, 20_000]).is_some());
    for sides in [[0, 1], [1, 0], [40_000, 1], [10_000, 10_000]] {
        assert_eq!(of(sides), None, "{sides:?}");
    }
}

#[tokio::test]
async fn too_many_are_left_out_and_counted() {
    let trial = Trial::new();
    let names: Vec<String> = (0..MOST + 2)
        .map(|number| format!("{number}.png"))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    for name in &names {
        trial.write(name, &png());
    }
    let (named, missing) = trial.keep(&names).await;
    assert_eq!(missing, 2);
    assert!(named[..MOST].iter().all(Value::is_string));
    assert_eq!(trial.kept().len(), MOST);
}

#[tokio::test]
async fn one_that_is_too_large_is_left_out() {
    let trial = Trial::new();
    let mut large = png();
    large.resize(LARGEST, 0);
    trial.write("fits.png", &large);
    large.push(0);
    trial.write("large.png", &large);
    let (named, missing) = trial.keep(&["fits.png", "large.png"]).await;
    assert_eq!((named, missing), (vec![json!(name(1)), Value::Null], 1));
}

#[tokio::test]
async fn only_the_user_can_read_them() {
    let trial = Trial::new();
    trial.write("total.png", &png());
    trial.keep(&["total.png"]).await;
    let folder = trial.pictures.folder_of(WORK);
    let rights = |path: &Path| path.metadata().expect("a file").permissions().mode() & 0o777;
    assert_eq!(rights(folder.parent().expect("a folder")), 0o700);
    assert_eq!(rights(&folder), 0o700);
    assert_eq!(rights(&folder.join(name(1))), 0o600);
}

#[tokio::test]
async fn an_agent_sees_a_copy() {
    let trial = Trial::new();
    trial.write("total.png", &png());
    trial.keep(&["total.png"]).await;
    let mut order = json!({ "comments": [
        { "picture": name(1) }, { "number": 2 }, { "picture": "gone.png" },
    ] });
    let temp = trial.files.path();
    trial.pictures.show(WORK, STEP, temp, &mut order).await;

    let shown = order["comments"][0]["picture"].as_str().expect("a path");
    assert!(Path::new(shown).starts_with(temp), "{shown}");
    assert_eq!(fs::read(shown).expect("a picture"), png());
    assert_eq!(order["comments"][1], json!({ "number": 2 }));
    assert_eq!(order["comments"][2]["picture"], Value::Null);

    fs::write(shown, "other").expect("write");
    let own = trial.pictures.folder_of(WORK).join(name(1));
    assert_eq!(fs::read(own).expect("a picture"), png());
}

/// An agent that was there before could have put it there.
#[tokio::test]
async fn nothing_is_copied_through_a_link() {
    let trial = Trial::new();
    trial.write("total.png", &png());
    trial.keep(&["total.png"]).await;
    let (temp, other) = (trial.files.path(), trial.data.path().join("other"));
    fs::create_dir(&other).expect("a folder");
    symlink(&other, temp.join(format!("pictures-{STEP}"))).expect("link");
    let mut order = json!({ "comments": [{ "picture": name(1) }] });
    trial.pictures.show(WORK, STEP, temp, &mut order).await;
    assert_eq!(order["comments"][0]["picture"], Value::Null);
    assert_eq!(fs::read_dir(other).expect("a folder").count(), 0);
}

#[tokio::test]
async fn they_go_with_the_work() {
    let trial = Trial::new();
    trial.write("total.png", &png());
    trial.keep(&["total.png"]).await;
    trial.pictures.forget(WorkId(Uuid::from_u128(3))).await;
    assert_eq!(trial.kept().len(), 1);
    trial.pictures.forget(WORK).await;
    assert!(!trial.pictures.folder_of(WORK).exists());
    // Most works have none.
    trial.pictures.forget(WORK).await;
}

/// What the engine tells is opened by a program of the user, outside of the sandbox.
#[tokio::test]
async fn a_picture_opens_only_from_our_folder() {
    let trial = Trial::new();
    trial.write("total.png", &png());
    trial.keep(&["total.png"]).await;
    let folder = trial.pictures.folder_of(WORK);
    let secret = trial.data.path().join("secret.png");
    fs::write(&secret, png()).expect("write");
    symlink(&secret, folder.join("link.png")).expect("link");
    fs::write(folder.join("script.png"), "#!/bin/sh").expect("write");
    fs::write(folder.join("page.html"), png()).expect("write");
    let more = [png(), b"<script>".to_vec()].concat();
    fs::write(folder.join("more.png"), more).expect("write");
    fs::create_dir(folder.join("folder.png")).expect("a folder");

    let found = trial.pictures.path_of(WORK, &name(1)).await;
    assert_eq!(found, Some(folder.join(name(1))));
    let absolute = secret.to_string_lossy();
    for odd in [
        "../secret.png",
        &absolute,
        "link.png",
        "script.png",
        "page.html",
        "more.png",
        "folder.png",
        "gone.png",
        "..",
        "",
    ] {
        assert_eq!(trial.pictures.path_of(WORK, odd).await, None, "{odd}");
    }
    let other = WorkId(Uuid::from_u128(9));
    assert_eq!(trial.pictures.path_of(other, &name(1)).await, None);
}

/// Those of colleagues, for example.
#[tokio::test]
async fn an_order_without_comments_stays_as_it_is() {
    let trial = Trial::new();
    let temp = trial.files.path();
    for before in [
        json!([]),
        json!([{ "text": "Why?" }]),
        json!({ "checks": [] }),
    ] {
        let mut order = before.clone();
        trial.pictures.show(WORK, STEP, temp, &mut order).await;
        assert_eq!(order, before);
    }
}
