use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::thread;

use fuse_contracts::{
    Brain, BrainEvent, BrainRequest, Cancel, DesignAdvisor, DesignApp, Fail, ObjectionReply, Outcome, RequestKind, SearchPermission, Sink,
    UiElement,
};
use serde_json::json;

use crate::attachments::{self, MAX_IMAGE_BYTES};
use crate::conversation::{Conversation, Heard, Talks, Trouble, Words, end_all, end_turn};
use crate::json::Json;
use crate::options::BrainOptions;
use crate::programs::{self, ClaudeCodeStatus};
use crate::prompts::{self, Recap};
use crate::reply_reader::ReplyReader;
use crate::text::length;
use crate::turns::{Turn, Turns};
use crate::{brand_lines, guide_step, objections, region_image, win};

const MAX_CONTROLS: usize = 250;
const RECAP_TURNS: usize = 6;
const MAX_QUERY: usize = 150;

const WORDS: Words = Words {
    refused: "Claude declined this request. Rephrase it or ask something else.",
    too_long: "The answer was too long and got cut off. Ask for less at once.",
    stopped: "Claude Code stopped unexpectedly. Ask again.",
};

/// Answers through the user's own Claude Code sign-in. Questions run one at a time and share one conversation.
pub struct ClaudeBrain {
    options: BrainOptions,
    advisor: Arc<dyn DesignAdvisor>,
    system_prompt: String,
    action_guides: HashMap<DesignApp, String>,
    report: Sink<String>,
    turns: Turns<Talk>,
}

/// What is remembered from one question to the next.
#[derive(Default)]
struct Talk {
    conversation: Conversation,
    history: Vec<Recap>,
    guidance_steps: Vec<String>,
    guidance_goal: Option<String>,
    guidance_findings: Option<String>,
    /// The last request that was not a next step: "Bước tiếp" repeats its words, but not its findings.
    asked: (String, Option<String>),
    /// Cleared only by a reset: a recap still carries what was said about the files.
    has_user_files: bool,
}

impl Talks for Talk {
    fn conversation(&mut self) -> &mut Conversation {
        &mut self.conversation
    }
}

impl Talk {
    fn remember(&mut self, user: &str, fuse: &str) {
        self.history.push(Recap { user: user.into(), fuse: fuse.into() });
        if self.history.len() > RECAP_TURNS {
            self.history.remove(0);
        }
    }
}

/// The events of one answer.
struct Answer<'a> {
    said: String,
    /// A step is held back until it is known to keep the rule, so a long one is never shown and then taken back.
    held: Option<Vec<BrainEvent>>,
    on: &'a mut dyn FnMut(BrainEvent),
}

impl Answer<'_> {
    fn add(&mut self, event: BrainEvent) {
        if let BrainEvent::TextDelta(text) = &event {
            self.said.push_str(text);
        }
        match &mut self.held {
            Some(held) => held.push(event),
            None => (self.on)(event),
        }
    }

    fn points(&self) -> usize {
        self.held.iter().flatten().filter(|event| matches!(event, BrainEvent::Point(_))).count()
    }
}

impl ClaudeBrain {
    /// `design_guide` holds the design criteria and the review format for the system prompt. `action_guides` has, for each app Fuse can
    /// edit, the editor's actions and arguments, written for the model.
    ///
    /// `report` is told that a web search was allowed or refused, and problems that did not stop an answer. For logs: never what
    /// Claude, the user or the screen said.
    pub fn new(
        advisor: Arc<dyn DesignAdvisor>,
        design_guide: &str,
        action_guides: HashMap<DesignApp, String>,
        options: BrainOptions,
        report: Sink<String>,
    ) -> Self {
        let system_prompt = prompts::system(design_guide);
        Self { options, advisor, system_prompt, action_guides, report, turns: Turns::new(Talk::default()) }
    }

    /// For the diagnostics panel: Claude Code found, its version, signed in. Sends no prompt and costs nothing.
    /// A failure to start the program is told in [`ClaudeCodeStatus::problem`].
    pub fn probe(&self, cancel: &Cancel) -> Outcome<ClaudeCodeStatus> {
        programs::probe(&self.options, None, true, cancel)
    }

    /// Waits for the last question and ends the process.
    pub fn close(&self) {
        end_all(&self.turns);
    }

    fn report(&self, text: String) {
        (self.report)(text);
    }

    fn open(&self, talk: &mut Conversation) -> Outcome<()> {
        if talk.is_answering {
            // Nobody waited for the end of the last answer, so it would run into this one.
            talk.close(true);
        }
        if talk.is_open() { Ok(()) } else { talk.open(&self.options, &self.system_prompt, "WebSearch") }
    }

    /// What went wrong while Claude answered. Cancelling keeps the process: the answer is still to be interrupted.
    fn failed(talk: &mut Talk, trouble: Trouble) -> Fail {
        if matches!(trouble, Trouble::Fail(Fail::Cancelled)) { Fail::Cancelled } else { talk.conversation.end_badly(trouble, WORDS) }
    }

    /// The caller is done; only the winding down is left. The next question waits for it.
    fn wind_down(&self, mut turn: Turn<Talk>) {
        let (turns, options) = (self.turns.clone(), self.options.clone());
        if turn.conversation.is_answering {
            // Without a thread the turn is given back as it is, and the next question ends the process.
            let _ = thread::Builder::new().name("fuse-brain interrupt".into()).spawn(move || {
                turn.conversation.interrupt(options.interrupt_timeout);
                end_turn(&turns, turn, options.idle_timeout);
            });
        } else {
            end_turn(&turns, turn, options.idle_timeout);
        }
    }

    fn answer(&self, talk: &mut Talk, request: &BrainRequest, cancel: &Cancel, on: &mut dyn FnMut(BrainEvent)) -> Outcome<()> {
        if request.kind == RequestKind::Objection {
            on(BrainEvent::ObjectionAnswered(self.object(talk, request, cancel)?));
            return Ok(());
        }
        let report = |text| self.report(text);
        let fence = format!("data-{}", win::random_hex::<4>());
        let mut request = request.clone();
        request.brand = brand_lines::plain(request.brand.iter().map(String::as_str), &report);
        let mut content = attachments::read(&request.attachments, &fence, cancel)?;

        let is_review = request.kind == RequestKind::RegionSuggestions;
        let mut crop = None;
        let mut measured = None;
        if is_review {
            let screen = request.screen.as_ref().ok_or_else(|| {
                Fail::new("Fuse has no screenshot to review. Circle the area again.", "RegionSuggestions without a screenshot")
            })?;
            crop = request.region.map(|region| region_image::crop(&screen.screenshot, region)).transpose()?;
            measured = Some(self.advisor.measure(crop.as_ref().unwrap_or(&screen.screenshot), cancel)?);
        }

        let is_new_goal = !request.text.is_empty() && talk.guidance_goal.as_ref() != Some(&request.text);
        if request.kind == RequestKind::LiveGuidance {
            if is_new_goal {
                talk.guidance_goal = Some(request.text.clone());
                talk.guidance_findings = if request.text == talk.asked.0 { talk.asked.1.clone() } else { None };
                talk.guidance_steps.clear();
            }
            if talk.guidance_goal.is_none() {
                return Err(Fail::new("Say what you want to do so Fuse can guide you step by step.", "LiveGuidance without a goal"));
            }
            if request.findings.is_some() {
                talk.guidance_findings = request.findings.take();
            }
            request.findings = talk.guidance_findings.clone();
        } else {
            talk.asked = (request.text.clone(), request.findings.clone());
            // Every Fix has the same words, so a new change never continues the steps of an earlier one.
            if request.kind == RequestKind::EditPlan {
                (talk.guidance_goal, talk.guidance_findings) = (None, None);
            }
        }
        let request = request;
        let image = crop.as_ref().or(request.screen.as_ref().map(|screen| &screen.screenshot));
        let mut controls: Vec<&UiElement> = match (&request.screen, image) {
            (Some(screen), Some(image)) => screen.elements.iter().filter(|e| region_image::to_image(image, e.bounds).is_some()).collect(),
            _ => vec![],
        };
        let hidden_controls = controls.len().saturating_sub(MAX_CONTROLS);
        controls.truncate(MAX_CONTROLS);

        let app = request.screen.as_ref().map_or(DesignApp::Unknown, |screen| screen.app.app);
        let action_guide = self.action_guides.get(&app).map(String::as_str);
        // A change Fuse cannot make is guided by hand, one step at a time; "Bước tiếp" carries on from it as live guidance.
        let is_by_hand = request.kind == RequestKind::EditPlan && action_guide.is_none();
        let is_step = is_by_hand || request.kind == RequestKind::LiveGuidance;

        self.open(&mut talk.conversation)?;
        content.push(attachments::text_block(&prompts::message(&prompts::Context {
            request: &request,
            image,
            controls: &controls,
            hidden_controls,
            fence: &fence,
            measured: measured.as_deref(),
            action_guide,
            guidance_steps: &talk.guidance_steps,
            guidance_goal: talk.guidance_goal.as_deref(),
            recap: if talk.conversation.is_recapped { &[] } else { &talk.history },
        })));
        if let Some(image) = image {
            let (media_type, bytes) = region_image::for_model(&image.png, MAX_IMAGE_BYTES)?;
            content.insert(0, attachments::image_block(media_type, &bytes));
        }

        talk.has_user_files |= !request.attachments.is_empty();
        let has_user_files = talk.has_user_files;
        let mut answer = Answer { said: String::new(), held: is_step.then(Vec::new), on };
        let mut again = None;
        // A process that does not get the message is closed, and the next one is told again.
        talk.conversation.is_recapped = true;
        loop {
            let is_retry = again.is_some();
            let mut reader = ReplyReader::new(&request, image, crop.is_some(), &controls, &*self.advisor, &report);
            let content = again.take().unwrap_or_else(|| std::mem::take(&mut content));
            talk.conversation
                .ask(content, &self.options, WORDS, cancel, &mut |talk, heard| match heard {
                    Heard::Text(text) => Ok(reader.push(text, &mut |event| answer.add(event))?),
                    // Text after a web search is a new sentence.
                    Heard::NewText => Ok(reader.push("\n", &mut |event| answer.add(event))?),
                    Heard::Asked { id, asked } => {
                        let refusal = if has_user_files {
                            Some("Fuse does not search the web while the user's files are in the conversation, to keep them private. Say so briefly and answer from what you know.")
                        } else {
                            None
                        };
                        self.permit(talk, id, asked, refusal, cancel, answer.on)
                    }
                })
                .and_then(|()| Ok(reader.finish(&mut |event| answer.add(event))?))
                .map_err(|trouble| Self::failed(talk, trouble))?;
            if !is_step {
                break;
            }
            let Some(problem) = guide_step::problem(&answer.said, answer.points(), image.is_some(), !is_by_hand) else { break };
            if is_retry {
                talk.conversation.close(true);
                return Err(Fail::new(
                    "Fuse couldn't write a short step. Press Next step to try again.",
                    format!("A step still breaks the rule after one retry ({problem})."),
                ));
            }
            self.report(format!("A step broke the rule ({problem}) and was asked for again."));
            answer.said.clear();
            answer.held = Some(vec![]);
            let or_done = if is_by_hand {
                String::new()
            } else {
                format!(" If the goal is already reached, answer {} and a line that short.", guide_step::DONE)
            };
            again = Some(vec![attachments::text_block(&format!(
                "That step broke the rule: {problem}. Write the same step again as one line of fewer than 7 words with exactly one [POINT] tag, and nothing else.{or_done}"
            ))]);
        }
        let Answer { mut said, held, on } = answer;
        if is_step && guide_step::is_done(&said) {
            // The mark is for Fuse; the user sees only the words.
            said = said.replace(guide_step::DONE, "");
            on(BrainEvent::TextDelta(said.trim().into()));
        } else {
            held.into_iter().flatten().for_each(&mut *on);
        }

        let said = said.trim();
        talk.remember(&request.text, said);
        if is_by_hand {
            (talk.guidance_goal, talk.guidance_findings) = (Some(request.text), request.findings);
            talk.guidance_steps.clear();
        }
        if is_step {
            talk.guidance_steps.push(said.into());
        }
        self.leave_room(talk);
        Ok(())
    }

    /// The next question starts a new conversation when this one has grown long.
    fn leave_room(&self, talk: &mut Talk) {
        if talk.conversation.context_tokens > self.options.context_token_limit {
            talk.conversation.close(false);
        }
    }

    /// The user argues with a review: one short text exchange, read strictly, with one retry when the reply cannot be read.
    fn object(&self, talk: &mut Talk, request: &BrainRequest, cancel: &Cancel) -> Outcome<ObjectionReply> {
        let review = request.review.as_ref().filter(|review| !review.flaws.is_empty() && !request.text.trim().is_empty());
        let review = review.ok_or_else(|| {
            Fail::new(
                "Fuse doesn't know which review you're answering. Review again, then write in the box below it.",
                "Objection without a review, flaws or text",
            )
        })?;
        self.open(&mut talk.conversation)?;
        let fence = format!("data-{}", win::random_hex::<4>());
        let mut message = objections::message(request, review, &fence);
        let mut problem = String::new();
        for attempt in 1..=2 {
            let mut said = String::new();
            talk.conversation
                .ask(vec![attachments::text_block(&message)], &self.options, WORDS, cancel, &mut |talk, heard| {
                    match heard {
                        Heard::Text(text) => said.push_str(text),
                        Heard::NewText => said.push('\n'),
                        // This path has no one to approve a search: every tool is refused at once.
                        Heard::Asked { id, asked } => {
                            let refusal = "Do not use tools for this answer. Answer from the review alone.";
                            self.permit(talk, id, asked, Some(refusal), cancel, &mut |_| {})?;
                        }
                    }
                    Ok(())
                })
                .map_err(|trouble| Self::failed(talk, trouble))?;
            match objections::read(&said, review.flaws.len(), &|text| self.report(text)) {
                Ok(reply) => {
                    talk.remember(&request.text, &reply.text);
                    self.leave_room(talk);
                    return Ok(reply);
                }
                Err(e) => {
                    problem = format!("{e} The reply has {} characters.", length(&said));
                    self.report(format!("Objection reply unreadable, attempt {attempt}: {problem}"));
                    message = objections::AGAIN.into();
                }
            }
        }
        Err(Fail::new(
            "Fuse couldn't read Claude's answer. Send your reply again.",
            format!("Objection reply unreadable after one retry: {problem}"),
        ))
    }

    /// Text hidden in a file or on the screen could ask Claude to search for private content, which would send it out. So the user sees
    /// the exact words of every search and decides each time, and searching stops once their files are part of the conversation.
    fn permit(
        &self,
        talk: &mut Conversation,
        id: Option<&str>,
        asked: &Json,
        never: Option<&str>,
        cancel: &Cancel,
        on: &mut dyn FnMut(BrainEvent),
    ) -> Result<(), Trouble> {
        let query = asked.field("input")?.text_of("query");
        let search = query.filter(|_| asked.text_of("tool_name") == Some("WebSearch"));
        let refusal: Option<String> = match (search, never) {
            (Some(query), None) if length(query) > MAX_QUERY || query.contains(char::is_control) => Some(format!(
                "A search may hold one line of at most {MAX_QUERY} characters. Search with a few keywords, or answer from what you know."
            )),
            (Some(query), None) => match decision(query, cancel, on)? {
                // Any yes is for this search only.
                SearchPermission::Once => None,
                SearchPermission::Deny => Some("The user chose not to search the web. Do not search again for this question. Answer from what you know and say briefly that you did not search.".into()),
            },
            (Some(_), Some(never)) => Some(never.into()),
            (None, _) => Some("This is not available in Fuse. Answer from what you know.".into()),
        };
        self.report(match query {
            None => "A tool Fuse does not offer was refused.".into(),
            Some(query) => {
                format!("A web search of {} characters was {}.", length(query), if refusal.is_none() { "allowed" } else { "refused" })
            }
        });
        let answer = match refusal {
            // Only the query the user could read is sent, not the site filters Claude may add.
            None => json!({ "behavior": "allow", "updatedInput": { "query": query } }),
            Some(why) => json!({ "behavior": "deny", "message": why }),
        };
        talk.answer_tool(id, answer, self.options.silence_timeout, cancel)
    }
}

/// Waits for the user without a time limit. Cancelling ends it without an answer, so nothing is searched.
fn decision(query: &str, cancel: &Cancel, on: &mut dyn FnMut(BrainEvent)) -> Outcome<SearchPermission> {
    let (send, decided) = channel();
    let called_off = send.clone();
    let _guard = cancel.on_cancel(move || {
        let _ = called_off.send(None);
    });
    let decide = move |permission| {
        let _ = send.send(Some(permission));
    };
    on(BrainEvent::SearchApproval { query: query.into(), decide: Arc::new(decide) });
    let first = decided.recv().ok().flatten();
    cancel.check()?;
    first.ok_or(Fail::Cancelled)
}

impl Brain for ClaudeBrain {
    fn ask(&self, request: &BrainRequest, cancel: &Cancel, on: &mut dyn FnMut(BrainEvent)) -> Outcome<()> {
        let mut turn = self.turns.take(cancel)?;
        turn.conversation.stay_open();
        let last = match self.answer(&mut turn, request, cancel, on) {
            Ok(()) => BrainEvent::Completed,
            Err(Fail::Because { message, detail }) => BrainEvent::Failed { message, detail },
            Err(Fail::Cancelled) => {
                self.wind_down(turn);
                return Err(Fail::Cancelled);
            }
        };
        end_turn(&self.turns, turn, self.options.idle_timeout);
        cancel.check()?;
        on(last);
        Ok(())
    }

    /// Call when activation starts; it hides the start of the process from the first answer.
    fn warm_up(&self, cancel: &Cancel) -> Outcome<()> {
        let mut turn = self.turns.take(cancel)?;
        let opened = self.open(&mut turn.conversation);
        end_turn(&self.turns, turn, self.options.idle_timeout);
        opened
    }

    fn reset(&self) {
        if let Ok(mut turn) = self.turns.take(&Cancel::new()) {
            turn.conversation.stay_open();
            turn.conversation.close(false);
            *turn = Talk::default();
        }
    }
}

impl Drop for ClaudeBrain {
    fn drop(&mut self) {
        self.close();
    }
}
