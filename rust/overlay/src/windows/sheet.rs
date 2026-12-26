//! The separate windows as pictures, to check by eye: `FUSE_SHEET=<folder> cargo test -p fuse-overlay windows::sheet -- --ignored`.

use std::sync::Arc;

use fuse_contracts::*;
use fuse_ui::*;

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
    let settings = SettingsWindow::off_screen(Arc::new(Fixed(now)), Some(Arc::new(|| Ok(()))));
    keep("settings", settings.window.host());
    for (name, step) in [("circle", TutorialStep::Circle), ("done", TutorialStep::Done)] {
        let card = TutorialCard::new(|| {}, || {});
        card.show(step, SummonKey::None, true);
        let size = card.fit(2000.0);
        keep(name, &Host::off_screen(card.el.clone(), size, 1.0));
    }
}
