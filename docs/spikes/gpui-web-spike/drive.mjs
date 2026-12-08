// SPIKE driver: headless Chrome over CDP. Usage: node drive.mjs <url> <out-prefix>
import { spawn } from 'node:child_process';
import fs from 'node:fs';
const [url, out] = process.argv.slice(2);
const chrome = spawn('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', ['--headless=new', '--remote-debugging-port=9333', '--user-data-dir=' + out + '-profile', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-angle=metal', '--window-size=900,700', 'about:blank'], { stdio: 'ignore' });
const sleep = ms => new Promise(r => setTimeout(r, ms));
let targets; for (let i = 0; i < 50; i++) { try { targets = await (await fetch('http://127.0.0.1:9333/json')).json(); break; } catch { await sleep(200); } }
const page = targets.find(t => t.type === 'page');
const ws = new WebSocket(page.webSocketDebuggerUrl); await new Promise(r => ws.onopen = r);
let id = 0; const pend = new Map(); const logs = [];
ws.onmessage = e => { const m = JSON.parse(e.data); if (m.id && pend.has(m.id)) { pend.get(m.id)(m); pend.delete(m.id); } else if (m.method === 'Runtime.consoleAPICalled') logs.push(m.params.type + ': ' + m.params.args.map(a => a.value ?? a.description).join(' ')); else if (m.method === 'Runtime.exceptionThrown') logs.push('EXC: ' + JSON.stringify(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text)); };
const send = (method, params = {}) => new Promise(r => { const i = ++id; pend.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
const shot = async n => { const r = await send('Page.captureScreenshot', { format: 'png' }); fs.writeFileSync(`${out}-${n}.png`, Buffer.from(r.result.data, 'base64')); };
await send('Runtime.enable'); await send('Page.enable'); await send('Log.enable');
const t0 = Date.now(); await send('Page.navigate', { url }); await sleep(8000);
const info = await send('Runtime.evaluate', { expression: 'JSON.stringify({coi: self.crossOriginIsolated, sab: typeof SharedArrayBuffer, gpu: !!navigator.gpu, canvases: document.querySelectorAll("canvas").length, mem: performance.memory && performance.memory.usedJSHeapSize})', returnByValue: true });
console.log('env', info.result.result.value);
await shot('1-initial');
const mouse = async (x, y) => { for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 }); };
await mouse(200, 80); await sleep(300);           // focus the input (position guessed from layout)
for (const ch of 'hello web') { await send('Input.dispatchKeyEvent', { type: 'keyDown', text: ch, key: ch }); await send('Input.dispatchKeyEvent', { type: 'keyUp', key: ch }); }
await send('Input.insertText', { text: ' ação' });  // IME-style commit
await sleep(500); await shot('2-typed');
await mouse(60, 120); await sleep(500); await shot('3-added');                 // Add button
for (let i = 0; i < 5; i++) await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 300, y: 400, deltaX: 0, deltaY: 200 });
await sleep(500); await shot('4-scrolled');
// frame rate over 3 s of wheel scrolling
const fps = await send('Runtime.evaluate', { awaitPromise: true, returnByValue: true, expression: 'new Promise(r=>{let n=0,t=performance.now();const f=()=>{n++;if(performance.now()-t>3000)r(n/3);else requestAnimationFrame(f)};requestAnimationFrame(f)})' });
console.log('raf/s idle', fps.result.result.value);
console.log(logs.slice(0, 30).join('\n'));
chrome.kill(); process.exit(0);
