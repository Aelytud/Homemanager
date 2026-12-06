//! Homemanager HTTP + WebSocket API (`/api/v1`). Authentication, health, metrics and the HTTP
//! stack come from the Kronos platform crates.

pub mod routes;
pub mod state;

pub use routes::router;
pub use state::AppState;
