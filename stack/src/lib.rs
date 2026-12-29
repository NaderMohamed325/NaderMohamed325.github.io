//! Browser entry point for github.com/NaderMohamed325/trust.
//!
//! The files in `trust/` are unmodified copies from that repository. This file
//! replaces its `main.rs`: same connection map, but packets arrive from
//! JavaScript instead of a TUN device.
#![allow(dead_code, private_interfaces)]

#[path = "trust/connection.rs"]
pub mod connection;
#[path = "trust/connection_key.rs"]
pub mod connection_key;
#[path = "trust/ip_header.rs"]
pub mod ip_header;
#[path = "trust/tcp_packet.rs"]
mod tcp_packet;
#[path = "trust/tcp_state.rs"]
pub mod tcp_state;

use connection::Connection;
use connection_key::ConnectionKey;
use std::cell::RefCell;
use std::collections::HashMap;
use tun_tap::Iface;

const MTU: usize = 1500;

struct Host {
    buf: Box<[u8; MTU]>,
    iface: Iface,
    connections: HashMap<ConnectionKey, Connection>,
    last_state: i32,
}

thread_local! {
    static HOST: RefCell<Host> = RefCell::new(Host {
        buf: Box::new([0; MTU]),
        iface: Iface::default(),
        connections: HashMap::new(),
        last_state: -1,
    });
}

/// Where JavaScript writes an incoming packet and reads the reply.
#[unsafe(no_mangle)]
pub extern "C" fn packet_buffer() -> *mut u8 {
    HOST.with_borrow_mut(|h| h.buf.as_mut_ptr())
}

/// Handles the packet in the buffer. Returns the reply length, or 0 for silence.
#[unsafe(no_mangle)]
pub extern "C" fn receive(len: usize) -> usize {
    HOST.with_borrow_mut(|h| {
        h.last_state = -1;
        let Some(packet) = h.buf.get_mut(..len) else {
            return 0;
        };
        let Some((key, seq)) = connection_tuple(packet) else {
            return 0;
        };
        let conn = h
            .connections
            .entry(key)
            .or_insert_with(|| Connection::new(seq));
        conn.on_packet(packet, len, &h.iface);
        h.last_state = conn.state as i32;

        match h.iface.take_sent() {
            Some(reply) => {
                h.buf[..reply.len()].copy_from_slice(&reply);
                reply.len()
            }
            None => 0,
        }
    })
}

/// `TcpState` of the connection the last packet belonged to, or -1 if it was rejected.
#[unsafe(no_mangle)]
pub extern "C" fn last_state() -> i32 {
    HOST.with_borrow(|h| h.last_state)
}

fn connection_tuple(buf: &[u8]) -> Option<(ConnectionKey, u32)> {
    let ip = ip_header::parse_ip_packet(buf)?;
    let tcp = tcp_packet::parse_tcp_packet(ip.tcp_segment())?;
    let header = &ip.ip_packet().header;
    Some((
        ConnectionKey::new(
            header.source_address(),
            tcp.header.source_port(),
            header.destination_address(),
            tcp.header.destination_port(),
        ),
        tcp.header.sequence_number(),
    ))
}
