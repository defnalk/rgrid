pub mod client;
pub mod tools;

pub use client::{ChatMessage, ClaudeClient, Role, StreamEvent};
pub use tools::{query_grid, QueryGridArgs, ToolSchema};

pub const DEFAULT_MODEL: &str = "claude-sonnet-4-6";

pub const SYSTEM_PROMPT: &str = "You are rgrid, an analyst for the European electricity grid. \
You have access to a tool called query_grid(country, metric, since) that returns the daily \
generation for the requested metric (solar, wind, nuclear, gas, coal, hydro) for a country \
since the given ISO date. Use it for any data-grounded answer. Cite numbers with units (MWh) \
and short date ranges. Be concise and quantitative. If the user is vague, pick the country \
currently selected in the UI as the default.";
