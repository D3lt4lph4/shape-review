//! The routes that follow from the models: a method and an address, with what each comes from.

mod address;
mod http_method;
mod http_route;

pub(super) use self::address::{address_of, reading_address_of_variable};
pub use self::http_method::HttpMethod;
pub use self::http_route::HttpRoute;
