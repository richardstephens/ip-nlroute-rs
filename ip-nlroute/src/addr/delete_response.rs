/// Confirmation that an address was deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddrDeleteResponse {
    /// Index of the interface the address was removed from.
    pub if_index: u32,
}
