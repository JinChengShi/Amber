#!/usr/bin/env node
// Tiny Chrome DevTools Protocol helper for inspecting the Amber WebView2 window.
// Usage:
//   node scripts/cdp.js targets
//   node scripts/cdp.js eval "<expression>" [--await]
//   node scripts/cdp.js shot <out.png> [width] [height]
//
// Requires the app to be running with WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9222".

const PORT = process.env.CDP_PORT || '9222';

async function pageTarget() {
  const res = await fetch(`http://127.0.0.1:${PORT}/json/list`);
  const list = await res.json();
  const pages = list.filter((t) => t.type === 'page');
  const match = process.env.CDP_MATCH || '';
  const idx = Number(process.env.CDP_INDEX || 0);
  const page = match
    ? pages.find((t) => (t.url || '').includes(match) || (t.title || '').includes(match))
    : pages[idx];
  if (!page) throw new Error('no page target');
  return page;
}

function connect(url) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url);
    const pending = new Map();
    let id = 0;
    ws.addEventListener('open', () => {
      resolve({
        send(method, params = {}) {
          return new Promise((res, rej) => {
            const mid = ++id;
            pending.set(mid, { res, rej });
            ws.send(JSON.stringify({ id: mid, method, params }));
          });
        },
        close() { ws.close(); },
      });
    });
    ws.addEventListener('error', (e) => reject(new Error('ws error: ' + (e.message || 'connect failed'))));
    ws.addEventListener('message', (ev) => {
      const msg = JSON.parse(ev.data);
      if (msg.id && pending.has(msg.id)) {
        const { res, rej } = pending.get(msg.id);
        pending.delete(msg.id);
        if (msg.error) rej(new Error(JSON.stringify(msg.error)));
        else res(msg.result);
      }
    });
  });
}

async function main() {
  const [cmd, ...args] = process.argv.slice(2);
  if (cmd === 'targets') {
    const res = await fetch(`http://127.0.0.1:${PORT}/json/list`);
    console.log(JSON.stringify(await res.json(), null, 2));
    return;
  }
  const target = await pageTarget();
  const cdp = await connect(target.webSocketDebuggerUrl);
  try {
    if (cmd === 'eval') {
      let expr;
      if (args[0] === '--file') {
        const fs = await import('node:fs');
        expr = fs.readFileSync(args[1], 'utf8');
      } else {
        expr = args.filter((a) => a !== '--await').join(' ');
      }
      const r = await cdp.send('Runtime.evaluate', {
        expression: expr,
        awaitPromise: args.includes('--await'),
        returnByValue: true,
        userGesture: true,
      });
      if (r.exceptionDetails) {
        console.error('EXCEPTION:', JSON.stringify(r.exceptionDetails.exception?.description || r.exceptionDetails, null, 2));
        process.exitCode = 1;
      } else {
        const v = r.result?.value;
        console.log(typeof v === 'string' ? v : JSON.stringify(v, null, 2));
      }
    } else if (cmd === 'shot') {
      const out = args[0] || 'shot.png';
      const r = await cdp.send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
      const fs = await import('node:fs');
      fs.writeFileSync(out, Buffer.from(r.data, 'base64'));
      console.log('saved', out);
    } else {
      console.error('unknown command', cmd);
      process.exitCode = 2;
    }
  } finally {
    cdp.close();
  }
}

main().catch((e) => {
  console.error('ERROR:', e.message);
  process.exit(1);
});
