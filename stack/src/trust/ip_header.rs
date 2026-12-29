use zerocopy::{FromBytes, Immutable, IntoBytes, NetworkEndian, U16, U32};

const IPV4_VERSION: u8 = 4;
const WORD_SIZE_BYTES: usize = 4;
const VERSION_SHIFT: u16 = 12;
const IHL_SHIFT: u16 = 8;
const VERSION_MASK: u16 = 0x0f;
const IHL_MASK: u16 = 0x0f;
const TTL_LOW_BYTE_MASK: u16 = 0x00ff;
const PROTOCOL_HIGH_BYTE_MASK: u16 = 0xff00;
const FRAGMENT_OFFSET_MASK: u16 = 0x1fff;
const ANY_FRAGMENT_MASK: u16 = 0x1f00;
const VERSION_FIELD_CLEAR_MASK: u16 = 0xf0ff;

const IP_TTL_MAX: u8 = 255;
const IP_HEADER_MIN_SIZE: usize = 20;
const IP_TTL_DEFAULT: u8 = 64;
#[repr(C)]
#[derive(Debug, Immutable, IntoBytes, FromBytes, Copy, Clone)]
pub struct IpHeader {
    version_ihl_tos: U16<NetworkEndian>, // 4 version 4 IHl 8 type of service
    total_length: U16<NetworkEndian>,
    identification: U16<NetworkEndian>,
    flags_fragment_offset: U16<NetworkEndian>, // 3 flags 13 fragment_offset
    ttl_protocol: U16<NetworkEndian>,
    header_checksum: U16<NetworkEndian>,
    source_address: U32<NetworkEndian>,
    destination_address: U32<NetworkEndian>,
}

#[repr(u8)]
pub enum IpVersion {
    IPv4 = 0b0100,
    IPv6 = 0b1100,
}

#[repr(u8)]
pub enum IpProtocol {
    ICMP = 1,
    IGMP = 2,
    TCP = 6,
    UDP = 17,
    IPv6 = 41,
    IPv6Route = 43,
    IPv6Fragment = 44,
    IPv6ICMP = 58,
    IPv6NoNextHeader = 59,
}
pub struct IpPacket<'a> {
    pub header: IpHeader,
    pub options: &'a [u8],
}

impl IpHeader {
    pub fn version(&self) -> u8 {
        ((self.version_ihl_tos.get() >> VERSION_SHIFT) & VERSION_MASK) as u8
    }

    pub fn ihl(&self) -> u8 {
        ((self.version_ihl_tos.get() >> IHL_SHIFT) & IHL_MASK) as u8
    }

    pub fn header_len_bytes(&self) -> Option<usize> {
        (self.ihl() as usize).checked_mul(WORD_SIZE_BYTES)
    }

    pub fn total_length(&self) -> u16 {
        self.total_length.get()
    }
    pub fn identification(&self) -> u16 {
        self.identification.get()
    }
    pub fn header_checksum(&self) -> u16 {
        self.header_checksum.get()
    }
    pub fn source_address(&self) -> u32 {
        self.source_address.get()
    }
    pub fn destination_address(&self) -> u32 {
        self.destination_address.get()
    }

    pub fn fragment_offset(&self) -> u16 {
        self.flags_fragment_offset.get() & FRAGMENT_OFFSET_MASK
    }

    pub fn protocol(&self) -> u8 {
        self.ttl_protocol.get() as u8
    }

    pub fn ttl(&self) -> u8 {
        (self.ttl_protocol.get() >> 8) as u8
    }

    pub fn checksum(&self) -> u16 {
        self.header_checksum.get()
    }

    pub fn is_fragment(&self) -> bool {
        self.flags_fragment_offset.get() & ANY_FRAGMENT_MASK != 0
    }

    pub fn is_multicast(&self) -> bool {
        self.destination_address.get() >> 23 == 1
    }

    pub fn calculate_options_length(&self) -> usize {
        self.ihl() as usize * WORD_SIZE_BYTES - IP_HEADER_MIN_SIZE
    }

    pub fn swap_addresses(&mut self) {
        std::mem::swap(&mut self.source_address, &mut self.destination_address);
    }

    pub fn is_ipv4(&self) -> bool {
        self.version() == IPV4_VERSION
    }

    pub fn is_ipv6(&self) -> bool {
        self.version() == IpVersion::IPv6 as u8
    }

    pub fn ttl_default() -> u8 {
        IP_TTL_DEFAULT
    }

    pub fn ttl_max() -> u8 {
        IP_TTL_MAX
    }

    pub fn set_ttl(&mut self, ttl: u8) {
        self.ttl_protocol
            .set((self.ttl_protocol.get() & TTL_LOW_BYTE_MASK) | ((ttl as u16) << 8));
    }

    pub fn set_identification(&mut self, identification: u16) {
        self.identification.set(identification);
    }

    pub fn increment_identification(&mut self) -> u16 {
        let next = self.identification().wrapping_add(1);
        self.identification.set(next);
        next
    }

    pub fn set_protocol(&mut self, protocol: IpProtocol) {
        self.ttl_protocol
            .set((self.ttl_protocol.get() & PROTOCOL_HIGH_BYTE_MASK) | (protocol as u16));
    }

    pub fn set_total_length(&mut self, total_length: u16) {
        self.total_length.set(total_length);
    }

    pub fn clear_fragmentation(&mut self) {
        self.flags_fragment_offset.set(0);
    }

    pub fn set_header_checksum(&mut self, checksum: u16) {
        self.header_checksum.set(checksum);
    }

    pub fn set_version(&mut self, version: u8) {
        self.version_ihl_tos.set(
            (self.version_ihl_tos.get() & VERSION_FIELD_CLEAR_MASK) | ((version as u16) << 12),
        );
    }
}

impl IpPacket<'_> {
    pub fn summary(&self) -> String {
        format!(
            "ip {} -> {} len={} proto={} ttl={} frag={} sum={}",
            self.header.source_address(),
            self.header.destination_address(),
            self.header.total_length(),
            self.header.protocol(),
            self.header.ttl(),
            if self.header.is_fragment() {
                "yes"
            } else {
                "no"
            },
            self.header.checksum(),
        )
    }
}
pub struct LayerResult<'a> {
    ip_packet: IpPacket<'a>,
    tcp_segment: &'a [u8],
}

impl LayerResult<'_> {
    pub fn ip_packet(&self) -> &IpPacket<'_> {
        &self.ip_packet
    }

    pub fn tcp_segment(&self) -> &[u8] {
        self.tcp_segment
    }
}
pub fn parse_ip_packet(buf: &[u8]) -> Option<LayerResult<'_>> {
    if buf.len() < IP_HEADER_MIN_SIZE {
        return None;
    }

    let header = IpHeader::read_from_bytes(&buf[..IP_HEADER_MIN_SIZE]).ok()?;
    if !header.is_ipv4() {
        return None;
    }

    let header_len_bytes = header.header_len_bytes()?;
    if header_len_bytes < IP_HEADER_MIN_SIZE || header_len_bytes > buf.len() {
        return None;
    }

    let total_length = header.total_length() as usize;
    if total_length < header_len_bytes || total_length > buf.len() {
        return None;
    }

    let options = &buf[IP_HEADER_MIN_SIZE..header_len_bytes];
    let tcp_segment = &buf[header_len_bytes..total_length];
    Some(LayerResult {
        ip_packet: IpPacket { header, options },
        tcp_segment,
    })
}

fn ipv4_header_checksum(header_bytes: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut i = 0;
    while i + 1 < header_bytes.len() {
        let word = u16::from_be_bytes([header_bytes[i], header_bytes[i + 1]]) as u32;
        sum = sum.wrapping_add(word);
        i += 2;
    }

    while (sum >> 16) != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }

    !(sum as u16)
}

fn is_valid_reply_buffer(buf: &[u8], total_length: u16, ihl_bytes: usize) -> bool {
    if ihl_bytes < IP_HEADER_MIN_SIZE || ihl_bytes > buf.len() {
        return false;
    }

    let total_length = total_length as usize;
    total_length <= buf.len() && total_length >= ihl_bytes
}

pub fn prepare_ipv4_reply(buf: &mut [u8], total_length: u16) -> Option<()> {
    if buf.len() < IP_HEADER_MIN_SIZE {
        return None;
    }

    let mut header = IpHeader::read_from_bytes(&buf[..IP_HEADER_MIN_SIZE]).ok()?;
    if !header.is_ipv4() {
        return None;
    }

    let ihl_bytes = header.header_len_bytes()?;
    if !is_valid_reply_buffer(buf, total_length, ihl_bytes) {
        return None;
    }

    header.swap_addresses();
    header.set_ttl(IpHeader::ttl_default());
    header.set_protocol(IpProtocol::TCP);
    header.increment_identification();
    header.set_total_length(total_length);
    header.clear_fragmentation();
    header.set_header_checksum(0);

    buf[..IP_HEADER_MIN_SIZE].copy_from_slice(header.as_bytes());
    let checksum = ipv4_header_checksum(&buf[..ihl_bytes]);
    header.set_header_checksum(checksum);
    buf[..IP_HEADER_MIN_SIZE].copy_from_slice(header.as_bytes());
    Some(())
}

#[cfg(test)]
mod tests {
    use super::{parse_ip_packet, prepare_ipv4_reply};

    #[test]
    fn parses_ipv4_header_and_exposes_tcp_segment() {
        let mut pkt = [0u8; 40];
        pkt[0] = 0x45; // version=4, ihl=5
        pkt[2] = 0x00; // total length: 40
        pkt[3] = 40;
        pkt[8] = 64; // ttl
        pkt[9] = 6; // tcp
        pkt[12..16].copy_from_slice(&[10, 0, 0, 2]);
        pkt[16..20].copy_from_slice(&[10, 0, 0, 1]);

        // Minimal TCP header with data offset=5.
        pkt[20 + 12] = 5 << 4;

        let parsed = parse_ip_packet(&pkt).expect("must parse a valid ipv4 packet");
        assert_eq!(parsed.tcp_segment().len(), 20);
        assert_eq!(
            parsed.ip_packet().summary(),
            "ip 167772162 -> 167772161 len=40 proto=6 ttl=64 frag=no sum=0"
        );
    }

    #[test]
    fn rejects_invalid_ihl() {
        let mut pkt = [0u8; 20];
        pkt[0] = 0x44; // version=4, ihl=4 (16 bytes, invalid)
        pkt[2] = 0x00;
        pkt[3] = 20;
        assert!(parse_ip_packet(&pkt).is_none());
    }

    #[test]
    fn prepares_ipv4_reply_header() {
        let mut pkt = [0u8; 40];
        pkt[0] = 0x45; // version=4, ihl=5
        pkt[2] = 0x00;
        pkt[3] = 40;
        pkt[4] = 0x12;
        pkt[5] = 0x34; // identification
        pkt[8] = 30; // ttl
        pkt[9] = 17; // udp
        pkt[12..16].copy_from_slice(&[10, 0, 0, 2]);
        pkt[16..20].copy_from_slice(&[10, 0, 0, 1]);

        prepare_ipv4_reply(&mut pkt, 40).expect("header should be rewritten");

        assert_eq!(&pkt[12..16], &[10, 0, 0, 1]);
        assert_eq!(&pkt[16..20], &[10, 0, 0, 2]);
        assert_eq!(pkt[8], 64); // default ttl
        assert_eq!(pkt[9], 6); // tcp protocol
        assert_eq!(u16::from_be_bytes([pkt[2], pkt[3]]), 40);
        assert_eq!(u16::from_be_bytes([pkt[4], pkt[5]]), 0x1235);
        assert_ne!(u16::from_be_bytes([pkt[10], pkt[11]]), 0);
    }
}
