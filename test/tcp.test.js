import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';
import { Client, FLAGS, startStack } from '../src/tcp.js';

const { SYN, ACK, FIN, RST, PSH } = FLAGS;
const wasm = await readFile(new URL('../src/stack.wasm', import.meta.url));
const connect = async (port = 50000) => new Client(await startStack(wasm), port);

test('a full handshake reaches ESTABLISHED with valid checksums', async () => {
  const client = await connect();
  const syn = client.send(SYN);
  assert.equal(syn.state, 'SynRcvd');
  assert.equal(syn.received.flags, SYN | ACK);
  assert.equal(syn.received.ack, (syn.sent.seq + 1) >>> 0);
  assert.equal(syn.received.destinationPort, 50000);
  assert.ok(syn.sent.valid && syn.received.valid);

  const ack = client.send(ACK);
  assert.equal(ack.state, 'ESTABLISHED');
  assert.equal(ack.received, null);
  assert.equal(ack.sent.ack, (syn.received.seq + 1) >>> 0);
});

test('data gets no reply, and FIN is acknowledged', async () => {
  const client = await connect();
  client.send(SYN);
  client.send(ACK);
  const data = client.send(PSH | ACK, 'hello');
  assert.equal(data.received, null);
  assert.equal(data.state, 'ESTABLISHED');
  assert.equal(data.sent.payload, 'hello');

  const fin = client.send(FIN | ACK);
  assert.equal(fin.state, 'CloseWait');
  assert.equal(fin.received.flags, ACK);
  assert.equal(fin.received.ack, (fin.sent.seq + 1) >>> 0);
  assert.ok(fin.received.valid);
});

test('RST closes the connection, and another port starts fresh', async () => {
  const deliver = await startStack(wasm);
  const first = new Client(deliver, 50000);
  first.send(SYN);
  assert.equal(first.send(RST).state, 'CLOSED');
  assert.equal(first.send(SYN).received, null);
  assert.equal(new Client(deliver, 50001).send(SYN).state, 'SynRcvd');
});

test('sequence numbers wrap at 32 bits', async () => {
  const client = await connect();
  client.seq = 0xffffffff;
  assert.equal(client.send(SYN).received.ack, 0);
  assert.equal(client.seq, 0);
});

test('a packet that is too short is rejected', async () => {
  const deliver = await startStack(wasm);
  assert.deepEqual(deliver(new Uint8Array(10)), { reply: null, state: null });
});
