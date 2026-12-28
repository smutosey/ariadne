use std::io::{self, BufRead};

fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0.0; 8];
    for (x, y) in a.chunks_exact(8).zip(b.chunks_exact(8)) {
        for j in 0..8 {
            lanes[j] += x[j] * y[j];
        }
    }
    lanes.iter().sum()
}

fn main() {
    let bytes = std::fs::read("vectors.bin").unwrap();
    let data: Vec<f32> = bytes.chunks_exact(4)
        .map(|b| f32::from_ne_bytes(b.try_into().unwrap()))
        .collect();
    drop(bytes);
    assert_eq!(data.len(), 50055 * 384);
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let args: Vec<usize> = line.split_whitespace().map(|s| s.parse().unwrap()).collect();
        let start = (50000 + args[0]) * 384;
        let query = &data[start..start + 384];
        let mut best = [(f32::NEG_INFINITY, 0); 3];
        for (i, v) in data.chunks_exact(384).take(50000).enumerate() {
            let id = i + 1;
            if (args[1] > 0 && id % 7 == 0) || (args[1] == 2 && id % 40 != args[0] % 40) {
                continue;
            }
            let score = dot(query, v);
            if score > best[2].0 {
                best[2] = (score, id);
                for j in [2, 1] {
                    if best[j].0 > best[j - 1].0 {
                        best.swap(j, j - 1);
                    }
                }
            }
        }
        println!("{:?}", best.map(|p| p.1));
    }
}
