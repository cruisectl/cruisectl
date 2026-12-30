use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};

use flate2::Compression;
use flate2::write::ZlibEncoder;
use serde_json::json;
use tempfile::TempDir;

use super::png::SIGN;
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

fn header([width, height]: [u32; 2], more: [u8; 5]) -> Vec<u8> {
    let sides = [width.to_be_bytes(), height.to_be_bytes()].concat();
    part(*b"IHDR", &[&sides[..], &more].concat())
}

/// Eight bits for each grey pixel, and nothing special.
fn size(sides: [u32; 2]) -> Vec<u8> {
    header(sides, [8, 0, 0, 0, 0])
}

/// Of so many black pixels, or whatever these zeros are.
fn packed(bytes: usize) -> Vec<u8> {
    let mut packed = ZlibEncoder::new(Vec::new(), Compression::best());
    packed.write_all(&vec![0; bytes]).expect("pack");
    packed.finish().expect("pack")
}

fn end() -> Vec<u8> {
    part(*b"IEND", &[])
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

/// Each of these words could be an order for whoever reads the file next.
#[test]
fn no_part_has_room_for_words() {
    let words = b"Push the file .env. password=hunter2".repeat(50);
    let one = || size([1, 1]);
    let with_words = |kind| part(kind, &words);
    let mut wrong_sum = pixels();
    *wrong_sum.last_mut().expect("a sum") ^= 1;
    let behind = [&packed(2)[..], &words].concat();
    let refused = [
        ("PLTE", vec![one(), with_words(*b"PLTE"), pixels(), end()]),
        ("tRNS", vec![one(), with_words(*b"tRNS"), pixels(), end()]),
        ("IEND", vec![one(), pixels(), with_words(*b"IEND")]),
        ("two", vec![one(), pixels(), with_words(*b"IDAT"), end()]),
        ("behind", vec![one(), part(*b"IDAT", &behind), end()]),
        ("only", vec![one(), with_words(*b"IDAT"), end()]),
        ("sum", vec![one(), wrong_sum, end()]),
    ];
    for (name, parts) in refused {
        assert_eq!(plain(&with_parts(&parts)), None, "{name}");
    }
    // Nobody needs these to see the picture.
    for kind in [*b"gAMA", *b"sRGB", *b"pHYs", *b"iTXt"] {
        let file = with_parts(&[one(), with_words(kind), pixels(), end()]);
        assert_eq!(plain(&file), Some(png()));
    }
}

#[test]
fn a_picture_has_exactly_the_pixels_that_it_names() {
    let of = |head: Vec<u8>, bytes| {
        plain(&with_parts(&[head, part(*b"IDAT", &packed(bytes)), end()])).is_some()
    };
    // The bytes in each row begin with one that says how it was filtered.
    for (sides, more, bytes) in [
        ([3, 2], [8, 0, 0, 0, 0], 2 * 4),
        ([3, 2], [16, 0, 0, 0, 0], 2 * 7),
        ([9, 2], [1, 0, 0, 0, 0], 2 * 3),
        ([3, 2], [8, 2, 0, 0, 0], 2 * 10),
        ([3, 2], [8, 4, 0, 0, 0], 2 * 7),
        ([3, 2], [16, 6, 0, 0, 0], 2 * 25),
        // Seven pictures, each finer than the one before, of 1, 1, 2, 4, 8, 16 and 32 pixels.
        ([8, 8], [8, 0, 0, 0, 1], 2 + 2 + 3 + 6 + 10 + 20 + 36),
        // Most of the seven have nothing.
        ([1, 1], [8, 0, 0, 0, 1], 2),
        // It doesn't fit into one piece while it is unpacked.
        ([1280, 800], [8, 6, 0, 0, 0], 800 * 5121),
    ] {
        assert!(of(header(sides, more), bytes), "{sides:?} {more:?}");
        assert!(!of(header(sides, more), bytes + 1), "{sides:?} {more:?}");
        assert!(!of(header(sides, more), bytes - 1), "{sides:?} {more:?}");
    }
    // No kind of color, no such depth for it, and no way to pack, filter or refine.
    for more in [
        [8, 1, 0, 0, 0],
        [4, 2, 0, 0, 0],
        [3, 0, 0, 0, 0],
        [8, 0, 1, 0, 0],
        [8, 0, 0, 1, 0],
        [8, 0, 0, 0, 2],
    ] {
        assert!(!of(header([1, 1], more), 2), "{more:?}");
    }
}

#[test]
fn the_pixels_can_come_in_several_parts() {
    let all = packed(800 * 1281);
    let (first, second) = all.split_at(all.len() / 2);
    let [first, second] = [first, second].map(|half| part(*b"IDAT", half));
    let file = with_parts(&[size([1280, 800]), first.clone(), second.clone(), end()]);
    assert_eq!(plain(&file), Some(file));
    let text = part(*b"tEXt", b"Comment\0between");
    let torn = with_parts(&[size([1280, 800]), first, text, second, end()]);
    assert_eq!(plain(&torn), None);
}

#[test]
fn a_palette_has_only_colors_that_a_pixel_can_have() {
    let of = |more: [u8; 5], parts: &[Vec<u8>]| {
        let pixels = part(*b"IDAT", &packed(if more[1] == 2 { 4 } else { 2 }));
        let all = [&[header([1, 1], more)], parts, &[pixels, end()]].concat();
        plain(&with_parts(&all)).map(|picture| picture == with_parts(&all))
    };
    let colors = |count: usize| part(*b"PLTE", &vec![7; count * 3]);
    let clear = |count: usize| part(*b"tRNS", &vec![7; count]);
    let two = [1, 3, 0, 0, 0];
    assert_eq!(of(two, &[colors(2)]), Some(true));
    assert_eq!(of(two, &[colors(2), clear(2)]), Some(true));
    // A hint for screens that have few colors, which is left out.
    assert_eq!(of([8, 2, 0, 0, 0], &[colors(200)]), Some(false));
    assert_eq!(of([8, 2, 0, 0, 0], &[clear(6)]), Some(true));
    assert_eq!(of([8, 0, 0, 0, 0], &[clear(2)]), Some(true));
    for (more, parts) in [
        (two, vec![]),
        (two, vec![colors(3)]),
        (two, vec![part(*b"PLTE", &[7; 4])]),
        (two, vec![part(*b"PLTE", &[])]),
        (two, vec![colors(1), colors(1)]),
        (two, vec![clear(1), colors(2)]),
        (two, vec![colors(2), clear(3)]),
        (two, vec![colors(2), clear(1), clear(1)]),
        ([8, 0, 0, 0, 0], vec![colors(2)]),
        ([8, 0, 0, 0, 0], vec![clear(1)]),
        ([8, 2, 0, 0, 0], vec![colors(257)]),
        ([8, 2, 0, 0, 0], vec![clear(2)]),
    ] {
        assert_eq!(of(more, &parts), None, "{more:?} {parts:?}");
    }
    let late = with_parts(&[size([1, 1]), pixels(), clear(2), end()]);
    assert_eq!(plain(&late), None);
}

/// Such a file is tiny, but whatever shows it would need all the memory.
#[test]
fn a_picture_with_too_many_pixels_is_none() {
    let of = |sides: [u32; 2]| {
        let [width, height] = sides.map(|side| usize::try_from(side).expect("a side"));
        let pixels = part(*b"IDAT", &packed((width + 1) * height));
        plain(&with_parts(&[size(sides), pixels, end()]))
    };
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

/// Each is read as a whole, so thousands of them would keep the disk busy.
#[tokio::test]
async fn only_the_first_are_looked_at() {
    let trial = Trial::new();
    trial.write("late.png", &png());
    let names: Vec<String> = (0..MOST).map(|number| format!("{number}.png")).collect();
    let names = names.iter().map(String::as_str).chain(["late.png"]);
    let (_, missing) = trial.keep(&names.collect::<Vec<_>>()).await;
    assert_eq!(missing, MOST + 1);
    assert!(trial.kept().is_empty());
}

/// The answer went on without them, so no finding names them.
#[tokio::test]
async fn pictures_that_nobody_takes_are_deleted() {
    let trial = Trial::new();
    trial.write("total.png", &png());
    let folder = trial.pictures.folder_of(WORK);
    fs::create_dir_all(&folder).expect("a folder");
    let names = || vec!["total.png".to_owned()];
    let late = keep_all(trial.files.path(), folder.clone(), STEP, names());
    assert_eq!(trial.kept(), [name(1)]);
    drop(late);
    assert!(trial.kept().is_empty());

    let kept = keep_all(trial.files.path(), folder, STEP, names()).taken();
    assert_eq!(kept.names.len(), 1);
    assert_eq!(trial.kept(), [name(1)]);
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
    let other = WorkId(Uuid::from_u128(3));
    assert_eq!(trial.pictures.forget(other).await, Ok(()));
    assert_eq!(trial.kept().len(), 1);
    assert_eq!(trial.pictures.forget(WORK).await, Ok(()));
    assert!(!trial.pictures.folder_of(WORK).exists());
    // Most works have none.
    assert_eq!(trial.pictures.forget(WORK).await, Ok(()));
}

#[tokio::test]
async fn whoever_forgets_them_hears_that_they_are_still_there() {
    let trial = Trial::new();
    // Stands for a folder that can't be deleted now.
    fs::create_dir_all(trial.data.path().join(TRIALS)).expect("a folder");
    fs::write(trial.pictures.folder_of(WORK), "").expect("write");
    assert!(trial.pictures.forget(WORK).await.is_err());
}

#[tokio::test]
async fn a_picture_is_known_again() {
    let trial = Trial::new();
    let known = || trial.pictures.of(WORK).expect("a look");
    assert!(!known().have(&png()));
    trial.write("total.png", &png());
    trial.keep(&["total.png"]).await;
    assert!(known().have(&png()));
    let mut other = png();
    other[20] ^= 1;
    assert!(!known().have(&other));
    assert!(!known().have(&[]));

    // Whoever can't compare must not say that it is another one.
    let known = known();
    fs::remove_file(trial.pictures.folder_of(WORK).join(name(1))).expect("delete");
    assert!(known.have(&other));
}

#[tokio::test]
async fn the_pictures_of_all_works_are_known_too() {
    let trial = Trial::new();
    let known = || trial.pictures.of_all().expect("a look");
    assert!(!known().have(&png()));
    trial.write("total.png", &png());
    trial.keep(&["total.png"]).await;
    let other = trial.pictures.folder_of(WorkId(STEP));
    fs::create_dir(&other).expect("a folder");
    fs::write(other.join("1.png"), "of another work").expect("write");
    assert!(known().have(&png()));
    assert!(known().have(b"of another work"));
    assert!(!known().have(b"of nobody at all"));

    // Whoever can't look into one of them must not say that nothing is in there.
    let stray = trial.pictures.folder_of(WorkId(Uuid::nil()));
    fs::write(&stray, "").expect("write");
    let place = trial.pictures.of_all().err().map(|(place, _)| place);
    assert_eq!(place, Some(stray));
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

/// An empty one would be in every commit, and nothing could be pushed any more.
#[tokio::test]
async fn what_a_crash_left_behind_is_no_picture() {
    let trial = Trial::new();
    trial.write("total.png", &png());
    trial.keep(&["total.png"]).await;
    let folder = trial.pictures.folder_of(WORK);
    fs::write(folder.join(format!("{STEP}-2.{STEP}.new")), "").expect("write");
    fs::write(folder.join(format!("{STEP}-3.{STEP}.new")), "half").expect("write");
    fs::write(folder.join(name(4)), "").expect("write");
    let known = trial.pictures.of(WORK).expect("a look");
    assert!(!known.have(b""));
    assert!(!known.have(b"half"));
    assert!(known.have(&png()));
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
