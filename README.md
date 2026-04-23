# Ferment

A fermentation tracker that models each batch as a thermodynamic system. Built in Rust with a terminal UI (TUI).

## Features

- **Entropy tracker** — flavor complexity computed from taste-note vocabulary diversity (Shannon entropy)
- **Phase transition predictor** — logistic-growth heuristic predicting peak ripeness
- **Microbial succession timeline** — simple state machine showing dominant microbes (LAB → yeasts → acetobacter)
- **Competitive exclusion / contamination score** — heuristic risk assessment based on temperature, pH, and oxygen exposure

## Install

```bash
cargo install --path .
```

## Usage

### TUI (interactive terminal)

```bash
ferment
```

Keys:
- `↑` / `↓` — navigate batches
- `Enter` — view batch details
- `a` — add log entry to selected batch
- `n` — create new batch
- `q` — quit / back

### CLI (non-TTY / scripts)

```bash
# List all batches as JSON
ferment --list

# Print summary for a batch
ferment --summary "batch_name"

# Add a log entry
ferment --add-log "batch_name" --temperature 22 --ph 4.5 --notes "sour, crunchy" --appearance "bright"
```

## Data

Batches are stored as JSON files in `~/.ferment/batches/`.

## Tests

```bash
cargo test
```

## License

MIT
