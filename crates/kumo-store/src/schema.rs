mod migrations;
mod runner;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use migrations::MIGRATIONS;
pub(crate) use runner::{configure_pragmas, run_migrations};
