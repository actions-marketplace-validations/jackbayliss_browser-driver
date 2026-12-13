//! A fast browser driver: CDP straight to Chrome, with waits and checks running inside the page.

mod browser;
mod connection;
mod keys;
mod page;
mod remote;

pub use browser::{Browser, LaunchOptions};
pub use keys::Keys;
pub use page::{ClickOptions, DragTarget, Page, Step};
pub use remote::serve;
