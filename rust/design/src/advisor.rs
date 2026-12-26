use fuse_contracts::{Cancel, DesignReview, Fail, Outcome, Screenshot, Sink};

use crate::{pixel_measure, review_parser};

/// Design criteria and review format, written to go into the model's system prompt.
pub const GUIDE: &str = include_str!("../prompts/design-guide.txt");

/// JSON schema of the review that `parse_review` reads.
pub const REVIEW_SCHEMA: &str = include_str!("../prompts/review.schema.json");

/// The only values of a flaw's `principle` besides "". Stored by the skill log, so keys are never renamed.
pub const PRINCIPLES: [&str; 11] =
    ["contrast", "readability", "hierarchy", "alignment", "spacing", "type", "colour", "consistency", "balance", "clarity", "accuracy"];

/// Measures pictures and reads a model's review of them.
pub struct DesignAdvisor {
    /// Reports everything that was dropped or repaired in a model's review.
    diagnostic: Sink<String>,
}

impl DesignAdvisor {
    pub fn new(diagnostic: Sink<String>) -> Self {
        Self { diagnostic }
    }
}

impl fuse_contracts::DesignAdvisor for DesignAdvisor {
    fn measure(&self, region: &Screenshot, cancel: &Cancel) -> Outcome<String> {
        cancel.check()?;
        let measured = pixel_measure::analyze(&region.png, cancel)?;
        Ok(pixel_measure::describe(&measured))
    }

    fn parse_review(&self, json: &str, region: &Screenshot) -> Result<DesignReview, String> {
        review_parser::parse(json, region.width, region.height, &mut |note| (self.diagnostic)(note))
    }
}

/// A picture that cannot be read fails with words for the user.
pub(crate) fn unreadable(detail: impl ToString) -> Fail {
    Fail::new("Fuse could not read the picture of the screen. Try circling it again.", detail.to_string())
}
