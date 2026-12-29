use crate::ip_header::prepare_ipv4_reply;
use crate::tcp_state::TcpState;
use rand::random;

const DEFAULT_RECV_WINDOW: u32 = 65_535;

pub struct Connection {
    pub state: TcpState,
    pub send_next: u32,
    pub recv_next: u32,
    pub send_una: u32,
    pub recv_window: u32,
}
impl Connection {
    pub fn new(initial_seq: u32) -> Connection {
        let send_next = random::<u32>();

        Connection {
            // We behave like a passive open endpoint, so new flows start in LISTEN.
            state: TcpState::LISTEN,
            send_next,
            recv_next: initial_seq.wrapping_add(1),
            send_una: send_next,
            recv_window: DEFAULT_RECV_WINDOW,
        }
    }

    pub(crate)  fn on_packet(
        &mut self,
        buf: &mut [u8],
        total_length: usize,
        iface: &tun_tap::Iface,
    ) {
        // 1) Rewrite L3 first, then 2) rewrite L4. Send only if TCP state-machine requests output.
        let _ = prepare_ipv4_reply(buf, total_length as u16);
        if let Some(should_send_reply) =
            crate::tcp_packet::prepare_tcp_reply(buf, total_length as u16, self)
        {
            if should_send_reply {
                let _ = iface.send(buf);
            }
        }
    }
}
