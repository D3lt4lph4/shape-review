//! The routes of the HTTP contract: a method, an address and perhaps a query, with what each
//! comes from.

mod http_method;
mod http_route;

pub use self::http_method::HttpMethod;
pub use self::http_route::HttpRoute;
