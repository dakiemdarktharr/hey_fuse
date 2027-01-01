//! The only actions an editor runs. Writes the guide for the model and checks what the model sends back,
//! so a plan is rejected before its first step instead of failing halfway.

use fuse_contracts::{DesignApp, EditPlan, EditStep, Fail, Outcome};

pub const MAX_STEPS: usize = 60;
pub const NONE: &str = "none";

#[derive(Clone, Copy)]
enum Kind {
    Text { max: usize },
    Number { min: f64, max: f64, is_whole: bool },
    Color,
    ColorOrNone,
    Flag,
    Choice(&'static [&'static str]),
}

/// One argument of an action. Optional until [`Arg::required`].
#[derive(Clone, Copy)]
pub struct Arg {
    name: &'static str,
    kind: Kind,
    is_required: bool,
}

impl Arg {
    const fn new(name: &'static str, kind: Kind) -> Self {
        Self { name, kind, is_required: false }
    }
    /// At most `max` characters.
    pub const fn text(name: &'static str, max: usize) -> Self {
        Self::new(name, Kind::Text { max })
    }
    pub const fn number(name: &'static str, min: f64, max: f64) -> Self {
        Self::new(name, Kind::Number { min, max, is_whole: false })
    }
    pub const fn whole(name: &'static str, min: f64, max: f64) -> Self {
        Self::new(name, Kind::Number { min, max, is_whole: true })
    }
    pub const fn color(name: &'static str) -> Self {
        Self::new(name, Kind::Color)
    }
    pub const fn color_or_none(name: &'static str) -> Self {
        Self::new(name, Kind::ColorOrNone)
    }
    pub const fn flag(name: &'static str) -> Self {
        Self::new(name, Kind::Flag)
    }
    pub const fn choice(name: &'static str, choices: &'static [&'static str]) -> Self {
        Self::new(name, Kind::Choice(choices))
    }
    pub const fn required(mut self) -> Self {
        self.is_required = true;
        self
    }

    fn read(&self, raw: &str, app: DesignApp) -> Result<Value, String> {
        let bad = |expected: String| Err(format!("{} must be {expected}.", self.name));
        let text = |s: &str| Ok(Value::Text(s.into()));
        match self.kind {
            Kind::Text { max } if raw.encode_utf16().count() > max => bad(format!("at most {max} characters")),
            // The plugins accept an omitted optional field, but reject blank text once supplied.
            Kind::Text { .. } if (self.is_required || matches!(app, DesignApp::FigmaWeb | DesignApp::Blender)) && raw.trim().is_empty() => {
                bad("filled in".into())
            }
            Kind::Text { .. } if raw.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) => {
                bad("free of control characters".into())
            }
            Kind::Text { .. } => text(raw),
            Kind::Number { min, max, is_whole } => match plain_number(raw) {
                Some(n) if n >= min && n <= max && (!is_whole || n == n.floor()) => Ok(Value::Number(n)),
                _ => bad(format!("a {}number from {min} to {max}", if is_whole { "whole " } else { "" })),
            },
            Kind::ColorOrNone if raw == NONE => text(NONE),
            Kind::Color | Kind::ColorOrNone if is_hex_color(raw) => Ok(Value::Text(raw.to_ascii_uppercase())),
            Kind::Color | Kind::ColorOrNone => bad("a #RRGGBB color".into()),
            Kind::Flag => match raw {
                "true" => Ok(Value::Flag(true)),
                "false" => Ok(Value::Flag(false)),
                _ => bad("true or false".into()),
            },
            Kind::Choice(choices) if choices.contains(&raw) => text(raw),
            Kind::Choice(choices) => bad(format!("one of {}", choices.join(", "))),
        }
    }

    fn guide(&self) -> String {
        let values = match self.kind {
            Kind::Choice(choices) => format!("={}", choices.join("|")),
            Kind::Flag => "=true|false".into(),
            Kind::ColorOrNone => "=color|none".into(),
            _ => String::new(),
        };
        format!("{}{}{values}", self.name, if self.is_required { "" } else { "?" })
    }
}

/// Digits with at most a sign and a decimal point: no exponent, no spaces, no "NaN".
fn plain_number(raw: &str) -> Option<f64> {
    let digits = raw.strip_prefix(['+', '-']).unwrap_or(raw);
    let is_plain = digits.bytes().all(|b| b.is_ascii_digit() || b == b'.') && digits.bytes().any(|b| b.is_ascii_digit());
    is_plain.then(|| raw.parse().ok()).flatten()
}

fn is_hex_color(raw: &str) -> bool {
    raw.strip_prefix('#').is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Number(f64),
    Flag(bool),
}

pub struct ActionSpec {
    name: &'static str,
    purpose: &'static str,
    args: Vec<Arg>,
    /// At least one optional argument must be given, because without any the step changes nothing.
    needs_optional: bool,
}

pub fn action<const N: usize>(name: &'static str, purpose: &'static str, args: [Arg; N]) -> ActionSpec {
    ActionSpec { name, purpose, args: args.into(), needs_optional: false }
}

impl ActionSpec {
    pub fn needs_optional(mut self) -> Self {
        self.needs_optional = true;
        self
    }
}

/// Checked argument values. Holds only names the action declares, in the order it declares them.
#[derive(Clone, Debug)]
pub struct CheckedStep {
    pub source: EditStep,
    pub action: &'static str,
    pub values: Vec<(&'static str, Value)>,
}

impl CheckedStep {
    fn value(&self, name: &str) -> Option<&Value> {
        self.values.iter().find(|(n, _)| *n == name).map(|(_, v)| v)
    }
    pub fn text(&self, name: &str) -> Option<&str> {
        match self.value(name)? {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }
    pub fn number(&self, name: &str) -> Option<f64> {
        match self.value(name)? {
            Value::Number(number) => Some(*number),
            _ => None,
        }
    }
    pub fn flag(&self, name: &str) -> Option<bool> {
        match self.value(name)? {
            Value::Flag(flag) => Some(*flag),
            _ => None,
        }
    }
}

pub struct ActionSet {
    app: DesignApp,
    actions: Vec<ActionSpec>,
    pub guide: String,
}

impl ActionSet {
    pub fn new(app: DesignApp, introduction: &str, actions: impl Into<Vec<ActionSpec>>) -> Self {
        let actions = actions.into();
        let mut guide = format!("{}\nArguments marked ? are optional. Colors are #RRGGBB.", introduction.trim());
        for action in &actions {
            let args: Vec<_> = action.args.iter().map(Arg::guide).collect();
            guide += &format!("\n- {}({}): {}", action.name, args.join(", "), action.purpose);
        }
        Self { app, actions, guide }
    }

    pub fn check(&self, plan: &EditPlan) -> Outcome<Vec<CheckedStep>> {
        let reject = |detail: String| Fail::new("The edit plan has a step Fuse can't run, so nothing was changed. Ask again.", detail);
        if plan.app != self.app {
            return Err(reject(format!("The plan is for {:?}, this editor is for {:?}.", plan.app, self.app)));
        }
        if plan.steps.is_empty() || plan.steps.len() > MAX_STEPS {
            return Err(reject(format!("The plan has {} steps; 1 to {MAX_STEPS} are allowed.", plan.steps.len())));
        }
        let check =
            |(i, step): (usize, &EditStep)| self.check_step(step).map_err(|why| reject(format!("Step {} ({}): {why}", i + 1, step.action)));
        plan.steps.iter().enumerate().map(check).collect()
    }

    fn check_step(&self, step: &EditStep) -> Result<CheckedStep, String> {
        let spec = self.actions.iter().find(|a| a.name == step.action).ok_or("unknown action.")?;
        let is_known = |name: &str| spec.args.iter().any(|a| a.name == name);
        let unknown: Vec<_> = step.arguments.keys().map(String::as_str).filter(|name| !is_known(name)).collect();
        if !unknown.is_empty() {
            return Err(format!("unknown argument {}.", unknown.join(", ")));
        }
        let mut values = vec![];
        let mut has_optional = false;
        for arg in &spec.args {
            match step.arguments.get(arg.name) {
                Some(raw) => {
                    values.push((arg.name, arg.read(raw, self.app)?));
                    has_optional |= !arg.is_required;
                }
                None if arg.is_required => return Err(format!("{} is missing.", arg.name)),
                None => {}
            }
        }
        if spec.needs_optional && !has_optional {
            return Err("no change was given.".into());
        }
        if self.app == DesignApp::Blender && spec.name == "resize" && step.arguments.contains_key("factor")
            && ["width", "depth", "height"].iter().any(|&axis| step.arguments.contains_key(axis))
        {
            return Err("give factor or sizes, not both.".into());
        }
        Ok(CheckedStep { source: step.clone(), action: spec.name, values })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::power_point::ACTIONS;
    use crate::testing::{message, plan, step};

    fn check(steps: &[EditStep]) -> Outcome<Vec<CheckedStep>> {
        ACTIONS.check(&plan(DesignApp::PowerPoint, steps))
    }

    #[test]
    fn accepts_listed_actions_and_reads_values() {
        let steps = check(&[
            step("place", &[("shape", "#4"), ("x", "12.5"), ("width", "200")]),
            step("set_fill", &[("shape", "#4"), ("color", "none")]),
        ])
        .unwrap();
        assert_eq!(steps[0].number("x"), Some(12.5));
        assert_eq!(steps[0].number("y"), None);
        assert_eq!(steps[1].text("color"), Some("none"));
    }

    #[test]
    fn rejects_what_the_model_must_not_send() {
        let bad = [
            ("run_macro", "shape", "#4"),
            ("set_fill", "colour", "#FFFFFF"),
            ("set_fill", "color", "red"),
            ("set_fill", "color", "#FFFFFF; x"),
            ("set_fill", "color", "#FFFFFF\n"),
            ("place", "x", "NaN"),
            ("place", "x", "1e9"),
            ("place", "x", "12,5"),
            ("place", "x", " 5"),
            ("place", "x", "."),
            ("place", "x", "+-5"),
            ("place", "width", "0"),
            ("place", "width", "999999"),
            ("set_font", "bold", "yes"),
            ("set_font", "align", "middle"),
            ("set_font", "size", "-4"),
            ("set_font", "font", "a\0b"),
            ("set_order", "to", "FRONT"),
        ];
        for (action, name, value) in bad {
            let said = message(check(&[step(action, &[("shape", "#4"), (name, value)])]));
            assert!(said.contains("nothing was changed"), "{action} {name}={value}: {said}");
        }
    }

    #[test]
    fn an_explicit_blender_object_name_cannot_be_blank() {
        let add = step("add_object", &[("kind", "cube"), ("x", "0"), ("y", "0"), ("z", "0"), ("name", " ")]);
        assert!(crate::blender::ACTIONS.check(&plan(DesignApp::Blender, &[add])).is_err());
    }

    #[test]
    fn a_mixed_blender_resize_rejects_the_whole_plan() {
        let check = |steps: &[EditStep]| crate::blender::ACTIONS.check(&plan(DesignApp::Blender, steps));
        for axis in ["width", "depth", "height"] {
            let first = step("move", &[("object", "Cube"), ("x", "1")]);
            let resize = step("resize", &[("object", "Cube"), (axis, "3"), ("factor", "2")]);
            assert!(check(&[first, resize]).is_err());
        }
        let by = step("resize", &[("object", "Cube"), ("factor", "2")]);
        let to = step("resize", &[("object", "Cube"), ("width", "3"), ("height", "4")]);
        assert_eq!(check(&[by, to]).unwrap().len(), 2);
    }

    #[test]
    fn rejects_steps_that_lack_something() {
        assert!(check(&[step("set_fill", &[("color", "#FFFFFF")])]).is_err());
        assert!(check(&[step("place", &[("shape", "#4")])]).is_err());
        assert!(check(&[step("set_text", &[("shape", "#4"), ("text", "  ")])]).is_err());
    }

    #[test]
    fn rejects_plans_for_another_app_and_plans_of_the_wrong_length() {
        let delete = step("delete", &[("shape", "#4")]);
        assert!(ACTIONS.check(&plan(DesignApp::Blender, std::slice::from_ref(&delete))).is_err());
        assert!(check(&[]).is_err());
        assert!(check(&vec![delete.clone(); MAX_STEPS + 1]).is_err());
        assert_eq!(check(&vec![delete; MAX_STEPS]).unwrap().len(), MAX_STEPS);
    }

    #[test]
    fn guide_names_every_action_and_marks_optional_arguments() {
        let guide = &ACTIONS.guide;
        assert!(guide.contains("- set_text(shape, text, row?, column?):"));
        assert!(guide.contains("to=front|back"));
        assert!(guide.contains("color=color|none"));
        assert_eq!(guide.matches("\n- ").count(), ACTIONS.actions.len());
    }

    #[test]
    fn a_rejection_says_which_step_and_why() {
        let Err(Fail::Because { detail, .. }) =
            check(&[step("delete", &[("shape", "#4")]), step("place", &[("shape", "#4"), ("width", "0")])])
        else {
            panic!("accepted")
        };
        assert_eq!(detail, "Step 2 (place): width must be a number from 1 to 5000.");
    }
}
