//! Stand-in for the `tun-tap` crate. Browsers have no TUN device, so "sending"
//! a packet keeps it here until the page collects it.
use std::cell::RefCell;

#[derive(Default)]
pub struct Iface {
    sent: RefCell<Option<Vec<u8>>>,
}

impl Iface {
    pub fn send(&self, buf: &[u8]) -> std::io::Result<usize> {
        *self.sent.borrow_mut() = Some(buf.to_vec());
        Ok(buf.len())
    }

    pub fn take_sent(&self) -> Option<Vec<u8>> {
        self.sent.borrow_mut().take()
    }
}
