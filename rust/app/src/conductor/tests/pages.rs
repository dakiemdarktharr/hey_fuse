//! From "I need a landing page" to the page with Fuse on it, with Claude, the ideas window and FreeStyle played by stand-ins.

use super::*;

const WISH: &str = "tôi cần một landing page cho một tool là cánh tay phải cho designer";
const BAKERY: &str = "I need a landing page for a bakery";

impl Rig {
    /// Types it and waits until the page rests too.
    fn wishes(&self, words: &str) {
        self.types(words);
        self.settle();
    }
    fn picks(&self, wishes: Vec<String>) {
        self.ideas.with(|i| i.bounds = None);
        self.fuse.on_ideas(IdeasEvent::Chosen(PageDirection { like: Reference::Layout(idea()), wishes }));
        self.settle();
    }
    fn build(&self) {
        self.screen.with(|s| s.app = DesignApp::FigmaWeb);
        self.wishes(WISH);
        self.picks(vec![]);
    }
    fn did(&self) -> Vec<String> {
        self.ideas.with(|i| i.did.clone())
    }
    fn job(&self) -> FreeStyleJob {
        self.built.with(|jobs| jobs.last().cloned()).expect("nothing was built")
    }
    fn jobs(&self) -> usize {
        self.built.with(|jobs| jobs.len())
    }
    fn change(&self) -> PageChange {
        self.designer.with(|d| d.changes.last().cloned()).expect("nothing was changed")
    }
    fn guidelines(&self) -> Vec<String> {
        self.designer.with(|d| d.briefs.last().unwrap().guidelines.clone())
    }
}

#[test]
fn fuse_puts_its_own_windows_away_before_it_works_on_the_page() {
    let rig = Rig::new();
    rig.build();
    assert_eq!(rig.aside.with(|a| a.1), 1);
}

#[test]
fn asking_for_a_page_opens_ideas_and_the_design_sites() {
    for wish in [WISH, BAKERY, "give me design ideas for this", "lên ý tưởng thiết kế giúp tôi"] {
        let rig = Rig::new();
        rig.wishes(wish);
        assert_eq!(rig.did(), ["open", "search design tool", "idea Big claim", "end "], "{wish}");
        assert_eq!(rig.designer.with(|d| d.briefs[0].request.clone()), wish);
        assert_eq!(rig.asked(), 0);
    }
}

#[test]
fn other_words_are_answered_as_before() {
    let others =
        ["make the landing page title bigger", "what is a landing page?", "đổi chữ trên nút này", "don't make it slop", "add yourself"];
    for words in others {
        let rig = Rig::new();
        rig.wishes(words);
        assert_eq!((rig.did().len(), rig.asked()), (0, 1), "{words}");
    }
}

#[test]
fn colours_and_font_the_user_picked_hold_for_the_page_and_its_changes() {
    let rig = Rig::new();
    let picked = "The font I picked: Karla.".to_owned();
    rig.screen.with(|s| s.app = DesignApp::FigmaWeb);
    rig.wishes(WISH);
    rig.picks(vec![picked.clone()]);
    assert_eq!(rig.guidelines(), std::slice::from_ref(&picked));
    rig.wishes("bigger title");
    assert!(rig.change().brief.guidelines.contains(&picked));
}

#[test]
fn a_refusal_does_not_request_the_mascot() {
    for words in ["don't add fuse", "đừng thêm fuse"] {
        let rig = Rig::new();
        rig.build();
        rig.wishes(words);
        assert!(!rig.change().add_fuse);
        assert_eq!(rig.change().notes, [words]);
    }
}

#[test]
fn questions_do_not_open_the_designer() {
    for words in ["Why do I need a landing page?", "Tại sao tôi cần trang web", "What are design ideas?"] {
        let rig = Rig::new();
        rig.wishes(words);
        assert_eq!((rig.did().len(), rig.asked()), (0, 1), "{words}");
    }
}

#[test]
fn a_refusal_cancels_a_pending_mascot_while_ideas_are_open() {
    let rig = Rig::new();
    rig.screen.with(|s| s.app = DesignApp::FigmaWeb);
    rig.wishes(BAKERY);
    rig.wishes("add fuse");
    rig.wishes("don't add fuse");
    rig.picks(vec![]);
    assert!(rig.guidelines().iter().any(|s| s == "don't add fuse"));
    assert!(rig.designer.with(|d| d.changes.is_empty()));
}

#[test]
fn the_whole_demo() {
    let rig = Rig::new();
    let made_a_face = |mood| rig.overlay.with(|o| o.moods.contains(&mood));
    rig.screen.with(|s| s.app = DesignApp::FigmaWeb);
    rig.types(WISH);
    rig.types("dont make it slop ok?");
    assert!(made_a_face(MascotMood::Wink));
    rig.settle();
    rig.picks(vec![]);
    assert_eq!(rig.guidelines(), ["dont make it slop ok?"]);
    let first = rig.job();
    assert_eq!((first.stays_on, first.paste.as_deref()), (Some(DesignApp::FigmaWeb), Some("<svg 1/>")));
    assert!(first.goal.contains("X 0 and Y 0"));
    assert!(rig.overlay.reply().contains("Circle anything"));

    // A silent loop on the page asks what to change.
    rig.overlay.with(|o| o.types = Some(TypedRequest { text: "bigger headline".into(), files: vec![] }));
    rig.circle();
    rig.settle();
    assert_eq!(rig.change().notes, ["bigger headline"]);
    assert_eq!(rig.change().circled.unwrap().screen_bounds, CIRCLED);
    assert!(rig.job().goal.contains("version 2"));

    rig.wishes("I want it quieter, more like a printed manual");
    assert_eq!(rig.change().notes, ["I want it quieter, more like a printed manual"]);
    assert!(rig.change().circled.is_none());

    rig.wishes("hãy thêm bạn vào vì đây là web của bạn mà");
    assert!(made_a_face(MascotMood::Surprised) && rig.change().add_fuse);
    assert!(rig.job().paste.unwrap().contains("TIA"));
    assert!(rig.overlay.reply().ends_with("isn't slop?"));
    assert_eq!(rig.jobs(), 4);

    // The places stay open, so the next change can still move Fuse.
    rig.wishes("move the mascot left");
    assert!(rig.change().current.svg.contains("PLACE"));
    assert_eq!(rig.asked(), 0);
}

#[test]
fn a_picture_is_compared_with_the_page_before_it_is_built() {
    let rig = Rig::new();
    rig.screen.with(|s| s.app = DesignApp::FigmaWeb);
    let file = rig.keep.join("like.png");
    std::fs::write(&file, [1, 2, 3]).unwrap();
    rig.type_with("tôi muốn làm theo design này", vec![file]);
    rig.settle();
    assert!(rig.did().is_empty());
    let direction = rig.designer.with(|d| d.directions[0].clone());
    assert!(matches!(&direction.like, Reference::Picture { png, is_theirs: true } if png[..] == [1, 2, 3]));
    assert!(matches!(rig.change().reference.unwrap().like, Reference::Picture { is_theirs: true, .. }));
    assert_eq!((rig.jobs(), rig.job().paste.as_deref()), (1, Some("<svg 2/>")));
}

#[test]
fn a_picture_that_cannot_be_read_is_named() {
    let rig = Rig::new();
    rig.type_with("tôi muốn làm theo design này", vec![rig.keep.join("gone.png")]);
    rig.settle();
    assert!(rig.overlay.take_error().contains("gone.png"));
    assert!(rig.designer.with(|d| d.directions.is_empty()));
}

#[test]
fn a_loop_in_the_ideas_window_picks_there() {
    let rig = Rig::new();
    rig.wishes(BAKERY);
    rig.circle();
    rig.settle();
    assert_eq!(rig.ideas.with(|i| i.picked), Some(CIRCLED));
    assert_eq!(rig.asked(), 0);
}

#[test]
fn taking_over_stops_and_go_on_finishes() {
    let rig = Rig::new();
    rig.work_ends.with(|end| end.end = FreeStyleEnd::TookOver);
    rig.build();
    assert!(rig.overlay.reply().contains("go on"));
    assert!(!rig.job().goal.contains("do not paste again"));
    rig.work_ends.with(|end| end.end = FreeStyleEnd::Done);
    rig.wishes("tiếp tục đi");
    assert_eq!(rig.jobs(), 2);
    assert!(rig.job().goal.contains("do not paste again"));
    assert_eq!(rig.designer.with(|d| d.directions.len()), 1);
}

#[test]
fn without_figma_in_front_a_new_file_is_opened_and_waited_for() {
    let rig = Rig::new();
    rig.screen.with(|s| s.app = DesignApp::Unknown);
    rig.wishes(BAKERY);
    rig.picks(vec![]);
    assert_eq!(rig.opened.with(|o| o.clone()), ["https://figma.new/"]);
    assert!(rig.overlay.take_error().contains("go on"));
    assert_eq!(rig.jobs(), 0);
}

#[test]
fn a_later_version_waits_for_the_file_the_page_is_in_and_opens_no_new_one() {
    let rig = Rig::new();
    rig.build();
    rig.work_ends.with(|end| end.end = FreeStyleEnd::TookOver);
    rig.wishes("bigger title");
    rig.screen.with(|s| s.app = DesignApp::Unknown);
    rig.wishes("go on");
    assert!(rig.overlay.take_error().contains("go on"));
    assert_eq!((rig.opened.with(|o| o.len()), rig.jobs()), (0, 2));
}

#[test]
fn questions_and_other_apps_keep_their_own_answers_while_a_page_is_open() {
    let rig = Rig::new();
    rig.build();
    rig.types("which font goes with this?");
    rig.screen.with(|s| s.app = DesignApp::PowerPoint);
    rig.wishes("make the title bigger");
    assert_eq!((rig.asked(), rig.jobs()), (2, 1));
}

#[test]
fn a_failed_change_is_said_and_its_note_is_kept() {
    let rig = Rig::new();
    rig.build();
    rig.designer.with(|d| d.fails = Some(Fail::new("The page can't be used. Try again.", "x")));
    rig.wishes("bigger headline");
    assert_eq!(rig.overlay.take_error(), "The page can't be used. Try again.");
    rig.designer.with(|d| d.fails = None);
    rig.wishes("and a darker button");
    assert_eq!(rig.change().notes, ["bigger headline", "and a darker button"]);
}

#[test]
fn closing_the_ideas_or_a_new_conversation_ends_it() {
    let rig = Rig::new();
    rig.wishes(BAKERY);
    rig.ideas.with(|i| i.bounds = None);
    rig.fuse.on_ideas(IdeasEvent::Dismissed);
    rig.types("make it blue");
    assert_eq!(rig.asked(), 1);
    rig.build();
    rig.does(OverlayEvent::NewConversationRequested);
    rig.wishes("make it blue");
    assert_eq!(rig.asked(), 2);
}
