# nadermohamed325.github.io

My portfolio. The page runs [trust](https://github.com/NaderMohamed325/trust), my userspace TCP
stack, compiled to WebAssembly.

```sh
npm install
npm run dev
npm test
```

- `index.html` holds all the text.
- `src/tcp.js` builds packets and talks to the stack. `src/main.js` draws the exchange.
- `stack/src/trust/` contains unmodified copies of the files in trust (commit 9fe97b2).
  `stack/tun-tap/` stands in for the network interface a browser doesn't have.

After changing anything in `stack/`, rebuild `src/stack.wasm`. This needs Rust and the
`wasm32-wasip1` target:

```sh
npm run build:stack
```

Pushing to `main` deploys the site.
