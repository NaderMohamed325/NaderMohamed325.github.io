use crate::connection::Connection;
use crate::ip_header::IpHeader;
use crate::tcp_state;
use std::time::Instant;
use zerocopy::{FromBytes, Immutable, IntoBytes, NetworkEndian, U16, U32};

const IPV4_HEADER_MIN_SIZE: usize = 20;
const TCP_HEADER_MIN_SIZE: usize = 20;
const TCP_FLAG_URG: u16 = 0x020;
const TCP_FLAG_ACK: u16 = 0x010;
const TCP_FLAG_PSH: u16 = 0x008;
const TCP_FLAG_RST: u16 = 0x004;
const TCP_FLAG_SYN: u16 = 0x002;
const TCP_FLAG_FIN: u16 = 0x001;

#[repr(C)]
#[derive(Debug, Immutable, IntoBytes, FromBytes, Copy, Clone)]
pub struct TcpHeader {
    pub source_port: U16<NetworkEndian>,
    pub destination_port: U16<NetworkEndian>,
    pub sequence_number: U32<NetworkEndian>,
    pub acknowledgement_number: U32<NetworkEndian>,
    pub offset_reserved_flags: U16<NetworkEndian>,
    pub window_size: U16<NetworkEndian>,
    pub checksum: U16<NetworkEndian>,
    pub urgent_pointer: U16<NetworkEndian>,
}

impl TcpHeader {
    pub fn get_header_len_words(&self) -> usize {
        (self.offset_reserved_flags.get() >> 12) as usize
    }

    pub fn source_port(&self) -> u16 {
        self.source_port.get()
    }

    pub fn destination_port(&self) -> u16 {
        self.destination_port.get()
    }

    pub fn sequence_number(&self) -> u32 {
        self.sequence_number.get()
    }

    pub fn acknowledgement_number(&self) -> u32 {
        self.acknowledgement_number.get()
    }

    pub fn flags(&self) -> u16 {
        self.offset_reserved_flags.get() & 0x003f
    }

    pub fn set_flags(&mut self, flags: u16) {
        // Preserve data offset/reserved bits, only replace low flag bits we model.
        self.offset_reserved_flags
            .set((self.offset_reserved_flags.get() & !0x003f) | (flags & 0x003f));
    }

    pub fn send_syn_ack(&mut self) {
        self.set_flags(TcpFlags::SYN as u16 | TcpFlags::ACK as u16);
    }
    pub fn send_ack(&mut self) {
        self.set_flags(TcpFlags::ACK as u16);
    }
    pub fn send_rst(&mut self) {
        self.set_flags(TcpFlags::RST as u16);
    }
    pub fn send_fin(&mut self) {
        self.set_flags(TcpFlags::FIN as u16);
    }
    pub fn send_psh(&mut self) {
        self.set_flags(TcpFlags::PSH as u16);
    }
    pub fn send_urg(&mut self) {
        self.set_flags(TcpFlags::URG as u16);
    }
}
enum TcpFlags {
    ACK = TCP_FLAG_ACK as isize,
    PSH = TCP_FLAG_PSH as isize,
    RST = TCP_FLAG_RST as isize,
    SYN = TCP_FLAG_SYN as isize,
    FIN = TCP_FLAG_FIN as isize,
    URG = TCP_FLAG_URG as isize,
}

#[derive(Clone, Debug)]
pub struct TcpPacket<'a> {
    pub header: TcpHeader,
    pub options: &'a [u8],
    pub payload: &'a [u8],
}

impl TcpPacket<'_> {
    pub fn summary(&self) -> String {
        let flags = self.header.flags();
        format!(
            "tcp {} -> {} seq={} ack={} hdr={}B opts={}B payload={}B flags=[{}{}{}{}{}{}]",
            self.header.source_port(),
            self.header.destination_port(),
            self.header.sequence_number(),
            self.header.acknowledgement_number(),
            self.header.get_header_len_words() * 4,
            self.options.len(),
            self.payload.len(),
            if has_flag(flags, TCP_FLAG_URG) { "URG " } else { "" },
            if has_flag(flags, TCP_FLAG_ACK) { "ACK " } else { "" },
            if has_flag(flags, TCP_FLAG_PSH) { "PSH " } else { "" },
            if has_flag(flags, TCP_FLAG_RST) { "RST " } else { "" },
            if has_flag(flags, TCP_FLAG_SYN) { "SYN " } else { "" },
            if has_flag(flags, TCP_FLAG_FIN) { "FIN" } else { "" },
        )
    }
}

#[inline]
fn has_flag(flags: u16, flag: u16) -> bool {
    flags & flag != 0
}

#[derive(Copy, Clone)]
struct IncomingSegmentInfo {
    header: TcpHeader,
    flags: u16,
    sequence_number: u32,
    payload_len: u32,
}

fn parse_incoming_segment(tcp_segment: &[u8]) -> Option<IncomingSegmentInfo> {
    let packet = parse_tcp_packet(tcp_segment)?;
    Some(IncomingSegmentInfo {
        header: packet.header,
        flags: packet.header.flags(),
        sequence_number: packet.header.sequence_number(),
        payload_len: packet.payload.len() as u32,
    })
}

fn acknowledgement_number(incoming: IncomingSegmentInfo) -> u32 {
    let syn_len = u32::from(has_flag(incoming.flags, TCP_FLAG_SYN));
    let fin_len = u32::from(has_flag(incoming.flags, TCP_FLAG_FIN));

    incoming
        .sequence_number
        .wrapping_add(incoming.payload_len)
        .wrapping_add(syn_len)
        .wrapping_add(fin_len)
}

fn write_header_with_checksum(
    reply_header: &mut TcpHeader,
    ip_header: &IpHeader,
    tcp_segment: &mut [u8],
) {
    // Checksum must be computed with checksum field set to zero.
    reply_header.checksum.set(0);
    tcp_segment[..TCP_HEADER_MIN_SIZE].copy_from_slice(reply_header.as_bytes());

    let checksum = tcp_packet_checksum(ip_header, tcp_segment);
    reply_header.checksum.set(checksum);
    tcp_segment[..TCP_HEADER_MIN_SIZE].copy_from_slice(reply_header.as_bytes());
}

pub fn parse_tcp_packet(buf: &[u8]) -> Option<TcpPacket<'_>> {
    if buf.len() < TCP_HEADER_MIN_SIZE {
        return None;
    }

    let header = TcpHeader::read_from_bytes(&buf[..TCP_HEADER_MIN_SIZE]).ok()?;
    let header_len_words = header.get_header_len_words();
    let header_len_bytes = header_len_words.checked_mul(4)?;

    if header_len_bytes < TCP_HEADER_MIN_SIZE || header_len_bytes > buf.len() {
        return None;
    }

    let options = &buf[TCP_HEADER_MIN_SIZE..header_len_bytes];
    let payload = &buf[header_len_bytes..];

    Some(TcpPacket {
        header,
        options,
        payload,
    })
}
fn sum_words_be(mut sum: u32, data: &[u8]) -> u32 {
    let mut i = 0;
    while i + 1 < data.len() {
        sum = sum.wrapping_add(u16::from_be_bytes([data[i], data[i + 1]]) as u32);
        i += 2;
    }
    if i < data.len() {
        sum = sum.wrapping_add(u16::from_be_bytes([data[i], 0]) as u32);
    }
    sum
}

fn finalize_checksum(mut sum: u32) -> u16 {
    while (sum >> 16) != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

fn tcp_packet_checksum(ip_header: &IpHeader, tcp_segment: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let src = ip_header.source_address();
    let dst = ip_header.destination_address();

    // IPv4 pseudo-header: src/dst, zero+protocol, TCP length.
    sum = sum.wrapping_add((src >> 16) as u16 as u32);
    sum = sum.wrapping_add((src & 0xffff) as u16 as u32);
    sum = sum.wrapping_add((dst >> 16) as u16 as u32);
    sum = sum.wrapping_add((dst & 0xffff) as u16 as u32);
    sum = sum.wrapping_add(6); // TCP protocol number.
    sum = sum.wrapping_add(tcp_segment.len() as u16 as u32);

    sum = sum_words_be(sum, tcp_segment);
    finalize_checksum(sum)
}

pub fn prepare_tcp_reply(buf: &mut [u8], total_length: u16, conn: &mut Connection) -> Option<bool> {
    if total_length as usize > buf.len() || (total_length as usize) < IPV4_HEADER_MIN_SIZE {
        return None;
    }

    let ip_header = IpHeader::read_from_bytes(&buf[..IPV4_HEADER_MIN_SIZE]).ok()?;
    let ip_header_len = (ip_header.ihl() as usize).checked_mul(4)?;
    if ip_header_len < IPV4_HEADER_MIN_SIZE || ip_header_len > total_length as usize {
        return None;
    }

    let tcp_segment = &mut buf[ip_header_len..total_length as usize];
    let incoming = parse_incoming_segment(tcp_segment)?;
    let mut reply_header = incoming.header;

    // Swap transport endpoints for reply.
    std::mem::swap(
        &mut reply_header.source_port,
        &mut reply_header.destination_port,
    );

    // Decide outgoing flags and next state from current state + incoming segment.
    let conn_res = tcp_state::process(conn.state, incoming.flags, Instant::now());
    conn.state = conn_res.tcp_state;
    reply_header.set_flags(conn_res.send_flags);

    if conn_res.send_flags == 0 {
        return Some(false);
    }

    let ack_num = acknowledgement_number(incoming);

    // RFC793-style tuple: SEQ is our send_next, ACK acknowledges peer progress.
    let seq_num = conn.send_next;
    reply_header.sequence_number.set(seq_num);
    reply_header.acknowledgement_number.set(ack_num);
    reply_header.window_size.set(conn.recv_window as u16);
    reply_header.urgent_pointer.set(0);

    write_header_with_checksum(&mut reply_header, &ip_header, tcp_segment);

    // SYN/FIN each consume one sequence number when transmitted.
    if has_flag(conn_res.send_flags, TCP_FLAG_SYN) || has_flag(conn_res.send_flags, TCP_FLAG_FIN) {
        conn.send_next = conn.send_next.wrapping_add(1);
    }

    Some(true)
}

#[cfg(test)]
mod tests {
    use super::parse_tcp_packet;

    fn make_tcp_packet(data_offset_words: u8, options: &[u8], payload: &[u8]) -> Vec<u8> {
        let header_len = data_offset_words as usize * 4;
        let mut packet = vec![0u8; header_len + payload.len()];

        // data offset is the high nibble of offset_reserved_flags (bytes 12..14)
        packet[12] = data_offset_words << 4;
        packet[20..20 + options.len()].copy_from_slice(options);
        packet[header_len..].copy_from_slice(payload);

        packet
    }

    #[test]
    fn parses_minimal_header_packet() {
        let packet = make_tcp_packet(5, &[], b"hello");
        let parsed = parse_tcp_packet(&packet).expect("packet should parse");

        assert_eq!(parsed.options.len(), 0);
        assert_eq!(parsed.payload, b"hello");
    }

    #[test]
    fn parses_packet_with_options() {
        let options = [1u8, 2, 3, 4];
        let packet = make_tcp_packet(6, &options, b"data");
        let parsed = parse_tcp_packet(&packet).expect("packet should parse");

        assert_eq!(parsed.options, &options);
        assert_eq!(parsed.payload, b"data");
    }

    #[test]
    fn rejects_too_short_packet() {
        let short = [0u8; 19];
        assert!(parse_tcp_packet(&short).is_none());
    }

    #[test]
    fn rejects_invalid_header_len_below_minimum() {
        let mut packet = vec![0u8; 20];
        packet[12] = 4 << 4; // declares 16-byte header (invalid for TCP)
        assert!(parse_tcp_packet(&packet).is_none());
    }

    #[test]
    fn rejects_declared_header_longer_than_buffer() {
        let mut packet = vec![0u8; 20];
        packet[12] = 6 << 4; // declares 24-byte header but only 20 bytes exist
        assert!(parse_tcp_packet(&packet).is_none());
    }
}
