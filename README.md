# rgrid

**The European grid in your terminal.**

Three-pane TUI over the European generation mix (solar, wind, nuclear, gas, coal, hydro) backed by a public OPSD CSV mirror, with a Claude-powered chat pane that has tool access to the cached data.

```
┌─ countries ─┐┌─ Germany — gen mix MWh — 2020-09-06 → 2020-10-05 — 30d — renewables 47% ─┐┌─ chat ──────┐
│ ▶ DE Germany││ ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓ ││ you  share of │
│   FR France ││ ▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒ ││ wind DE last │
│   ES Spain  ││ ░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░ ││ 30 days?      │
│   IT Italy  ││                                                                            ││ tool query_g  │
│   GB UK     ││                                                                            ││ rgrid 21% wnd │
└─────────────┘└────────────────────────────────────────────────────────────────────────────┘└───────────────┘
 ■ solar ■ wind ■ hydro ■ nuclear ■ gas ■ coal   tab · ↑↓ country · [/] window · space cmp · e export · i ask · q
```

## Install

```sh
cargo install rgrid
```

Or grab a signed binary from [the releases page](https://github.com/defnalk/rgrid/releases). Each artifact is shipped with a `.sig` and a Fulcio `.pem` from sigstore (cosign keyless), verifiable with:

```sh
cosign verify-blob \
  --certificate rgrid-x86_64-unknown-linux-gnu.tar.gz.pem \
  --signature   rgrid-x86_64-unknown-linux-gnu.tar.gz.sig \
  --certificate-identity-regexp 'https://github.com/defnalk/rgrid/.*' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  rgrid-x86_64-unknown-linux-gnu.tar.gz
```

## Usage

```sh
# 1. populate the cache (~/.cache/rgrid)
rgrid sync

# 2. open the TUI
rgrid

# 3. or ask one-shot
export ANTHROPIC_API_KEY=sk-ant-...
rgrid ask --country DE "what was the renewables share last week?"
```

### Keys

| key         | action                                              |
|-------------|-----------------------------------------------------|
| `↑` / `↓`   | move country selection                              |
| `tab`       | cycle pane focus                                    |
| `[` / `]`   | shrink / grow time window (7 / 30 / 90 / 180 days)  |
| `space`     | toggle current country into the compare set        |
| `e`         | export current country/window to CSV in `~/Downloads` |
| `i`         | start composing a chat message                      |
| `enter`     | send message                                        |
| `esc`       | cancel composing                                    |
| `q`         | quit                                                |

### Compare mode

Press `space` on two or more countries and the chart switches from a stacked
generation-mix view to an overlay that plots each country's *total* daily MWh
as its own line. Press `space` again on a country to drop it. Renewables share
in the title and CSV export both follow the focused country.

### Demo

[![asciicast](https://asciinema.org/a/REPLACE_WITH_CAST_ID.svg)](https://asciinema.org/a/REPLACE_WITH_CAST_ID)

To re-record:

```sh
asciinema rec assets/demo.cast --command "rgrid"
```

## Data source

By default rgrid pulls the [Open Power System Data](https://open-power-system-data.org/) hourly time-series CSV (release `2020-10-06`), aggregates it to daily MWh per country, and caches it in `~/.cache/rgrid/dataset.json`. To swap in a fresher mirror or your own export:

```sh
rgrid sync --source https://example.org/your_mirror.csv
```

OPSD is a real public mirror of ENTSO-E transparency data. It stops in 2020. For live ENTSO-E you can point `--source` at any CSV that follows the OPSD wide-format column convention (`<CC>_<metric>_generation_actual`).

## Claude integration

The chat pane talks to `claude-sonnet-4-6` over the [Messages API](https://docs.claude.com/en/api/messages) with streaming. It has one tool:

```text
query_grid(country: "DE", metric: "solar"|"wind"|"nuclear"|"gas"|"coal"|"hydro"|"total", since: "YYYY-MM-DD")
```

The tool reads the cached dataset and returns a JSON time-series — Claude is instructed to cite numbers in MWh and short date ranges.

Set `ANTHROPIC_API_KEY` to enable the chat pane. Without it, the TUI still renders the country list and the chart.

## What's next

- Live ENTSO-E pull (the OPSD CSV is frozen at 2020-10-06)
- Per-country CO₂-intensity overlay (g/kWh) using a fuel-mix factor table
- `rgrid diff DE FR` one-shot to print a side-by-side renewables comparison
- Asciinema cast for the README (`assets/demo.cast` placeholder still wired
  to a `REPLACE_WITH_CAST_ID`)
- Make the chart axis labels real (currently the canvas has no tick marks)

## Quality

- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings` — pedantic + `unsafe_code = forbid`
- `cargo nextest run` — unit + integration
- CI matrix on linux + macos
- `release.yml` builds four targets (linux x86_64, linux aarch64, darwin x86_64, darwin aarch64), signs each with cosign keyless OIDC, and on a `v*` tag publishes the artifacts to GitHub Releases and the crate to crates.io (needs `CARGO_REGISTRY_TOKEN`)

## License

MIT or Apache-2.0, at your option.
