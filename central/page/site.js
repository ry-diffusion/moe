/** What moves in the page that presents Moe: its eyes, and the two who try the shirt with the visitor. */

const still = matchMedia("(prefers-reduced-motion: reduce)");
if (document.documentElement.lang === "en") {
  document.title = "Moe: you ask, the agents build";
  for (const img of document.querySelectorAll("img[data-en]")) img.alt = img.dataset.en;
}

const eyes = document.getElementById("eyes");
addEventListener("pointermove", ({ clientX, clientY }) => {
  if (still.matches) return;
  const { left, top, width, height } = eyes.ownerSVGElement.getBoundingClientRect();
  const [x, y] = [clientX - left - width / 2, clientY - top - height / 2];
  const far = Math.max(Math.hypot(x, y), 1), by = Math.min(far / 40, 9);
  eyes.style.transform = `translate(${(x / far) * by}px, ${(y / far) * by}px)`;
}, { passive: true });

// ---- the shirt ------------------------------------------------------------------------------------------------------------------

const demo = document.getElementById("demo");
const colours = [...demo.querySelectorAll("input")];
const [heart, likes] = ["heart", "likes"].map((id) => document.getElementById(id));
for (const c of colours) c.nextElementSibling.style.setProperty("--c", c.value);
const worn = () => demo.style.setProperty("--shirt", colours.find((c) => c.checked).value);
demo.addEventListener("change", worn);
heart.addEventListener("click", () => {
  const on = heart.getAttribute("aria-pressed") !== "true";
  heart.setAttribute("aria-pressed", on);
  likes.value = Number(likes.value) + (on ? 1 : -1);
});

/** Where a cursor stands on this part, so many points from its corner. */
function go(who, part, x = .5, y = .6) {
  const [at, from] = [part.getBoundingClientRect(), demo.getBoundingClientRect()];
  who.style.transform = `translate(${at.left - from.left + at.width * x}px, ${at.top - from.top + at.height * y}px)`;
}

const [bia, caio] = ["bia", "caio"].map((id) => document.getElementById(id));
const swatch = (n) => colours[n].nextElementSibling;
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
/** The visitor is choosing: the two only point, and take nothing from their hand. */
let touched = 0;
demo.addEventListener("pointerdown", () => (touched = Date.now()));
demo.addEventListener("keydown", () => (touched = Date.now()));

async function press(who, n) {
  go(who, swatch(n));
  await wait(1100);
  if (Date.now() - touched < 8000) return;
  who.classList.add("press");
  colours[n].checked = true;
  worn();
  setTimeout(() => who.classList.remove("press"), 320);
}

const rest = () => { go(bia, demo.querySelector(".shirt"), .7, .3); go(caio, heart, .8, .5); };
rest();
addEventListener("resize", rest);
let seen = false;
new IntersectionObserver(([e]) => (seen = e.isIntersecting), { threshold: .4 }).observe(demo);
for (let n = 1; ; n++) {
  await wait(1400);
  if (!seen || still.matches || document.hidden) continue;
  await press(n % 2 ? bia : caio, n % 3);
  await wait(900);
  go(n % 2 ? bia : caio, n % 2 ? demo.querySelector(".shirt") : heart, n % 2 ? .35 + (n % 5) / 10 : .8, .5);
}
