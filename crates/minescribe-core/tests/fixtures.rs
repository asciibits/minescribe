use std::fs;
use std::path::PathBuf;

use minescribe_core::MineScribeError;
use minescribe_core::detect::{BoardStyle, analyze_image, detect_board};
use minescribe_core::image::{DynamicImage, Rgb, RgbImage};

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

#[test]
fn detects_expected_styles_and_dimensions() {
    let cases = [
        ("calssic_1.png", BoardStyle::ClassicLight, 30, 16),
        ("classic_4.png", BoardStyle::ClassicLight, 30, 16),
        ("local.png", BoardStyle::ClassicDark, 30, 16),
        ("mso_dark_1.webp", BoardStyle::ClassicDark, 16, 16),
        ("mso_dark_hint.png", BoardStyle::ClassicDark, 30, 20),
        (
            "mso_dark_missing_right_edge.webp",
            BoardStyle::ClassicDark,
            13,
            16,
        ),
        ("large_mso_dark.png", BoardStyle::ClassicDark, 60, 46),
        ("win95_browser_7.png", BoardStyle::ClassicLight, 16, 16),
        ("mso_light_all.png", BoardStyle::ClassicLight, 9, 9),
        ("mso_light_full.webp", BoardStyle::ClassicLight, 30, 16),
        ("mso_light_replay.png", BoardStyle::ClassicLight, 16, 16),
        (
            "classic_dark_rounded_gradient.png",
            BoardStyle::ClassicDark,
            46,
            21,
        ),
        (
            "classic_dark_tinted_mono_flags.jpeg",
            BoardStyle::ClassicDark,
            10,
            14,
        ),
        ("mso_dark_all.png", BoardStyle::ClassicDark, 9, 9),
        ("asciibits_light_all.png", BoardStyle::ClassicLight, 9, 9),
        ("asciibits_dark_all.png", BoardStyle::ClassicDark, 9, 9),
        ("google_1.webp", BoardStyle::Google, 13, 27),
        ("random_1.png", BoardStyle::ClassicLight, 14, 14),
        ("random_2.jpeg", BoardStyle::ClassicLight, 14, 30),
        ("random_dark_1.webp", BoardStyle::ClassicDark, 13, 24),
        ("random_dark_2.webp", BoardStyle::ClassicDark, 20, 20),
        ("clean_1.jpeg", BoardStyle::CleanOne, 18, 31),
        ("clean_2.webp", BoardStyle::CleanOne, 18, 32),
        ("clean_4.jpeg", BoardStyle::CleanOne, 20, 23),
        ("clean_zoom_green.jpeg", BoardStyle::CleanOne, 12, 21),
        (
            "synth_classic_light_all.png",
            BoardStyle::ClassicLight,
            10,
            9,
        ),
        ("synth_classic_dark_all.png", BoardStyle::ClassicDark, 10, 9),
    ];

    for (name, expected_style, expected_w, expected_h) in cases {
        let img = image::open(fixture_path(name)).expect("open fixture");
        let debug = analyze_image(&img);
        assert_eq!(
            debug.style,
            Some(expected_style),
            "style mismatch for {name}"
        );
        let board = detect_board(&img).expect("detect board");
        assert_eq!(
            (board.width(), board.height()),
            (expected_w, expected_h),
            "dimension mismatch for {name}"
        );
    }
}

#[test]
fn matches_golden_ascii_outputs() {
    let cases = [
        ("calssic_1.png", "calssic_1.txt"),
        ("classic_4.png", "classic_4.txt"),
        ("local.png", "local.txt"),
        ("google_1.webp", "google_1.txt"),
        ("mso_dark_1.webp", "mso_dark_1.txt"),
        ("mso_dark_hint.png", "mso_dark_hint.txt"),
        (
            "mso_dark_missing_right_edge.webp",
            "mso_dark_missing_right_edge.txt",
        ),
        ("large_mso_dark.png", "large_mso_dark.txt"),
        ("win95_browser_7.png", "win95_browser_7.txt"),
        ("mso_light_all.png", "mso_light_all.txt"),
        ("mso_light_full.webp", "mso_light_full.txt"),
        ("mso_light_replay.png", "mso_light_replay.txt"),
        (
            "classic_dark_rounded_gradient.png",
            "classic_dark_rounded_gradient.txt",
        ),
        (
            "classic_dark_tinted_mono_flags.jpeg",
            "classic_dark_tinted_mono_flags.txt",
        ),
        ("mso_dark_all.png", "mso_dark_all.txt"),
        ("asciibits_light_all.png", "asciibits_light_all.txt"),
        ("asciibits_dark_all.png", "asciibits_dark_all.txt"),
        ("random_1.png", "random_1.txt"),
        ("random_2.jpeg", "random_2.txt"),
        ("random_dark_1.webp", "random_dark_1.txt"),
        ("random_dark_2.webp", "random_dark_2.txt"),
        ("clean_1.jpeg", "clean_1.txt"),
        ("clean_2.webp", "clean_2.txt"),
        ("clean_4.jpeg", "clean_4.txt"),
        ("clean_zoom_green.jpeg", "clean_zoom_green.txt"),
        ("synth_classic_light_all.png", "synth_classic_light_all.txt"),
        ("synth_classic_dark_all.png", "synth_classic_dark_all.txt"),
    ];

    for (img_name, golden_name) in cases {
        let img = image::open(fixture_path(img_name)).expect("open fixture");
        let board = detect_board(&img).expect("detect board");
        let expected = fs::read_to_string(fixture_path(golden_name)).expect("read golden file");
        assert_eq!(
            board.to_string(),
            expected.trim_end_matches('\n'),
            "ASCII mismatch for {img_name}"
        );
    }
}

#[test]
fn detects_expected_mine_counts() {
    let cases = [
        ("calssic_1.png", Some(4)),
        ("classic_4.png", Some(7)),
        ("local.png", Some(99)),
        ("asciibits_light_all.png", Some(10)),
        ("asciibits_dark_all.png", Some(10)),
        ("mso_dark_1.webp", Some(1)),
        ("mso_dark_all.png", Some(10)),
        ("mso_dark_hint.png", Some(7)),
        ("mso_dark_missing_right_edge.webp", Some(4)),
        ("large_mso_dark.png", Some(159)),
        ("mso_light_all.png", Some(10)),
        ("mso_light_full.webp", Some(8)),
        ("mso_light_replay.png", Some(0)),
        ("classic_dark_tinted_mono_flags.jpeg", None),
        ("win95_browser_7.png", Some(0)),
        ("random_1.png", Some(1)),
        ("random_2.jpeg", Some(3)),
        ("random_dark_1.webp", Some(3)),
        ("random_dark_2.webp", Some(18)),
        ("google_1.webp", Some(3)),
        ("clean_1.jpeg", Some(0)),
        ("clean_2.webp", Some(46)),
        ("clean_zoom_green.jpeg", Some(112)),
        // Cropped / synthetic fixtures with no visible counter header.
        ("clean_4.jpeg", None),
        ("synth_classic_light_all.png", None),
        ("synth_classic_dark_all.png", None),
    ];

    for (name, expected_count) in cases {
        let img = image::open(fixture_path(name)).expect("open fixture");
        let parsed = minescribe_core::parse_image(&img).expect("parse image");
        assert_eq!(
            parsed.mine_count, expected_count,
            "mine_count mismatch for {name}"
        );
    }
}

#[test]
fn returns_board_not_found_for_non_board_images() {
    let solid = DynamicImage::ImageRgb8(RgbImage::from_pixel(240, 240, Rgb([42, 42, 42])));
    assert!(matches!(
        detect_board(&solid),
        Err(MineScribeError::BoardNotFound)
    ));

    let tiny = DynamicImage::ImageRgb8(RgbImage::from_pixel(10, 10, Rgb([255, 255, 255])));
    assert!(matches!(
        detect_board(&tiny),
        Err(MineScribeError::BoardNotFound)
    ));

    // Deterministic pseudo-random noise image (no periodic grid or digits).
    let mut state: u32 = 0x1234_5678;
    let mut next_u8 = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state & 0xFF) as u8
    };
    let noise = DynamicImage::ImageRgb8(RgbImage::from_fn(180, 180, |_, _| {
        Rgb([next_u8(), next_u8(), next_u8()])
    }));
    assert!(matches!(
        detect_board(&noise),
        Err(MineScribeError::BoardNotFound)
    ));
}
