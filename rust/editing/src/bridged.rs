//! Runs plans through an add-on inside the app. The add-on checks everything again and owns the undo.

use std::sync::Arc;
use std::time::Duration;

use fuse_contracts::{AppEditor, Cancel, DesignApp, EditPlan, EditStep, EditTarget, Fail, Outcome};
use serde_json::{Map, Value as Json, json};

use crate::actions::{ActionSet, CheckedStep, Value};
use crate::turns::Turns;

/// How long each step stays visible before the next one.
pub const STEP_PAUSE: Duration = Duration::from_millis(350);
/// How long a started step may go on after the user pressed Esc.
const STEP_GRACE: Duration = Duration::from_secs(5);
const CLEANUP_LIMIT: Duration = Duration::from_secs(2);

/// How long to wait for the other side.
#[derive(Clone)]
pub struct Patience {
    /// Takes the request back if the other side has not started it.
    pub cancel: Cancel,
    /// How much longer a started request may go on after that.
    pub grace: Duration,
    /// Ends the wait however far the request is.
    pub limit: Option<Duration>,
}

impl Patience {
    pub fn until(cancel: &Cancel) -> Self {
        Self { cancel: cancel.clone(), grace: Duration::ZERO, limit: None }
    }
    /// As long as the bridge itself allows.
    pub fn unlimited() -> Self {
        Self::until(&Cancel::new())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BridgeError {
    /// The other side does not answer. The text is for the log.
    Silent(String),
    /// The wait ended early, as its [`Patience`] asked.
    Stopped,
    /// The same after the grace of a request that was started, or may have been: the app may still do it.
    GivenUp,
}

pub type Reply = Result<Map<String, Json>, BridgeError>;

/// One running app with Fuse's add-on or plugin inside.
pub trait Bridge: Send + Sync {
    /// Different for every run, so a plan never lands in another window.
    fn id(&self) -> String;
    fn send(self: Arc<Self>, command: &str, values: Map<String, Json>, patience: &Patience) -> Reply;
}

/// What differs from one app to the next.
pub trait Connector: Send + Sync {
    const APP: DesignApp;
    fn actions(&self) -> &'static ActionSet;
    fn connections(&self) -> usize;
    /// The connected window. Fails when there is none or more than one.
    fn the_one(&self) -> Outcome<Arc<dyn Bridge>>;
    /// Sentences for refusals only this app has.
    fn sentence(&self, code: &str, name: &str) -> Option<String>;
    fn description_note(&self) -> String {
        String::new()
    }
    fn value(&self, _name: &str, value: &Value) -> Outcome<Json> {
        Ok(plain_value(value))
    }
}

pub fn plain_value(value: &Value) -> Json {
    match value {
        Value::Text(text) => json!(text),
        // 4, not 4.0: a whole number is what the add-ons are told.
        Value::Number(n) if n.fract() == 0.0 && n.abs() < 1e15 => json!(*n as i64),
        Value::Number(n) => json!(n),
        Value::Flag(flag) => json!(flag),
    }
}

#[derive(Default)]
struct Progress {
    /// The bridge and the document of the last description.
    described: Option<(String, Option<String>)>,
    last: Option<Arc<dyn Bridge>>,
}

/// An editor that works through an add-on in the app.
pub struct Bridged<C> {
    pub(crate) connector: C,
    pause: Duration,
    turns: Turns<Progress>,
}

impl<C: Connector> Bridged<C> {
    pub(crate) fn over(connector: C) -> Self {
        Self { connector, pause: STEP_PAUSE, turns: Turns::new(Progress::default()) }
    }

    /// How long each step stays visible before the next one.
    pub fn with_step_pause(mut self, pause: Duration) -> Self {
        self.pause = pause;
        self
    }

    /// How many windows have Fuse's add-on or plugin connected right now. Cheap; touches nothing in the app. Whether it answers
    /// is only known when Fuse sends it something.
    pub fn connections(&self) -> usize {
        self.connector.connections()
    }

    /// At least one window is connected. Edits still need exactly one ([`AppEditor::is_available`]).
    pub fn is_connected(&self) -> bool {
        self.connections() > 0
    }

    fn wire(&self, step: &CheckedStep) -> Outcome<Map<String, Json>> {
        let mut arguments = Map::new();
        for (name, value) in &step.values {
            arguments.insert((*name).into(), self.connector.value(name, value)?);
        }
        Ok(object(json!({ "action": step.action, "arguments": arguments })))
    }

    fn send(&self, bridge: &Arc<dyn Bridge>, command: &str, values: Map<String, Json>, patience: &Patience) -> Outcome<Map<String, Json>> {
        self.read(command, bridge.clone().send(command, values, patience))
    }

    fn read(&self, command: &str, reply: Reply) -> Outcome<Map<String, Json>> {
        let reply = match reply {
            Ok(reply) => reply,
            Err(BridgeError::Stopped | BridgeError::GivenUp) => return Err(Fail::Cancelled),
            Err(BridgeError::Silent(why)) => return Err(self.explain("silent", "", why)),
        };
        if reply.get("ok") == Some(&Json::Bool(true)) {
            return Ok(reply);
        }
        let said = |name: &str| reply.get(name).and_then(Json::as_str).unwrap_or_default();
        Err(self.explain(said("code"), said("name"), format!("{command}: {}", said("detail"))))
    }

    fn explain(&self, code: &str, name: &str, detail: String) -> Fail {
        let message = self.connector.sentence(code, name).unwrap_or_else(|| match code {
            "missing" => format!("\"{name}\" isn't in what you have open, so Fuse stopped. Ask again."),
            "kind" => format!("\"{name}\" is not a kind of object that can be changed this way. Pick another one."),
            "nothing" => "There is nothing to undo.".into(),
            "changed" => "Something changed after Fuse's edit, so Fuse left it alone to keep those changes. Use Ctrl+Z in the app.".into(),
            _ => format!("{:?} couldn't do this step. Earlier steps can still be undone.", C::APP),
        });
        Fail::new(message, detail)
    }

    /// A started step is left to finish, so a cancel never leaves half of one, but not waited for endlessly.
    fn run_steps(
        &self,
        bridge: &Arc<dyn Bridge>,
        steps: &[CheckedStep],
        wire: Vec<Map<String, Json>>,
        cancel: &Cancel,
        done: &mut dyn FnMut(&EditStep),
    ) -> Outcome<()> {
        let patience = Patience { grace: STEP_GRACE, ..Patience::until(cancel) };
        for (i, (step, wire)) in steps.iter().zip(wire).enumerate() {
            if i > 0 {
                cancel.sleep(self.pause)?;
            }
            cancel.check()?;
            let reply = bridge.clone().send("step", object(json!({ "step": wire })), &patience);
            if reply == Err(BridgeError::GivenUp) {
                // The app may still do it, and then it has to be there to undo.
                done(&step.source);
            }
            self.read("step", reply)?;
            done(&step.source);
        }
        Ok(())
    }
}

impl<C: Connector> AppEditor for Bridged<C> {
    fn app(&self) -> DesignApp {
        C::APP
    }

    fn action_guide(&self) -> &str {
        &self.connector.actions().guide
    }

    /// True when exactly one window is connected.
    fn is_available(&self, _: &Cancel) -> bool {
        self.connections() == 1
    }

    fn describe_target(&self, cancel: &Cancel) -> Outcome<EditTarget> {
        let mut turn = self.turns.take(cancel)?;
        let bridge = self.connector.the_one()?;
        let reply = self.send(&bridge, "describe", Map::new(), &Patience::until(cancel))?;
        let said = |name: &str| reply.get(name).and_then(Json::as_str);
        let source = bridge.id();
        let part = said("document").map(str::to_owned);
        turn.described = Some((source.clone(), part.clone()));
        let text = said("text").unwrap_or_default().to_owned() + &self.connector.description_note();
        Ok(EditTarget { text, app: self.app(), source: Some(source), part })
    }

    fn apply(&self, plan: &EditPlan, cancel: &Cancel, done: &mut dyn FnMut(&EditStep)) -> Outcome<()> {
        let steps = self.connector.actions().check(plan)?;
        let wire = steps.iter().map(|step| self.wire(step)).collect::<Outcome<Vec<_>>>()?;
        let mut turn = self.turns.take(cancel)?;
        let bridge = self.connector.the_one()?;
        if let Some((described, _)) = &turn.described
            && *described != bridge.id()
        {
            return Err(self.explain("moved", "", format!("{described} was described, {} is connected.", bridge.id())));
        }
        let document = turn.described.as_ref().and_then(|(_, document)| document.clone());
        let outline: Vec<_> = wire.iter().map(without_picture).collect();
        self.send(&bridge, "start", object(json!({ "steps": outline, "document": document })), &Patience::until(cancel))?;
        turn.last = Some(bridge.clone());

        let ran = self.run_steps(&bridge, &steps, wire, cancel, done);
        let finish = |patience| self.send(&bridge, "finish", Map::new(), &patience).map(drop);
        if ran.is_ok() {
            return finish(Patience::unlimited());
        }
        // After a stop or a failed step. That is what the user has to hear about, so trouble here stays quiet: undo ends an open
        // plan too.
        let _ = finish(Patience { limit: Some(CLEANUP_LIMIT), ..Patience::unlimited() });
        ran
    }

    fn undo_last_plan(&self, cancel: &Cancel) -> Outcome<()> {
        let mut turn = self.turns.take(cancel)?;
        let bridge = turn.last.clone().ok_or_else(|| self.explain("nothing", "", "No plan was applied.".into()))?;
        self.send(&bridge, "undo", Map::new(), &Patience::unlimited())?;
        turn.last = None;
        Ok(())
    }
}

/// Pictures are only needed when their step runs.
fn without_picture(step: &Map<String, Json>) -> Map<String, Json> {
    let is_small = |name: &str| name != "picture";
    let arguments = step["arguments"].as_object().into_iter().flatten().filter(|(name, _)| is_small(name));
    let arguments: Map<_, _> = arguments.map(|(name, value)| (name.clone(), value.clone())).collect();
    object(json!({ "action": step["action"], "arguments": arguments }))
}

pub fn object(value: Json) -> Map<String, Json> {
    match value {
        Json::Object(map) => map,
        other => unreachable!("only called with an object, not {other}"),
    }
}

#[cfg(test)]
mod tests;
