//! LifeDash core: domain logic shared by the desktop and Android apps.

pub mod bills;
pub mod entry;
pub mod goals;
pub mod gym;
pub mod health;
pub mod invest;
pub mod invest_nav;
pub mod iou;
pub mod ledger;
pub mod money;
pub mod notes;
pub mod plan;
pub mod reading;
pub mod rules;
pub mod store;
pub mod tasks;
#[cfg(test)]
mod upgrade_tests;
pub mod workbook;
