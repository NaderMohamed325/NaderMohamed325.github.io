#[derive(Debug, Hash, Clone, PartialEq, Eq, Copy)]
pub struct ConnectionKey {
    pub(crate) src_ip: u32,
    pub(crate) src_port: u16,
    pub(crate) dst_ip: u32,
    pub(crate) dst_port: u16,
}

impl ConnectionKey {
    pub fn new(src_ip: u32, src_port: u16, dst_ip: u32, dst_port: u16) -> Self {
        Self {
            src_ip,
            src_port,
            dst_ip,
            dst_port,
        }
    }
}

