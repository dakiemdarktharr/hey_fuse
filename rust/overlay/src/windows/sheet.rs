//! The separate windows as pictures, to check by eye: `FUSE_SHEET=<folder> cargo test -p fuse-overlay windows::sheet -- --ignored`.

use std::rc::Rc;
use std::sync::Arc;

use fuse_contracts::*;
use fuse_ui::*;

use crate::drawing::page_picture::{render, tests::PAGE};
use crate::ideas::view::{Asks, IdeasView};
use crate::settings::SettingsWindow;
use crate::tutorial::TutorialCard;

struct Fixed(FuseSettings);

impl SettingsStore for Fixed {
    fn current(&self) -> FuseSettings {
        self.0.clone()
    }
    fn on_change(&self, _: Box<dyn Fn(&FuseSettings) + Send + Sync>) -> Box<dyn Send + Sync> {
        Box::new(())
    }
    fn save(&self, _: FuseSettings) -> Outcome<()> {
        Ok(())
    }
}

fn keep(name: &str, host: &Host) {
    advance(std::time::Duration::from_secs(1));
    host.lay_out();
    let picture = host.snapshot().unwrap().to_image().encode_png().unwrap();
    std::fs::write(format!("{}/{name}.png", std::env::var("FUSE_SHEET").unwrap()), picture).unwrap();
}

#[test]
#[ignore = "draws pictures to look at"]
fn every_window() {
    stop_the_clock();
    let now = FuseSettings { save_screenshots: true, keep_skill_log: true, ..Default::default() };
    let settings = SettingsWindow::off_screen(Arc::new(Fixed(now)), Some(Arc::new(|| Ok(()))), false);
    keep("settings", settings.window.host());
    for (name, step) in [("circle", TutorialStep::Circle), ("done", TutorialStep::Done)] {
        let card = TutorialCard::new(|| {}, || {});
        card.show(step, SummonKey::None, true);
        let size = card.fit(2000.0);
        keep(name, &Host::off_screen(card.el.clone(), size, 1.0));
    }
    let asks = Asks {
        close: Box::new(|| {}),
        used: Rc::new(|| {}),
        picture_wanted: Box::new(|| {}),
        site_wanted: Box::new(|_| {}),
        drag: Box::new(|| {}),
    };
    let ideas = IdeasView::new(drawing(Size::default(), |_, _| {}), asks);
    let host = Host::off_screen(ideas.el.clone(), Size::new(1152.0, 720.0), 1.0);
    let why = "Shows the tool at work before it says a word";
    (1..5).for_each(|i| ideas.add(LayoutIdea { title: format!("Layout {i}"), why: why.into(), preview_svg: PAGE.into() }));
    ideas.end_layouts(None);
    ideas.cards()[1].el.press();
    ["LookColours2", "FontCondensed"].iter().for_each(|id| host.root().find(id).unwrap().press());
    keep("ideas", &host);
    ideas.search("anything");
    ideas.look.take_colours(&Image::decode(&render(PAGE).unwrap(), None).unwrap());
    keep("ideas-with-picture", &host);
}
