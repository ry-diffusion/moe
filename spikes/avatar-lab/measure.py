#!/usr/bin/env python3
"""Card #626: CPU / RSS / GPU of the avatar-lab helper while animating, paused and after resume.
usage: measure.py <helper> <model.inp>   (the frames are drained like the panel would)"""
import subprocess, sys, threading, time, re
helper, model = sys.argv[1:3]
p = subprocess.Popen([helper, model, "256"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
frames = [0]
def drain():
    while True:
        h = p.stdout.read(8)
        if len(h) < 8: return
        n = int.from_bytes(h[4:], "little"); p.stdout.read(n); frames[0] += 1
threading.Thread(target=drain, daemon=True).start()
def send(s): p.stdin.write((s + "\n").encode()); p.stdin.flush()
def gpu():
    o = subprocess.run(["ioreg", "-r", "-d", "1", "-c", "IOAccelerator"], capture_output=True, text=True).stdout
    m = re.search(r'"Device Utilization %"=(\d+)', o); return int(m.group(1)) if m else -1
def sample(label, secs=8):
    cpu0 = cputime()
    f0, g = frames[0], []
    t0 = time.time()
    while time.time() - t0 < secs:
        time.sleep(1); g.append(gpu())
    cpu1 = cputime()
    rss = int(subprocess.run(["ps","-o","rss=","-p",str(p.pid)],capture_output=True,text=True).stdout)//1024
    print(f"{label:28} cpu {(cpu1-cpu0)/secs*100:5.1f}%  fps {(frames[0]-f0)/secs:4.1f}  rss {rss} MB  gpu(sys) {g}")
def cputime():
    s = subprocess.run(["ps","-o","time=","-p",str(p.pid)],capture_output=True,text=True).stdout.strip()
    parts = s.replace(".", ":").split(":"); m, sec, cs = int(parts[-3]), int(parts[-2]), int(parts[-1])
    return m*60 + sec + cs/100
time.sleep(4)
print("baseline gpu(sys, no helper work) ~", gpu())
for st in ("idle", "thinking", "speaking", "happy", "sad"):
    send("state " + st); sample("animating " + st, 6)
send("pause"); time.sleep(1); sample("paused (hidden / reduce-motion)", 10)
send("resume"); sample("resumed idle", 6)
send("quit"); p.wait(5)
