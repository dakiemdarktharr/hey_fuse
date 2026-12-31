use std::io::Cursor;
use std::thread;

use fuse_contracts::FuseSettings;
use image::{ImageFormat, ImageReader};

use super::*;
use crate::settings_file::SettingsFile;
use crate::testing::TempFolder;

type Reports = Arc<Mutex<Vec<(String, String)>>>;

fn capture_with(settings: Arc<dyn SettingsStore>) -> (DesktopCapture, Reports) {
    let reports = Reports::default();
    let list = reports.clone();
    let capture = DesktopCapture::new(
        settings,
        Arc::new(move |fail| {
            let Fail::Because { message, detail } = fail else { panic!("{fail:?}") };
            list.lock().unwrap().push((message, detail));
        }),
    );
    (capture, reports)
}

/// Left half red, right half blue.
fn red_and_blue(width: i32, height: i32) -> Vec<u8> {
    (0..width * height).flat_map(|i| if i % width < width / 2 { [0, 0, 255, 0] } else { [255, 0, 0, 0] }).collect()
}

#[test]
fn png_has_the_promised_size_and_the_right_pixels() {
    for (size, target) in [((300, 200), (300, 200)), ((300, 200), (151, 101)), ((2880, 1800), (2576, 1610))] {
        let png = pixels::encode_png(&red_and_blue(size.0, size.1), size, target).unwrap();
        let picture = ImageReader::with_format(Cursor::new(&png[..]), ImageFormat::Png).decode().unwrap().into_rgb8();
        assert_eq!((picture.width() as i32, picture.height() as i32), target);
        let middle = target.1 as u32 / 2;
        assert_eq!(picture.get_pixel(10, middle).0, [255, 0, 0]);
        assert_eq!(picture.get_pixel(target.0 as u32 - 10, middle).0, [0, 0, 255]);
    }
}

#[test]
fn scaling_gives_the_exact_size_for_common_monitors() {
    let monitors = [
        (2560, 1600),
        (2880, 1620),
        (2880, 1800),
        (3000, 2000),
        (3072, 1920),
        (3200, 2000),
        (3440, 1440),
        (3456, 2160),
        (3840, 1600),
        (3840, 2160),
        (3840, 2400),
        (5120, 1440),
        (5120, 2880),
        (2160, 3840),
    ];
    for (width, height) in monitors {
        let target = image_sizing::fit(width, height);
        let png = pixels::encode_png(&vec![0; (width * height * 4) as usize], (width, height), target).unwrap();
        let written = ImageReader::with_format(Cursor::new(&png[..]), ImageFormat::Png).into_dimensions().unwrap();
        assert_eq!(written, (target.0 as u32, target.1 as u32), "{width}x{height}");
    }
}

#[test]
fn pixels_that_do_not_fill_the_size_are_refused() {
    assert!(pixels::encode_png(&[0; 16], (100, 100), (100, 100)).is_err());
}

#[test]
fn regions_are_cut_to_the_desktop() {
    let desktop = PixelRect::new(-1920, 0, 3840, 1200);
    assert_eq!(clip(PixelRect::new(-2000, -50, 180, 100), desktop), Ok(PixelRect::new(-1920, 0, 100, 50)));
    assert!(clip(PixelRect::new(5000, 0, 10, 10), desktop).is_err());
    assert!(clip(PixelRect::new(0, 0, 0, 10), desktop).is_err());
}

#[test]
fn screenshots_are_saved_only_when_the_user_turned_it_on() {
    let folder = TempFolder::new();
    let settings = Arc::new(SettingsFile::open(folder.file("settings.json")));
    let shots = folder.file("shots");
    let (capture, _) = capture_with(settings.clone());

    let off = FuseSettings { screenshot_folder: Some(shots.clone()), ..FuseSettings::default() };
    settings.save(off.clone()).unwrap();
    capture.save_if_enabled(&[1, 2, 3]);
    assert!(!shots.exists());

    settings.save(FuseSettings { save_screenshots: true, ..off }).unwrap();
    capture.save_if_enabled(&[1, 2, 3]);
    let saved: Vec<_> = fs::read_dir(&shots).unwrap().map(|e| e.unwrap().path()).collect();
    let [saved] = &saved[..] else { panic!("{saved:?}") };
    assert_eq!(fs::read(saved).unwrap(), [1, 2, 3]);
}

#[test]
fn a_copy_that_cannot_be_saved_is_reported_once_and_fails_nothing() {
    let folder = TempFolder::new();
    let settings = Arc::new(SettingsFile::open(folder.file("settings.json")));
    let (capture, reports) = capture_with(settings.clone());
    let save_to = |place: &str| {
        let changed = FuseSettings { save_screenshots: true, screenshot_folder: Some(folder.file(place)), ..FuseSettings::default() };
        settings.save(changed).unwrap();
    };

    // A file where the folder should be.
    save_to("settings.json");
    capture.save_if_enabled(&[1]);
    capture.save_if_enabled(&[1]);
    {
        let reports = reports.lock().unwrap();
        let [(message, detail)] = &reports[..] else { panic!("{reports:?}") };
        let start = format!("Could not save the screenshot to {}: ", folder.file("settings.json").display());
        // True in both editions: the launch edition has no question and sends nothing.
        assert!(message.starts_with(&start) && message.ends_with(". Fuse goes on without the copy."), "{message}");
        assert!(!message.contains("os error") && detail.contains("os error"), "{message} / {detail}");
    }

    // Once saving works again, the next failure is news.
    save_to("shots");
    capture.save_if_enabled(&[1]);
    save_to("settings.json");
    capture.save_if_enabled(&[1]);
    assert_eq!(reports.lock().unwrap().len(), 2);
}

#[test]
fn captures_take_turns_and_a_cancelled_one_stops_waiting() {
    let turn = Turn::default();
    let first = turn.wait(&Cancel::new()).unwrap();
    let cancel = Cancel::new();
    thread::scope(|scope| {
        let waiting = scope.spawn(|| turn.wait(&cancel).is_err());
        thread::sleep(Duration::from_millis(30));
        assert!(!waiting.is_finished());
        cancel.cancel();
        assert!(waiting.join().unwrap());

        let next = scope.spawn(|| turn.wait(&Cancel::new()).is_ok());
        drop(first);
        assert!(next.join().unwrap());
    });
    assert!(turn.wait(&cancel).is_err());
    assert!(turn.wait(&Cancel::new()).is_ok());
}
