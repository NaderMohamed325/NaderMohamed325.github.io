import '@fontsource-variable/anybody/standard.css';
import '@fontsource-variable/atkinson-hyperlegible-next';
import { Client, FLAGS, flagNames, startStack } from './tcp.js';
import wasmUrl from './stack.wasm?url';

const { SYN, ACK, PSH, FIN, RST } = FLAGS;
const $ = (id) => document.getElementById(id);
const calm = matchMedia('(prefers-reduced-motion: reduce)');
const buttons = [...$('controls').querySelectorAll('button')];

const SENDS = {
  ack: [ACK],
  data: [PSH | ACK, 'hello'],
  fin: [FIN | ACK],
  rst: [RST],
};

let deliver;
let client;
let port = 49152 + Math.floor(Math.random() * 16000);
let history = [];

/* Packets: each field is as wide as its bit count, 32 bits to a row. */

// Orange follows the visitor's sequence number, green follows the stack's.
const FIELDS = [
  ['Source port', 16, 'port', (p) => p.sourcePort],
  ['Destination port', 16, 'port', (p) => p.destinationPort],
  ['Sequence number', 32, 'seq', (p) => p.seq],
  ['Acknowledgment number', 32, 'ack', (p) => p.ack],
  ['Offset', 4, 'plain', (p) => p.offset],
  ['Reserved', 6, 'plain', () => 0],
  ['Flags', 6, 'flags', (p) => p.flags],
  ['Window', 16, 'plain', (p) => p.window],
  ['Checksum', 16, 'plain', (p) => p.checksum.toString(16).padStart(4, '0')],
  ['Urgent pointer', 16, 'plain', (p) => p.urgent],
];

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function flagBits(flags) {
  const value = element('dd', 'bits');
  value.setAttribute('aria-label', flagNames(flags).join(', ') || 'none');
  for (const name of ['URG', 'ACK', 'PSH', 'RST', 'SYN', 'FIN']) {
    const bit = element('span', flags & FLAGS[name] ? 'on' : '', name[0]);
    bit.setAttribute('aria-hidden', 'true');
    value.append(bit);
  }
  return value;
}

function drawPacket(target, title, packet, emptyText) {
  const list = element('dl', packet ? '' : 'empty');
  for (const [name, bits, kind, read] of FIELDS) {
    const field = element('div', `field ${kind}${bits < 8 ? ' narrow' : ''}`);
    field.style.setProperty('--bits', bits);
    if (packet) {
      if (kind === 'ack' && !(packet.flags & ACK)) field.classList.add('unused');
      field.append(element('dt', '', name));
      field.append(kind === 'flags' ? flagBits(packet.flags) : element('dd', '', read(packet)));
    }
    list.append(field);
  }
  if (packet?.payload) {
    const field = element('div', 'field payload');
    field.style.setProperty('--bits', 32);
    field.append(element('dt', '', 'Data'), element('dd', '', packet.payload));
    list.append(field);
  }
  target.replaceChildren(element('h2', '', title), list);
  if (!packet) target.append(element('p', 'silence', emptyText));
}

/* Ladder: time runs down, arrows cross between the two ends. */

const ROW = 48;
const ROWS = 6;
const svg = (tag, attributes) => {
  const node = document.createElementNS('http://www.w3.org/2000/svg', tag);
  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value);
  return node;
};

function drawArrow(direction, label, row) {
  const [from, to] = direction === 'out' ? [6, 294] : [294, 6];
  const back = direction === 'out' ? -1 : 1;
  const y = row * ROW + 10;
  const end = y + 28;
  const group = svg('g', { class: direction });
  group.append(
    svg('path', { class: 'line', pathLength: 1, d: `M${from} ${y}L${to} ${end}` }),
    svg('path', { class: 'head', d: `M${to} ${end}l${back * 15} -8.5l${back * -1.6} 15.4z` }),
  );
  const text = svg('text', { x: 150, y: y + 19 });
  text.textContent = label;
  group.append(text);
  return group;
}

function drawLadder() {
  const visible = history.slice(-ROWS);
  $('ladder').replaceChildren(
    svg('path', { class: 'rail', d: 'M3 0V288M297 0V288' }),
    ...visible.map(({ direction, label }, row) => drawArrow(direction, label, row)),
  );
}

function fly() {
  const group = $('ladder').lastElementChild;
  if (calm.matches) return Promise.resolve();
  const timing = { duration: 420, easing: 'cubic-bezier(.3,0,.2,1)', fill: 'backwards' };
  const line = group.querySelector('.line').animate(
    [{ strokeDasharray: '0 1' }, { strokeDasharray: '1 0' }],
    timing,
  );
  group.querySelector('.head').animate([{ opacity: 0 }, { opacity: 0, offset: 0.9 }, { opacity: 1 }], timing);
  // A cancelled animation shouldn't strand the exchange.
  return line.finished.catch(() => {});
}

function addArrow(direction, packet) {
  history.push({ direction, label: packet.payload || flagNames(packet.flags).join(' ') });
  drawLadder();
  return fly();
}

/* What to tell the visitor, and which button moves things along. */

function describe(action, before, { received, state }) {
  if (state === 'CLOSED') {
    return before === 'CLOSED'
      ? ['Still closed, so it ignored that. Open a new connection to go again.', 'new']
      : ['You reset the connection. A reset never gets a reply.', 'new'];
  }
  if (action === 'new') return ['The stack answered your SYN. Send an ACK to finish the handshake.', 'ack'];
  if (action === 'ack' && before === 'SynRcvd') {
    return ['Connected. Each side has confirmed the other’s starting number.', 'data'];
  }
  if (action === 'data' && state === 'ESTABLISHED') {
    return ['It read your data and said nothing. Acknowledging data isn’t written yet.', 'fin'];
  }
  if (action === 'data' && before === 'SynRcvd') {
    return ['The ACK flag was set, so that still finished the handshake.', 'fin'];
  }
  if (action === 'fin' && received) {
    return ['It acknowledged your FIN. Sending its own FIN back isn’t written yet.', 'new'];
  }
  return state === 'CloseWait'
    ? ['No reply. The stack is half closed and has nothing left to say.', 'new']
    : ['No reply. The stack didn’t need to answer that.', state === 'ESTABLISHED' ? 'data' : 'ack'];
}

let state = null;

async function send(action) {
  buttons.forEach((button) => button.setAttribute('aria-disabled', 'true'));

  if (action === 'new') {
    port = port >= 65535 ? 49152 : port + 1;
    client = new Client(deliver, port);
    history = [];
    state = 'LISTEN';
  }

  const before = state;
  const result = client.send(...(SENDS[action] ?? [SYN]));

  drawPacket($('sent'), 'Your packet', result.sent);
  drawPacket($('received'), 'My reply', null, '');
  await addArrow('out', result.sent);
  if (result.received) await addArrow('in', result.received);
  drawPacket($('received'), 'My reply', result.received, 'No reply');

  state = result.state;
  const [note, next] = describe(action, before, result);
  $('state').textContent = state;
  $('note').textContent = note;
  for (const button of buttons) {
    button.removeAttribute('aria-disabled');
    button.classList.toggle('next', button.dataset.send === next);
  }
}

$('controls').addEventListener('click', ({ target }) => {
  const button = target.closest('button');
  if (button && button.getAttribute('aria-disabled') !== 'true') send(button.dataset.send);
});

drawPacket($('sent'), 'Your packet', null, '');
drawPacket($('received'), 'My reply', null, '');
drawLadder();

try {
  const response = await fetch(wasmUrl);
  if (!response.ok) throw new Error(`stack.wasm: ${response.status}`);
  deliver = await startStack(await response.arrayBuffer());
  await document.fonts.ready;
  buttons.forEach((button) => { button.disabled = false; });
  await send('new');
} catch (error) {
  console.error(error);
  $('state').textContent = 'Not running';
  $('note').textContent = 'The stack couldn’t load in this browser. Reload to try again, or read the source on GitHub.';
}
