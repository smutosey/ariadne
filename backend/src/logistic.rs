//! Multinomial classifier over frozen encoder features.
use linfa::{Dataset, traits::Fit};
use linfa_logistic::{MultiFittedLogisticRegression, MultiLogisticRegression};
use ndarray::{Array1, Array2, Axis};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Classifier(MultiFittedLogisticRegression<f64, String>);

pub fn fit(vectors: &[Vec<f32>], classes: &[String]) -> Result<Classifier, String> {
    let width = vectors.first().map_or(0, Vec::len);
    if width == 0 || vectors.len() != classes.len() {
        return Err("expected nonempty vectors and one label per vector".into());
    }
    if classes.iter().any(|label| label.trim().is_empty())
        || classes.iter().all(|label| label == &classes[0])
    {
        return Err("expected at least two distinct nonempty classes".into());
    }
    if vectors
        .iter()
        .any(|v| v.len() != width || v.iter().any(|x| !x.is_finite()))
    {
        return Err("expected finite vectors of equal dimension".into());
    }

    // Keep the encoder interface in f32, using f64 for the solver.
    let records = Array2::from_shape_fn((vectors.len(), width), |(i, j)| f64::from(vectors[i][j]));
    let data = Dataset::new(records, Array1::from_vec(classes.to_vec()));
    MultiLogisticRegression::default()
        .fit(&data)
        .map(Classifier)
        .map_err(|error| format!("Linfa training failed: {error}"))
}

impl Classifier {
    /// Invalid inputs return an empty class and zero confidence for manual review.
    pub fn predict(&self, vector: &[f32]) -> (String, f32) {
        let model = &self.0;
        if vector.len() != model.params().nrows()
            || vector.iter().any(|x| !x.is_finite())
            || model.params().ncols() != model.classes().len()
            || model.intercept().len() != model.classes().len()
        {
            return (String::new(), 0.0);
        }
        let row = Array1::from_iter(vector.iter().copied().map(f64::from)).insert_axis(Axis(0));
        let probabilities = model.predict_probabilities(&row);
        let mut best = ("", 0.0);
        for (class, &p) in model.classes().iter().zip(&probabilities) {
            if !(0.0..=1.0).contains(&p) {
                return (String::new(), 0.0);
            }
            if p > best.1 || (p == best.1 && class.as_str() < best.0) {
                best = (class.as_str(), p);
            }
        }
        (best.0.to_owned(), best.1 as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_three_classes_and_survives_reload() {
        let vectors = vec![vec![1., 0., 0.], vec![0., 1., 0.], vec![0., 0., 1.]];
        let labels = ["W2", "E1", "F1"].map(String::from);
        let fitted = fit(&vectors, &labels).unwrap();
        let bytes = serde_json::to_vec(&fitted).unwrap();
        let loaded: Classifier = serde_json::from_slice(&bytes).unwrap();
        for (vector, expected) in vectors.iter().zip(labels) {
            let (label, score) = loaded.predict(vector);
            assert_eq!(label, expected);
            assert!(score > 1.0 / 3.0 && score <= 1.0);
            assert_eq!((label, score), fitted.predict(vector));
        }
        assert_eq!(loaded.predict(&[0.]), (String::new(), 0.0));
        assert_eq!(loaded.predict(&[f32::NAN; 3]), (String::new(), 0.0));
    }

    #[test]
    fn rejects_invalid_training_examples() {
        let labels = ["a", "b"].map(String::from);
        assert!(fit(&[], &[]).is_err());
        assert!(fit(&[vec![1.]], &labels).is_err());
        assert!(fit(&[vec![1.], vec![1., 2.]], &labels).is_err());
        assert!(fit(&[vec![1.], vec![f32::INFINITY]], &labels).is_err());
        assert!(fit(&[vec![1.], vec![2.]], &["a".into(), "a".into()]).is_err());
    }
}
