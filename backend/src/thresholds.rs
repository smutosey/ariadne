//! Manual similarity cutoffs, kept separate from the model's calibrated defaults.
//! Each omitted cutoff inherits independently from the next layer.
//!
//! ```json
//! {"normal":0.55,"raised":0.8,"per_class":{"W1":{"normal":0.7},"F1":{"raised":0.9}}}
//! ```

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    // The workspace permits setting only a lower bound. CLI policies remain strict.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) auto_raise: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normal: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raised: Option<f32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub per_class: BTreeMap<String, Override>,
}

#[derive(Default, Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Override {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normal: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raised: Option<f32>,
}

fn checked(scope: &str, normal: f32, raised: f32) -> Result<(f32, f32), String> {
    if !(0.0..=1.0).contains(&normal) || !(normal..=1.0).contains(&raised) {
        return Err(format!("{scope}: expected 0 <= normal <= raised <= 1"));
    }
    Ok((normal, raised))
}

#[derive(Clone, Copy)]
pub(crate) struct Cutoff {
    pub value: f32,
    pub source: &'static str,
}

impl Policy {
    fn apply(
        &self,
        normal: Cutoff,
        raised: Cutoff,
        values: Override,
        scope: &'static str,
    ) -> Result<(Cutoff, Cutoff), String> {
        let normal = values.normal.map_or(normal, |value| Cutoff {
            value,
            source: scope,
        });
        let mut raised = values.raised.map_or(raised, |value| Cutoff {
            value,
            source: scope,
        });
        // Only a missing raised override may follow a higher manual normal cutoff.
        if self.auto_raise
            && self.raised.is_none()
            && values.raised.is_none()
            && normal.value > raised.value
        {
            raised = normal;
        }
        checked(scope, normal.value, raised.value)?;
        Ok((normal, raised))
    }

    fn project(
        &self,
        normal: f32,
        raised: f32,
        source: &'static str,
    ) -> Result<(Cutoff, Cutoff), String> {
        checked("model thresholds", normal, raised)?;
        self.apply(
            Cutoff {
                value: normal,
                source,
            },
            Cutoff {
                value: raised,
                source,
            },
            Override {
                normal: self.normal,
                raised: self.raised,
            },
            "project",
        )
    }

    pub(crate) fn effective(
        &self,
        class: &str,
        normal: f32,
        raised: f32,
        source: &'static str,
    ) -> Result<(Cutoff, Cutoff), String> {
        let (normal, raised) = self.project(normal, raised, source)?;
        match self.per_class.get(class) {
            None => Ok((normal, raised)),
            Some(values) => self.apply(normal, raised, values.clone(), "class"),
        }
    }

    /// Resolve against the current model. Validate the class catalog at load time.
    pub fn resolve(&self, class: &str, normal: f32, raised: f32) -> Result<(f32, f32), String> {
        let (normal, raised) = self.effective(class, normal, raised, "model")?;
        Ok((normal.value, raised.value))
    }

    /// Check the entire policy before activation, including after a model change.
    pub fn validate(
        &self,
        classes: impl Iterator<Item = String>,
        normal: f32,
        raised: f32,
    ) -> Result<(), String> {
        self.project(normal, raised, "model")?;
        let known: BTreeSet<_> = classes.collect();
        for class in self.per_class.keys() {
            if !known.contains(class) {
                return Err("per_class contains an unknown class ID".into());
            }
            self.resolve(class, normal, raised)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> impl Iterator<Item = String> {
        ["W1", "W2"].into_iter().map(String::from)
    }

    #[test]
    fn independent_overrides_apply_only_to_their_class() {
        let mut policy: Policy = serde_json::from_str(
            r#"{"normal":0.4,"raised":0.7,"per_class":{"W1":{"normal":0.6,"raised":0.9}}}"#,
        )
        .unwrap();
        policy.validate(catalog(), 0.3, 0.8).unwrap();
        let a = policy.resolve("W1", 0.3, 0.8).unwrap();
        let b = policy.resolve("W2", 0.3, 0.8).unwrap();
        assert!(0.5 < a.0 && 0.5 >= b.0);
        assert!(0.8 < a.1 && 0.8 >= b.1);
        policy.per_class.get_mut("W1").unwrap().normal = None;
        assert_eq!(policy.resolve("W1", 0.3, 0.8).unwrap(), (0.4, 0.9));
        policy.per_class.remove("W1");
        assert_eq!(policy.resolve("W1", 0.3, 0.8).unwrap(), b);
    }

    #[test]
    fn round_trip_and_retraining_do_not_freeze_inherited_values() {
        let input = r#"{"normal":0.5,"per_class":{"W1":{"raised":0.95}}}"#;
        let mut policy: Policy = serde_json::from_str(input).unwrap();
        assert_eq!(serde_json::to_string(&policy).unwrap(), input);
        for base in [(0.2, 0.7), (0.3, 0.8)] {
            assert_eq!(policy.resolve("W1", base.0, base.1).unwrap(), (0.5, 0.95));
            assert_eq!(policy.resolve("W2", base.0, base.1).unwrap(), (0.5, base.1));
        }
        policy.normal = None;
        policy.per_class.clear();
        assert_eq!(policy.resolve("W1", 0.3, 0.8).unwrap(), (0.3, 0.8));
    }

    #[test]
    fn reject_unknown_keys_and_invalid_inherited_pairs() {
        for input in [
            r#"{"unknown":0.2}"#,
            r#"{"per_class":{"W1":{"raise":0.4}}}"#,
        ] {
            assert!(serde_json::from_str::<Policy>(input).is_err());
        }
        for input in [
            r#"{"per_class":{"W3":{}}}"#,
            r#"{"normal":0.9,"per_class":{"W1":{"raised":1.0}}}"#,
            r#"{"normal":0.6,"per_class":{"W2":{"raised":0.5}}}"#,
            r#"{"per_class":{"W2":{"normal":0.85}}}"#,
            r#"{"normal":-0.1}"#,
            r#"{"per_class":{"W1":{"raised":1.2}}}"#,
        ] {
            let policy: Policy = serde_json::from_str(input).unwrap();
            assert!(policy.validate(catalog(), 0.3, 0.8).is_err());
        }
    }

    #[test]
    fn inclusive_bounds_and_non_finite_inputs() {
        let policy: Policy = serde_json::from_str("{}").unwrap();
        for (normal, raised) in [(0.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            policy.validate(catalog(), normal, raised).unwrap();
        }
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(policy.resolve("W1", value, 1.0).is_err());
            assert!(policy.resolve("W1", 0.0, value).is_err());
        }
    }
}
