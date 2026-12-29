// Builds and reads IPv4/TCP packets, and runs the Rust stack (stack.wasm).

export const FLAGS = { FIN: 0x01, SYN: 0x02, RST: 0x04, PSH: 0x08, ACK: 0x10, URG: 0x20 };

// Same order as the TcpState enum in stack/src/trust/tcp_state.rs.
const STATES = [
  'CLOSED', 'LISTEN', 'SynSent', 'SynRcvd', 'ESTABLISHED', 'FinWait1',
  'FinWait2', 'CloseWait', 'LastAck', 'TimeWait', 'Closing',
];

const CLIENT_IP = [10, 0, 0, 1];
const STACK_IP = [10, 0, 0, 2];
const IP_HEADER = 20;
const TCP_HEADER = 20;

function checksum(bytes, sum = 0) {
  for (let i = 0; i < bytes.length; i += 2) {
    sum += (bytes[i] << 8) | (bytes[i + 1] ?? 0);
  }
  while (sum >> 16) sum = (sum & 0xffff) + (sum >> 16);
  return ~sum & 0xffff;
}

function tcpChecksum(packet) {
  const segment = packet.subarray(IP_HEADER);
  const pseudoHeader = [...packet.subarray(12, 20), 0, 6, segment.length >> 8, segment.length & 0xff];
  return checksum([...pseudoHeader, ...segment]);
}

export function buildPacket({ sourcePort, destinationPort, seq, ack, flags, payload = '' }) {
  const data = new TextEncoder().encode(payload);
  const packet = new Uint8Array(IP_HEADER + TCP_HEADER + data.length);
  const view = new DataView(packet.buffer);

  view.setUint8(0, 0x45);
  view.setUint16(2, packet.length);
  view.setUint8(8, 64);
  view.setUint8(9, 6);
  packet.set(CLIENT_IP, 12);
  packet.set(STACK_IP, 16);
  view.setUint16(10, checksum(packet.subarray(0, IP_HEADER)));

  view.setUint16(20, sourcePort);
  view.setUint16(22, destinationPort);
  view.setUint32(24, seq);
  view.setUint32(28, ack);
  view.setUint16(32, (5 << 12) | flags);
  view.setUint16(34, 65535);
  packet.set(data, IP_HEADER + TCP_HEADER);
  view.setUint16(36, tcpChecksum(packet));
  return packet;
}

export function readPacket(packet) {
  const view = new DataView(packet.buffer, packet.byteOffset, packet.byteLength);
  return {
    sourcePort: view.getUint16(20),
    destinationPort: view.getUint16(22),
    seq: view.getUint32(24),
    ack: view.getUint32(28),
    offset: view.getUint8(32) >> 4,
    flags: view.getUint16(32) & 0x3f,
    window: view.getUint16(34),
    checksum: view.getUint16(36),
    urgent: view.getUint16(38),
    payload: new TextDecoder().decode(packet.subarray(IP_HEADER + TCP_HEADER)),
    // A checksum taken over data that includes a correct checksum comes out as zero.
    valid: checksum(packet.subarray(0, IP_HEADER)) === 0 && tcpChecksum(packet) === 0,
  };
}

export function flagNames(flags) {
  return ['SYN', 'FIN', 'RST', 'PSH', 'ACK', 'URG'].filter((name) => flags & FLAGS[name]);
}

/** Starts the stack. The returned function takes a packet and gives back its reply (or null) and state. */
export async function startStack(wasm) {
  let memory;
  const { instance } = await WebAssembly.instantiate(wasm, {
    // The only system calls Rust's standard library makes here.
    wasi_snapshot_preview1: {
      random_get(ptr, len) {
        crypto.getRandomValues(new Uint8Array(memory.buffer, ptr, len));
        return 0;
      },
      clock_time_get(_clock, _precision, ptr) {
        const now = BigInt(Math.round(performance.now() * 1e6));
        new DataView(memory.buffer).setBigUint64(ptr, now, true);
        return 0;
      },
      environ_sizes_get(countPtr, sizePtr) {
        const view = new DataView(memory.buffer);
        view.setUint32(countPtr, 0, true);
        view.setUint32(sizePtr, 0, true);
        return 0;
      },
      environ_get: () => 0,
      fd_write: () => 8, // EBADF: there is no stdout
      proc_exit(code) {
        throw new Error(`stack exited with code ${code}`);
      },
    },
  });
  const { receive, last_state, packet_buffer, _initialize } = instance.exports;
  memory = instance.exports.memory;
  _initialize();

  return (packet) => {
    const ptr = packet_buffer();
    new Uint8Array(memory.buffer, ptr, packet.length).set(packet);
    const length = receive(packet.length);
    return {
      reply: length ? new Uint8Array(memory.buffer, ptr, length).slice() : null,
      state: STATES[last_state()] ?? null,
    };
  };
}

const randomSeq = () => crypto.getRandomValues(new Uint32Array(1))[0];

/** The browser's side of one TCP connection. */
export class Client {
  constructor(deliver, sourcePort) {
    this.deliver = deliver;
    this.sourcePort = sourcePort;
    this.seq = randomSeq();
    this.ack = 0;
  }

  send(flags, payload = '') {
    const packet = buildPacket({
      sourcePort: this.sourcePort,
      destinationPort: 80,
      seq: this.seq,
      ack: flags & FLAGS.ACK ? this.ack : 0,
      flags,
      payload,
    });
    const { reply, state } = this.deliver(packet);

    // SYN and FIN each use up one sequence number, as does every byte of data.
    const used = payload.length + (flags & (FLAGS.SYN | FLAGS.FIN) ? 1 : 0);
    this.seq = (this.seq + used) >>> 0;

    const received = reply && readPacket(reply);
    if (received && received.flags & FLAGS.SYN) this.ack = (received.seq + 1) >>> 0;
    return { sent: readPacket(packet), received, state };
  }
}
