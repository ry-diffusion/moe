/** A way straight to the computer that shares the view, with no server between (`crates/moe-daemon/src/views/direct.rs`, ADR 0208). The line of the
 * server stays: by it the two find each other, and it takes everything back when this does not open or falls. */

/** Says to this browser by which address the internet sees it, and is told nothing else. */
const STUN = "stun:stun.cloudflare.com:3478";
const GATHERS = 1500;
const OPENS = 20000;
/** The computer answers each of these; so many with no answer and it is gone. */
const BEAT = 2000;
const QUIET = 4;
/** After a try that failed. A network that did not let them meet three times will not. */
const AGAIN = [10000, 60000];
/** One that held for this long had a good way: when it falls the tries begin again. */
const HELD = 60000;
const MORE = 1;
const TEXT = 2;

const gathered = (pc) => new Promise((done) => {
  setTimeout(done, GATHERS);
  pc.addEventListener("icegatheringstatechange", () => pc.iceGatheringState === "complete" && done());
});

/** `line` says something by the server; `comes` takes a message, as the line has them; `turns` is told whether this is the way now. */
export function straight(line, comes, turns) {
  let [now, tries, again, allowed] = [null, 0, 0, false];

  function takes(way, data) {
    way.quiet = 0;
    const [head] = new Uint8Array(data, 0, 1);
    way.parts.push(data.slice(1));
    if (head & MORE) return;
    const all = joined(way.parts.splice(0));
    comes(head & TEXT ? new TextDecoder().decode(all) : all);
  }

  function drop() {
    clearTimeout(again);
    if (!now) return;
    const { pc, beat, ends } = now;
    now = null;
    clearInterval(beat);
    clearTimeout(ends);
    pc.close();
    turns(false);
  }

  function falls(way) {
    if (way !== now) return;
    if (way.since && performance.now() - way.since > HELD) tries = 0;
    drop();
    line({ Direct: null });
    if (tries < AGAIN.length) again = setTimeout(start, AGAIN[tries++]);
  }

  async function start() {
    const pc = new RTCPeerConnection({ iceServers: [{ urls: STUN }] });
    const channel = pc.createDataChannel("moe");
    channel.binaryType = "arraybuffer";
    const way = (now = { pc, channel, early: [], parts: [], quiet: 0, since: 0 });
    // What comes before the last word of the line waits for it.
    channel.onmessage = ({ data }) => (way.since ? takes(way, data) : way.early.push(data));
    channel.onclose = () => falls(way);
    pc.onconnectionstatechange = () => pc.connectionState === "failed" && falls(way);
    way.ends = setTimeout(() => way.since || falls(way), OPENS);
    try {
      await pc.setLocalDescription();
      await gathered(pc);
      // A name that only this network knows is of no use to the other side.
      if (way === now) line({ Direct: pc.localDescription.sdp.split("\r\n").filter((l) => !/^a=candidate:.*\.local /.test(l)).join("\r\n") });
    } catch (e) {
      console.warn(e);
      falls(way);
    }
  }

  return {
    /** Whether both sides want it. Says whether that is news. */
    may(on) {
      if (on === allowed || !globalThis.RTCPeerConnection) return false;
      allowed = on;
      tries = 0;
      if (on) start();
      else {
        if (now) line({ Direct: null });
        drop();
      }
      return true;
    },
    /** The line fell, and all goes with it. */
    ends() {
      allowed = false;
      drop();
    },
    /** What the line says of this: the answer, that the rest comes by here, or that nothing does any more. */
    told(said) {
      const way = now;
      if (!way) return;
      if (said === false) return falls(way);
      if (said !== true) return void way.pc.setRemoteDescription({ type: "answer", sdp: said }).catch((e) => { console.warn(e); falls(way); });
      way.since = performance.now();
      line("Over");
      way.beat = setInterval(() => (++way.quiet > QUIET ? falls(way) : this.say("Here")), BEAT);
      turns(true);
      way.early.splice(0).forEach((data) => takes(way, data));
    },
    /** Whether it went by here. */
    say(what) {
      if (!now?.since || now.channel.readyState !== "open") return false;
      now.channel.send(JSON.stringify(what));
      return true;
    },
  };
}

function joined(parts) {
  const all = new Uint8Array(parts.reduce((n, p) => n + p.byteLength, 0));
  let at = 0;
  for (const p of parts) {
    all.set(new Uint8Array(p), at);
    at += p.byteLength;
  }
  return all.buffer;
}
