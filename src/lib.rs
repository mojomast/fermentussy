use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LogEntry {
    pub date: NaiveDate,
    pub temperature: f64,
    pub ph: Option<f64>,
    pub taste_notes: String,
    pub appearance: String,
    pub oxygen_exposed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Batch {
    pub name: String,
    pub batch_type: String,
    pub start_date: NaiveDate,
    pub logs: Vec<LogEntry>,
}

impl Batch {
    pub fn days_elapsed(&self) -> u32 {
        let today = Local::now().naive_local().date();
        today.signed_duration_since(self.start_date).num_days().max(0) as u32
    }

    pub fn latest_ph(&self) -> Option<f64> {
        self.logs.iter().filter_map(|l| l.ph).last()
    }

    pub fn latest_temp(&self) -> Option<f64> {
        self.logs.iter().map(|l| l.temperature).last()
    }

    pub fn latest_oxygen_exposed(&self) -> bool {
        self.logs.iter().map(|l| l.oxygen_exposed).last().unwrap_or(false)
    }
}

pub fn data_dir() -> PathBuf {
    let mut path = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    path.push(".ferment");
    path.push("batches");
    path
}

pub fn ensure_data_dir() -> std::io::Result<PathBuf> {
    let dir = data_dir();
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn batch_path(name: &str) -> PathBuf {
    let mut path = data_dir();
    path.push(format!("{}.json", name));
    path
}

pub fn load_batch(name: &str) -> std::io::Result<Batch> {
    let path = batch_path(name);
    let contents = fs::read_to_string(path)?;
    let batch: Batch = serde_json::from_str(&contents)?;
    Ok(batch)
}

pub fn save_batch(batch: &Batch) -> std::io::Result<()> {
    ensure_data_dir()?;
    let path = batch_path(&batch.name);
    let contents = serde_json::to_string_pretty(batch)?;
    fs::write(path, contents)?;
    Ok(())
}

pub fn list_batches() -> std::io::Result<Vec<Batch>> {
    let dir = ensure_data_dir()?;
    let mut batches = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            let contents = fs::read_to_string(&path)?;
            if let Ok(batch) = serde_json::from_str::<Batch>(&contents) {
                batches.push(batch);
            }
        }
    }
    batches.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(batches)
}

/// Compute Shannon entropy of taste-note vocabulary.
/// Notes are comma-separated words/phrases.
pub fn compute_entropy(notes: &[String]) -> f64 {
    if notes.is_empty() {
        return 0.0;
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut total = 0usize;
    for note in notes {
        for word in note.split(|c: char| c == ',' || c == ' ' || c == ';') {
            let w = word.trim().to_lowercase();
            if !w.is_empty() {
                *counts.entry(w).or_insert(0) += 1;
                total += 1;
            }
        }
    }
    if total == 0 {
        return 0.0;
    }
    counts.values().fold(0.0, |acc, &count| {
        let p = count as f64 / total as f64;
        acc - p * p.log2()
    })
}

/// Predict peak ripeness using a simple logistic model.
/// We assume peak when entropy growth slows (inflection of complexity).
/// With limited data, we use a heuristic based on days + log count.
pub fn predict_peak_ripeness(batch: &Batch) -> String {
    let days = batch.days_elapsed();
    let log_count = batch.logs.len();
    let entropy = compute_entropy(&batch.logs.iter().map(|l| l.taste_notes.clone()).collect::<Vec<_>>());

    // Heuristic: typical ferments peak around 3-14 days depending on type
    let typical_peak = match batch.batch_type.to_lowercase().as_str() {
        "kimchi" => 7,
        "sourdough" => 3,
        "kombucha" => 10,
        "kefir" => 2,
        _ => 7,
    };

    if days >= typical_peak && entropy > 1.5 && log_count >= 2 {
        return format!("Peak reached around day {}", typical_peak);
    }

    let remaining = if days < typical_peak {
        typical_peak - days
    } else {
        1
    };
    format!("Peak ripeness in ~{} days", remaining)
}

/// Simple microbial succession state machine.
pub fn microbial_stage(days: u32, ph: Option<f64>) -> &'static str {
    match ph {
        Some(p) if p < 3.8 => "Acetobacter / Mature acid phase",
        Some(p) if p < 4.5 => "Yeasts / Secondary fermentation",
        _ if days < 2 => "Initial lag / Aerobic bacteria",
        _ => "LAB / Primary fermentation",
    }
}

/// Heuristic contamination likelihood score 0-100.
pub fn contamination_score(temp: f64, ph: Option<f64>, oxygen_exposed: bool) -> u8 {
    let mut score = 0u8;

    // Temperature: too warm (>28C) favors pathogens/molds
    if temp > 28.0 {
        score += 30;
    } else if temp > 24.0 {
        score += 15;
    }

    // pH: above 4.6 is danger zone for botulism / unwanted bacteria
    if let Some(p) = ph {
        if p > 5.0 {
            score += 35;
        } else if p > 4.6 {
            score += 20;
        } else if p < 3.8 {
            score = score.saturating_sub(10);
        }
    } else {
        // Unknown pH is slightly riskier
        score += 10;
    }

    // Oxygen: aerobic exposure increases mold risk
    if oxygen_exposed {
        score += 25;
    }

    score.min(100)
}

pub fn contamination_level(score: u8) -> &'static str {
    match score {
        0..=20 => "Low",
        21..=50 => "Medium",
        _ => "High",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_entropy_empty() {
        assert_eq!(compute_entropy(&[]), 0.0);
    }

    #[test]
    fn test_entropy_single_word() {
        assert_eq!(compute_entropy(&["sour".to_string()]), 0.0);
    }

    #[test]
    fn test_entropy_two_words() {
        let notes = vec!["sour, crunchy".to_string()];
        let e = compute_entropy(&notes);
        assert!(e > 0.9 && e < 1.1);
    }

    #[test]
    fn test_entropy_multiple_notes() {
        let notes = vec![
            "sour, crunchy".to_string(),
            "sour, tangy".to_string(),
        ];
        let e = compute_entropy(&notes);
        assert!(e > 1.4 && e < 1.6);
    }

    #[test]
    fn test_microbial_stage_initial() {
        assert_eq!(microbial_stage(1, Some(6.0)), "Initial lag / Aerobic bacteria");
    }

    #[test]
    fn test_microbial_stage_lab() {
        assert_eq!(microbial_stage(3, Some(5.0)), "LAB / Primary fermentation");
    }

    #[test]
    fn test_microbial_stage_yeast() {
        assert_eq!(microbial_stage(5, Some(4.3)), "Yeasts / Secondary fermentation");
    }

    #[test]
    fn test_microbial_stage_acetobacter() {
        assert_eq!(microbial_stage(10, Some(3.5)), "Acetobacter / Mature acid phase");
    }

    #[test]
    fn test_contamination_low() {
        let score = contamination_score(18.0, Some(3.5), false);
        assert!(score <= 20);
    }

    #[test]
    fn test_contamination_medium() {
        let score = contamination_score(25.0, Some(4.8), false);
        assert!(score > 20 && score <= 50);
    }

    #[test]
    fn test_contamination_high() {
        let score = contamination_score(30.0, Some(5.5), true);
        assert!(score > 50);
    }

    #[test]
    fn test_contamination_level() {
        assert_eq!(contamination_level(10), "Low");
        assert_eq!(contamination_level(35), "Medium");
        assert_eq!(contamination_level(80), "High");
    }

    #[test]
    fn test_batch_json_roundtrip() {
        let batch = Batch {
            name: "test-batch".to_string(),
            batch_type: "kimchi".to_string(),
            start_date: NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
            logs: vec![LogEntry {
                date: NaiveDate::from_ymd_opt(2024, 1, 2).unwrap(),
                temperature: 20.0,
                ph: Some(4.5),
                taste_notes: "sour".to_string(),
                appearance: "bright".to_string(),
                oxygen_exposed: false,
            }],
        };
        let json = serde_json::to_string(&batch).unwrap();
        let parsed: Batch = serde_json::from_str(&json).unwrap();
        assert_eq!(batch, parsed);
    }

    #[test]
    fn test_predict_peak_ripeness() {
        let batch = Batch {
            name: "k1".to_string(),
            batch_type: "kimchi".to_string(),
            start_date: Local::now().naive_local().date(),
            logs: vec![],
        };
        let msg = predict_peak_ripeness(&batch);
        assert!(msg.contains("days"));
    }
}
