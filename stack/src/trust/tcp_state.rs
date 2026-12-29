use std::time::Instant;

const FLAG_FIN: u16 = 0x001;
const FLAG_SYN: u16 = 0x002;
const FLAG_RST: u16 = 0x004;
const FLAG_ACK: u16 = 0x010;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum TcpState {
    CLOSED,
    LISTEN,
    SynSent,
    SynRcvd,
    ESTABLISHED,
    FinWait1,
    FinWait2,
    CloseWait,
    LastAck,
    TimeWait,
    Closing,
}
#[derive(Debug, Copy, Clone)]
pub struct ConnectionResult {
    pub tcp_state: TcpState,
    pub send_flags: u16, // 0 means send nothing
}
const OUT_NONE: u16 = 0;
const OUT_SYN: u16 = FLAG_SYN;
const OUT_ACK: u16 = FLAG_ACK;
const OUT_SYN_ACK: u16 = FLAG_SYN | FLAG_ACK;
const OUT_FIN_ACK: u16 = FLAG_FIN | FLAG_ACK;
const OUT_RST: u16 = FLAG_RST;

#[inline]
fn has_flag(flags: u16, flag: u16) -> bool {
    flags & flag != 0
}

pub fn process(state: TcpState, flags: u16, _now: Instant) -> ConnectionResult {
    let syn = has_flag(flags, FLAG_SYN);
    let ack = has_flag(flags, FLAG_ACK);
    let fin = has_flag(flags, FLAG_FIN);
    let rst = has_flag(flags, FLAG_RST);

    let mut result = ConnectionResult {
        tcp_state: state,
        send_flags: OUT_NONE,
    };

    if rst {
        result.tcp_state = TcpState::CLOSED;
        return result;
    }

    match state {
        TcpState::LISTEN => {
            if syn && !ack {
                result.tcp_state = TcpState::SynRcvd;
                result.send_flags = OUT_SYN_ACK; // explicit
            }
        }
        TcpState::SynRcvd => {
            if ack && !syn {
                result.tcp_state = TcpState::ESTABLISHED;
                result.send_flags = OUT_NONE; // explicit
            }
        }
        TcpState::ESTABLISHED => {
            if fin {
                result.tcp_state = TcpState::CloseWait;
                result.send_flags = OUT_ACK; // explicit
            }
        }
        TcpState::LastAck => {
            if ack {
                result.tcp_state = TcpState::CLOSED;
            }
        }
        _ => {}
    }

    result
}
