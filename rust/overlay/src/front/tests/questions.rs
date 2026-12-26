//! What Fuse asks, and the box the user types in.

use super::*;
use crate::panels::ask_fan::AskFan;
use crate::panels::commands::tests::some;

type Ask<T> = fn(&Desk, Done<T>) -> u64;

#[track_caller]
fn takes_dismissal_as<T: PartialEq + std::fmt::Debug + 'static>(name: &str, ask: Ask<T>, dismissed: T) {
    let desk = Desk::new(name);
    for close in [Desk::esc, |desk: &Desk| desk.press("Close")] {
        let (asked, done) = Asked::new();
        ask(&desk, done);
        // On the island a click on Tia is a click on the question, so it answers nothing.
        assert!(!desk.is_clear() && asked.is_open());
        close(&desk);
        assert_eq!(asked.answer(), dismissed);
        assert!(desk.is_clear());
    }
    let (asked, done) = Asked::new();
    let number = ask(&desk, done);
    desk.front.call_off(number + 1);
    assert!(asked.is_open());
    desk.front.call_off(number);
    assert!(asked.is_called_off() && desk.is_clear());
    assert!(desk.log().is_empty());
}

#[test]
fn every_question_takes_dismissal_as_no() {
    takes_dismissal_as("no-plan", |desk, done| desk.front.confirm_plan(&a_plan(), done), false);
    takes_dismissal_as("no-search", |desk, done| desk.front.confirm_search("câu tìm", done), SearchPermission::Deny);
    let image = |desk: &Desk, done| desk.front.show_image(&GeneratedImage { png: photo(320, 200).into(), cost_usd: None }, done);
    takes_dismissal_as("no-image", image, ImageChoice::Discard);
    takes_dismissal_as("no-picture", |desk, done| desk.front.confirm_picture(&picture_of(360, 220), "lời", done), false);
    takes_dismissal_as("no-confirm", |desk, done| desk.front.confirm("Chắc chưa?", done), false);
    takes_dismissal_as("no-text", |desk, done| desk.front.ask_for_text(done), None);
}

#[test]
fn answers_come_back_and_a_newer_question_dismisses_the_older() {
    let desk = Desk::new("answers");
    let (planned, done) = Asked::new();
    desk.front.confirm_plan(&a_plan(), done);
    let search = |query: &str| {
        let (asked, done) = Asked::new();
        desk.front.confirm_search(query, done);
        desk.settle();
        asked
    };
    let asked = search("poster **hội** `sách`");
    assert!(!planned.answer());
    desk.says("poster **hội** `sách`");
    // Each search is asked about: nothing here allows the next one too.
    let buttons: Vec<_> = desk.actions().iter().map(|id| read(&desk.find(id)).unwrap()).collect();
    assert_eq!(buttons, ["Search", "No"]);
    desk.press(&desk.actions()[0]);
    assert_eq!(asked.answer(), SearchPermission::Once);
    let asked = search("poster");
    desk.press("No");
    assert_eq!(asked.answer(), SearchPermission::Deny);

    let image = |png: Vec<u8>, cost_usd| {
        let (asked, done) = Asked::new();
        desk.front.show_image(&GeneratedImage { png: png.into(), cost_usd }, done);
        desk.settle();
        asked
    };
    let asked = image(photo(320, 200), Some(0.04));
    desk.says("$0.04");
    desk.press("TryAgain");
    assert_eq!(asked.answer(), ImageChoice::TryAgain);
    let asked = image(vec![1, 2, 3], None);
    desk.says("damaged");
    assert!(!desk.shows("UseImage"));
    desk.press("TryAgain");
    assert_eq!(asked.answer(), ImageChoice::TryAgain);
    let asked = image(photo(320, 200), None);
    desk.press("UseImage");
    assert_eq!(asked.answer(), ImageChoice::Use);

    let (planned, done) = Asked::new();
    desk.front.confirm_plan(&a_plan(), done);
    for step in a_plan().steps {
        desk.says(&step.description);
    }
    desk.says("Run 2 steps");
    desk.press("RunPlan");
    assert!(planned.answer());
}

#[test]
fn a_screen_picture_is_shown_whole_before_it_goes_to_another_company() {
    let desk = Desk::new("picture");
    let prompt = format!("Poster **tối giản** `x`\nẩn\u{200b}ở đây {} HẾT", "thêm chữ ".repeat(300));
    let ask = |picture: &Screenshot, prompt: &str| {
        let (asked, done) = Asked::new();
        desk.front.confirm_picture(picture, prompt, done);
        desk.settle();
        asked
    };
    let asked = ask(&picture_of(360, 220), &prompt);
    desk.says("ChatGPT");
    desk.says("Codex");
    assert!(desk.shows("PictureToSend"));
    let shown = said(&desk.find("PromptToSend")).unwrap();
    assert_eq!(shown.replace('\u{2423}', " ").trim_end(), prompt.replace('\n', "\u{21B5}").replace('\u{200b}', "\u{FFFD}").trim_end());
    // However long, the answers stay on the screen.
    let bounds = desk.sheet().bounds();
    for id in ["SendPicture", "No"] {
        let at = place(&desk.find(id));
        assert!(at.y >= 0.0 && at.y + at.h <= bounds.height as f64 && at.h > 10.0, "{at:?} in {bounds:?}");
    }
    desk.press("SendPicture");
    assert!(asked.answer());

    let asked = ask(&Screenshot { png: vec![1, 2, 3].into(), ..picture_of(360, 220) }, "lời");
    assert!(!desk.shows("SendPicture"));
    desk.says(get("PictureNotShown"));
    desk.esc();
    assert!(!asked.answer());
}

// ---- The text box

#[test]
fn the_text_box_sends_text_and_gives_the_keyboard_back() {
    let desk = Desk::new("box");
    let asked = desk.asks_text();
    let sheet = desk.sheet();
    assert!(sheet.is_active());
    desk.write("   ");
    assert!(desk.all().iter().all(|el| &*el.get_id() != "Send" || !el.is_enabled()));
    desk.write(" Làm chữ to hơn ");
    desk.press("Send");
    assert_eq!(asked.answer(), Some(TypedRequest { text: "Làm chữ to hơn".into(), files: vec![] }));
    assert!(!sheet.is_active());
}

#[test]
fn clicking_outside_closes_the_text_box_except_to_fetch_a_file() {
    let desk = Desk::new("outside");
    let asked = desk.asks_text();
    let sheet = desk.sheet();
    desk.stage.explorer.set(true);
    sheet.deactivate();
    desk.settle();
    assert!(asked.is_open());
    sheet.activate();
    desk.stage.explorer.set(false);
    sheet.deactivate();
    desk.settle();
    assert_eq!(asked.answer(), None);
}

#[test]
fn the_text_box_keeps_its_draft_until_it_is_sent() {
    let desk = Desk::new("draft");
    desk.asks_text();
    desk.write("Làm chữ to hơn");
    desk.sheet().deactivate();
    assert!(desk.is_clear());
    desk.asks_text();
    assert_eq!(desk.typed(), "Làm chữ to hơn");
    // Esc with words in the box closes it, the words stay.
    desk.esc();
    desk.asks_text();
    assert_eq!(desk.typed(), "Làm chữ to hơn");
    desk.press("Send");
    desk.asks_text();
    assert_eq!(desk.typed(), "");
}

#[test]
fn a_command_named_in_the_box_is_run_and_its_words_are_let_go() {
    let desk = Desk::new("command");
    desk.front.set_commands(some());
    let current = || AskFan { el: desk.find("AskFan") }.current().unwrap().id;
    let asked = desk.asks_text();
    assert_eq!(current(), "review");
    desk.write("hoan");
    assert!(!desk.shows("AskFan"));
    assert_eq!(desk.actions(), ["Send", "CommandUndo"]);
    desk.write("làm sao để căn giữa tiêu đề này cho đẹp hơn");
    assert_eq!(desk.actions(), ["Send"]);
    desk.write_and("hoan", Key::TAB);
    assert_eq!(asked.answer(), None);
    assert!(desk.is_clear());
    assert_eq!(desk.log(), ["command undo"]);
    desk.asks_text();
    assert_eq!((desk.typed().as_str(), current().as_str()), ("", "review"));

    // The wheel turns the fan, and Enter takes the one it stands at.
    let host = desk.sheet().host().clone();
    host.wheel(middle(&desk.find("AskFan")), -1.0, NONE);
    desk.settle();
    assert_eq!(current(), "undo");
    desk.write_and("", Key::UP);
    assert_eq!(current(), "review");
    desk.write_and("", Key::UP);
    assert_eq!(current(), "diagnose");
    desk.write_and("", Key::DOWN);
    desk.write_and("", Key::DOWN);
    desk.write_and("", Key::ENTER);
    assert_eq!(desk.log(), ["command undo"]);
}

#[test]
fn enter_asks_even_when_the_words_begin_a_command_unless_they_start_with_a_slash() {
    let desk = Desk::new("slash");
    desk.front.set_commands(some());
    let asked = desk.asks_text();
    desk.write_and("hoan", Key::ENTER);
    assert_eq!(asked.answer().unwrap().text, "hoan");
    assert!(desk.log().is_empty());
    let asked = desk.asks_text();
    desk.write_and("/chan", Key::ENTER);
    assert_eq!(asked.answer(), None);
    assert_eq!(desk.log(), ["command diagnose"]);

    let asked = desk.asks_text();
    desk.write("/chan");
    desk.key(Key::ENTER, SHIFT);
    assert!(asked.is_open() && desk.log().is_empty());
    // A slash that names nothing is not asked either: the box says so and keeps the text, whether by Enter or by Send.
    for send in [|desk: &Desk| desk.key(Key::ENTER, NONE), |desk: &Desk| desk.press("Send")] {
        desk.write("/xyz");
        send(&desk);
        assert!(asked.is_open() && desk.typed() == "/xyz");
        desk.says("There is no command /xyz");
        desk.write("xyz");
        desk.says_not("There is no command");
    }
    // With no command named, Tab is left to move on.
    desk.write_and("một câu hỏi dài hơn ba chữ", Key::TAB);
    assert!(asked.is_open() && desk.log().is_empty());
}

#[test]
fn a_commands_whole_name_and_enter_runs_it() {
    let desk = Desk::new("names");
    let entry = |id: &str, label: &str, word: &str| CommandEntry {
        id: id.into(),
        label: label.into(),
        words: vec![word.into()],
        empty_box_rank: 0,
    };
    desk.front.set_commands(vec![
        entry("undo", "Undo", "hoàn tác"),
        entry("settings", "Settings", "cài đặt"),
        entry("diagnose", "Diagnostics", "/debug"),
        entry("lastReview", "Last review", "nhận xét lần trước"),
        entry("figmaCode", "Copy Figma code", "sao chép mã nối figma"),
    ]);
    // Four words and more, with and without a slash; with one, a part of the name is enough however long.
    for (typed, command) in [
        ("undo", Some("undo")),
        ("  Hoan   TAC ", Some("undo")),
        ("settings", Some("settings")),
        ("Nhận xét lần trước", Some("lastReview")),
        ("/nhan xet lan truoc", Some("lastReview")),
        ("/ nhận xét lần tr", Some("lastReview")),
        ("/sao chep ma noi fig", Some("figmaCode")),
        ("/debug", Some("diagnose")),
        ("sao chép mã nối fig", None),
        ("nhận xét lần trước thế nào", None),
        ("hoàn tác?", None),
        ("hoàn tác bước vừa rồi", None),
        ("cài", None),
    ] {
        let asked = desk.asks_text();
        desk.write_and(typed, Key::ENTER);
        assert_eq!(asked.answer().map(|sent| sent.text), command.is_none().then(|| typed.trim().to_owned()), "{typed}");
        let told: Vec<_> = command.into_iter().map(|id| format!("command {id}")).collect();
        assert_eq!(desk.log(), told, "{typed}");
    }
}

#[test]
fn choosing_a_command_makes_one_sound() {
    let desk = Desk::new("one-sound");
    desk.front.set_commands(some());
    for choose in [|desk: &Desk| desk.click(&desk.find("CommandReview")), |desk: &Desk| desk.write_and("", Key::ENTER)] {
        desk.asks_text();
        desk.sounds();
        choose(&desk);
        assert_eq!(desk.log(), ["command review"]);
        assert_eq!(desk.sounds().iter().filter(|id| **id == SoundId::MenuKey).count(), 1);
    }
}

#[test]
fn the_fan_hangs_below_the_island_which_keeps_the_box() {
    let desk = Desk::new("fan");
    desk.front.set_commands(some());
    desk.asks_text();
    let whole = || desk.panel().unwrap().el.size().h;
    let held = desk.island().shape().h;
    let top = place(&desk.find("AskFan")).y - place(&desk.panel().unwrap().el).y;
    // Nothing shows between them.
    assert!(held >= top - 0.5 && held <= top + 6.5 && whole() > held + 100.0, "{held} {top} {}", whole());
    desk.write("một câu hỏi");
    assert!((whole() - desk.island().shape().h).abs() < 1.0);
}

#[test]
fn the_hint_in_the_empty_box_changes_each_time_it_opens() {
    let desk = Desk::new("hints");
    for hint in ["Ask or request an edit", "diagnose", "Drop files", "Ctrl Win Alt"] {
        desk.asks_text();
        let host = desk.sheet().host().clone();
        let names: Vec<_> = host.root().descendants().iter().map(|el| el.get_name().to_string()).collect();
        assert!(desk.words().contains(hint) || names.iter().any(|name| name.contains(hint)), "{hint}: {names:?}");
        desk.esc();
    }
}

#[test]
fn a_pasted_picture_and_copied_files_go_with_the_question() {
    let desk = Desk::new("paste");
    let asked = desk.asks_text();
    desk.paste(Some(Image::decode(&photo(320, 200), None).unwrap()), &[]);
    let saved: Vec<_> = std::fs::read_dir(desk.folder.join("pasted")).unwrap().map(|file| file.unwrap().path()).collect();
    let picture = Image::decode(&std::fs::read(&saved[0]).unwrap(), None).unwrap();
    assert_eq!((saved.len(), picture.width(), picture.height()), (1, 320, 200));
    // Listed, removable, and it can be sent on its own.
    desk.says(&saved[0].file_name().unwrap().to_string_lossy());
    assert!(desk.shows("RemoveFile1") && desk.find("Send").is_enabled());
    let copied = desk.folder.join("brief.txt");
    std::fs::write(&copied, "brief").unwrap();
    desk.paste(None, std::slice::from_ref(&copied));
    // A command's name with a file is a question about the file.
    desk.front.set_commands(some());
    desk.write_and("undo", Key::ENTER);
    assert_eq!(asked.answer(), Some(TypedRequest { text: "undo".into(), files: vec![saved[0].clone(), copied] }));
    assert!(desk.log().is_empty());
}

#[test]
fn a_damaged_picture_is_left_out_with_the_reason_and_the_box_still_opens() {
    let desk = Desk::new("damaged");
    let (cut, good) = (desk.folder.join("cut.png"), desk.folder.join("good.png"));
    let png = photo(320, 200);
    std::fs::write(&cut, &png[..40]).unwrap();
    std::fs::write(&good, &png).unwrap();
    desk.asks_text();
    desk.paste(None, &[cut, good.clone()]);
    desk.says(&fill("PictureDamaged", &[&"cut.png"]));
    desk.says("good.png");
    assert!(!desk.shows("RemoveFile2"));
    // Closed and opened again, nothing of it is left.
    desk.press("Close");
    let asked = desk.asks_text();
    desk.says_not("cut");
    desk.write_and("dùng ảnh này", Key::ENTER);
    assert_eq!(asked.answer().unwrap().files, [good]);
}

#[test]
fn an_error_said_as_the_box_opens_is_read_in_the_box_and_does_not_come_back() {
    let desk = Desk::new("deaf");
    let deaf =
        "Voice isn't ready, so Fuse couldn't hear you. Type your question in this box; the Fuse icon by the clock shows the download.";
    desk.front.show_error(deaf);
    desk.asks_text();
    let told = desk.find("AskNotice");
    assert_eq!(said(&told).unwrap(), deaf);
    // Whole, above the box and clear of the close button and of Tia.
    let (told, field, close, panel) =
        (place(&told), place(&desk.find("AskText")), place(&desk.find("Close")), place(&desk.panel().unwrap().el));
    assert!(told.y + told.h <= field.y && told.x + told.w <= close.x && told.x - panel.x >= 40.0, "{told:?} {field:?} {close:?}");
    desk.esc();
    assert!(desk.is_clear());
    desk.asks_text();
    assert!(!desk.shows("AskNotice"));
}

#[test]
fn an_undo_behind_the_box_is_still_there_after_it() {
    let desk = Desk::new("behind");
    desk.front.show_plan_progress(&a_plan(), 1);
    desk.front.show_error("PowerPoint đã đóng.");
    desk.asks_text();
    assert!(!desk.shows("AskNotice"));
    desk.esc();
    assert!(desk.shows("Undo"));
}
