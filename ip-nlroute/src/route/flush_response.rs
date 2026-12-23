#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteFlushResponse {
    pub routes_flushed: usize,
}
