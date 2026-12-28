use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdout, Command, Stdio};

#[derive(Clone, Serialize, Deserialize)]
pub enum Encoder {
    Tfidf {
        grams: bool,
        #[serde(default)]
        mixed: bool,
        terms: BTreeMap<String, (usize, f32)>,
    },
    E5,
}

fn tokens(text: &str, grams: bool, mixed: bool) -> Vec<String> {
    if mixed {
        let words = tokens(text, false, false)
            .into_iter()
            .map(|w| format!("w:{w}"));
        return words
            .chain(
                tokens(text, true, false)
                    .into_iter()
                    .map(|g| format!("g:{g}")),
            )
            .collect();
    }
    let lower = text.to_lowercase();
    let words = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty());
    if !grams {
        return words.map(String::from).collect();
    }
    words
        .flat_map(|word| {
            let chars: Vec<_> = format!("^{word}$").chars().collect();
            chars
                .windows(3)
                .map(|w| w.iter().collect::<String>())
                .collect::<Vec<_>>()
        })
        .collect()
}

impl Encoder {
    #[cfg(test)]
    pub fn fit(train: &[String], grams: bool) -> Self {
        Self::fit_terms(train, grams, false, 1)
    }
    pub fn fit_terms(train: &[String], grams: bool, mixed: bool, min_df: usize) -> Self {
        let mut df = BTreeMap::new();
        for text in train {
            for term in tokens(text, grams, mixed)
                .into_iter()
                .collect::<BTreeSet<_>>()
            {
                *df.entry(term).or_insert(0usize) += 1;
            }
        }
        let terms = df
            .into_iter()
            .filter(|(_, count)| *count >= min_df)
            .enumerate()
            .map(|(i, (key, n))| {
                let weight = (((1 + train.len()) as f32) / ((1 + n) as f32)).ln() + 1.;
                (key, (i, weight))
            })
            .collect();
        Self::Tfidf {
            grams,
            terms,
            mixed,
        }
    }

    pub fn encode(
        &self,
        texts: &[String],
        worker: &mut Option<Worker>,
    ) -> Result<Vec<Vec<f32>>, String> {
        match self {
            Self::E5 => {
                if worker.is_none() {
                    *worker = Some(Worker::start()?)
                }
                worker.as_mut().unwrap().encode(texts)
            }
            Self::Tfidf {
                grams,
                terms,
                mixed,
            } => Ok(texts
                .iter()
                .map(|text| {
                    let mut v = vec![0f32; terms.len()];
                    for t in tokens(text, *grams, *mixed) {
                        if let Some(&(i, w)) = terms.get(&t) {
                            v[i] += w
                        }
                    }
                    let norm = dot(&v, &v).sqrt();
                    if norm > 0. {
                        for x in &mut v {
                            *x /= norm
                        }
                    }
                    v
                })
                .collect()),
        }
    }
}

pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

pub struct Worker {
    child: Child,
    output: BufReader<ChildStdout>,
}

impl Worker {
    fn start() -> Result<Self, String> {
        let python = std::env::var_os("ARIADNE_PYTHON").ok_or("Set ARIADNE_PYTHON for E5")?;
        Self::start_with(python)
    }
    fn start_with(python: std::ffi::OsString) -> Result<Self, String> {
        let mut child = Command::new(python)
            .env_remove("ARIADNE_JIRA_KEY")
            .env_remove("ARIADNE_JIRA_TARGETS")
            .args(["-I", "-u", "ml/encoder.py", ".local/e5"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| "Cannot start local encoder")?;
        let output = BufReader::new(child.stdout.take().unwrap());
        Ok(Self { child, output })
    }
    fn encode(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        let input = self.child.stdin.as_mut().unwrap();
        let data = serde_json::to_string(texts).map_err(|_| "Encoding failed")?;
        writeln!(input, "{data}")
            .and_then(|_| input.flush())
            .map_err(|_| "Encoder offline")?;
        let mut line = String::new();
        self.output
            .read_line(&mut line)
            .map_err(|_| "Encoder read failed")?;
        let vectors: Vec<Vec<f32>> =
            serde_json::from_str(&line).map_err(|_| "Invalid encoder response")?;
        if vectors.len() != texts.len()
            || vectors
                .iter()
                .any(|v| v.len() != 384 || !(0.999..=1.001).contains(&dot(v, v)))
        {
            return Err("Invalid embedding dimensions or norm".into());
        }
        Ok(vectors)
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// A review-only Python runtime does not switch on E5 classification.
// Deduplicate exact inputs within this scan, keeping the original row order.
pub fn review_vectors(texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
    let python = std::env::var_os("ARIADNE_REVIEW_PYTHON")
        .or_else(|| std::env::var_os("ARIADNE_PYTHON"))
        .ok_or("Local E5 review unavailable")?;
    let mut worker = Worker::start_with(python)?;
    let mut unique = BTreeMap::new();
    let mut positions = vec![];
    let mut inputs = vec![];
    for text in texts {
        let id = *unique.entry(text.as_str()).or_insert_with(|| {
            inputs.push(text.clone());
            inputs.len() - 1
        });
        positions.push(id);
    }
    let mut vectors = Vec::with_capacity(inputs.len());
    for batch in inputs.chunks(64) {
        vectors.extend(worker.encode(batch)?);
    }
    if vectors.len() == texts.len() {
        return Ok(vectors);
    }
    Ok(positions
        .into_iter()
        .map(|id| vectors[id].clone())
        .collect())
}
