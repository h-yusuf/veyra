// Aquarium simulation adapted from the supplied Lost at sea.html reference.
(() => {
'use strict';

const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
if (!window.THREE || reducedMotion.matches) return;

const T = THREE;
const rand = (a, b) => a + Math.random() * (b - a);
const clamp = (x, a, b) => Math.max(a, Math.min(b, x));
const lin = hex => new T.Color(hex).convertSRGBToLinear();

/* ---------- UI ---------- */
const hintEl = document.getElementById('hint');
let hintKey = '';
function hint(key, a, b) { if (hintKey === key) return; hintKey = key; hintEl.innerHTML = a + ' <b>' + b + '</b>'; }
const controls = document.getElementById('controls');
const defaultHint = () => hint('idle', 'Drag the tank.', 'Shake it.');
defaultHint();

const cv = document.getElementById('scene');
let R;
try {
  R = new T.WebGLRenderer({ canvas: cv, antialias: true, alpha: true });
} catch {
  return;
}
R.setPixelRatio(Math.min(window.devicePixelRatio || 1, 1.75));
R.outputEncoding = T.sRGBEncoding;
R.setClearColor(0x000000, 0);
const scene = new T.Scene();
const cam = new T.PerspectiveCamera(35, 1, 0.1, 400);
const tanH = Math.tan(35 * Math.PI / 360);
const tank = new T.Group();
scene.add(tank);
scene.add(new T.HemisphereLight(0xc8f4ff, 0x0a2a2a, 0.8));
const sun = new T.DirectionalLight(0xffffff, 1.15);
sun.position.set(6, 14, 10);
scene.add(sun);
const glow = new T.PointLight(0x3fe0c5, 1.3, 45);
glow.position.set(0, -3, 9);
scene.add(glow);

let active = true;
function showPoster() {
  active = false;
  document.body.classList.remove('aquarium-ready', 'aquarium-interactive', 'grabbing');
  controls.hidden = true;
  cv.hidden = true;
  document.getElementById('cracks').hidden = true;
}
cv.addEventListener('webglcontextlost', showPoster);
reducedMotion.addEventListener('change', event => {
  if (event.matches) showPoster();
});

/* ---------- world dims + water columns ---------- */
const N = 110, h = new Float32Array(N), v = new Float32Array(N), wa = new Float32Array(N);
let W, H, Wv, Hv, tankW, dx, floorY, rest;
const ZF = 3, ZB = -3.2, G = 18, STEP = 1 / 120;
const colX = i => -tankW / 2 + i * dx;
function surfAt(x) { let f = clamp((x + tankW / 2) / dx, 0, N - 1.001); const i = f | 0, u = f - i; return rest + h[i] * (1 - u) + h[i + 1] * u; }
const colAt = x => clamp(Math.round((x + tankW / 2) / dx), 0, N - 1);

/* ---------- textures ---------- */
function ctex(w, hh, draw) { const c = document.createElement('canvas'); c.width = w; c.height = hh; const x = c.getContext('2d'); draw(x, w, hh); const t = new T.CanvasTexture(c); t.encoding = T.sRGBEncoding; t.anisotropy = 4; t._redraw = () => { x.clearRect(0, 0, w, hh); draw(x, w, hh); t.needsUpdate = true; }; return t; }
function rr(x, a, b, w, hh, r) { x.beginPath(); x.moveTo(a + r, b); x.arcTo(a + w, b, a + w, b + hh, r); x.arcTo(a + w, b + hh, a, b + hh, r); x.arcTo(a, b + hh, a, b, r); x.arcTo(a, b, a + w, b, r); x.closePath(); }
const rayTex = ctex(4, 128, (x, w, hh) => { const g = x.createLinearGradient(0, 0, 0, hh); g.addColorStop(0, 'rgba(200,255,245,1)'); g.addColorStop(1, 'rgba(200,255,245,0)'); x.fillStyle = g; x.fillRect(0, 0, w, hh); });
const iceTex = ctex(512, 512, (x, w, hh) => {
  x.fillStyle = 'rgba(225,245,255,.55)'; x.fillRect(0, 0, w, hh);
  for (let i = 0; i < 280; i++) { const a = Math.random() * 6.28, l = rand(10, 70), px = rand(0, w), py = rand(0, hh); x.strokeStyle = 'rgba(255,255,255,' + rand(.1, .5) + ')'; x.lineWidth = rand(.5, 1.6); x.beginPath(); x.moveTo(px, py); x.lineTo(px + Math.cos(a) * l, py + Math.sin(a) * l); x.stroke(); }
  for (let i = 0; i < 90; i++) { x.strokeStyle = 'rgba(255,255,255,.35)'; x.beginPath(); x.arc(rand(0, w), rand(0, hh), rand(1, 4), 0, 6.28); x.stroke(); }
});
iceTex.wrapS = iceTex.wrapT = T.RepeatWrapping; iceTex.repeat.set(3, 1);
const cardTex = ctex(512, 340, x => {
  rr(x, 2, 2, 508, 336, 36);
  x.fillStyle = '#102023';
  x.fill();
  x.strokeStyle = '#53706f';
  x.lineWidth = 3;
  x.stroke();
  x.fillStyle = '#192f33';
  rr(x, 24, 23, 464, 180, 22);
  x.fill();
  x.strokeStyle = '#a3f5e8';
  x.lineWidth = 9;
  x.lineCap = 'round';
  x.lineJoin = 'round';
  x.beginPath();
  for (const [i, [px, py]] of [[48, 122], [142, 122], [180, 84], [225, 155], [267, 63], [314, 122], [464, 122]].entries()) {
    if (i === 0) x.moveTo(px, py);
    else x.lineTo(px, py);
  }
  x.stroke();
  x.fillStyle = '#e9f4f2';
  x.font = '600 37px Inter, system-ui, sans-serif';
  x.fillText('Veyra', 30, 264);
  x.fillStyle = '#a9bfbc';
  x.font = '25px Inter, system-ui, sans-serif';
  x.fillText('Menu bar monitor', 30, 305);
});
/* Veyra's own widgets, drawn at the card's scale (160 px per unit) and fed by a slow fake reading. */
const ink = '#e9f4f2', dim = '#a9bfbc', mint = '#a3f5e8', track = '#23393c';
const reading = { cpu: .56, speed: 0, ram: .81, down: 4.9, temp: 61 };
function panel(x, w, hh, r) { rr(x, 2, 2, w - 4, hh - 4, r); x.fillStyle = '#102023'; x.fill(); x.strokeStyle = '#53706f'; x.lineWidth = 3; x.stroke(); }
const cpuTex = ctex(300, 300, (x, w) => {
  panel(x, w, w, 36);
  const c = w / 2, r = 92;
  x.lineCap = 'round'; x.lineWidth = 22;
  x.strokeStyle = track; x.beginPath(); x.arc(c, c - 6, r, 0, 6.283); x.stroke();
  x.strokeStyle = mint; x.beginPath(); x.arc(c, c - 6, r, -1.571, -1.571 + 6.283 * reading.cpu); x.stroke();
  x.textAlign = 'center'; x.fillStyle = ink; x.font = '600 54px Inter, system-ui, sans-serif';
  x.fillText(Math.round(reading.cpu * 100) + '%', c, c + 12);
  x.fillStyle = dim; x.font = '24px Inter, system-ui, sans-serif'; x.fillText('CPU', c, c + 46);
});
const gaugeTex = ctex(420, 300, (x, w, hh) => {
  panel(x, w, hh, 36);
  const cx = w / 2, cy = 196, r = 136, a0 = Math.PI * .85, a1 = Math.PI * 2.15, f = Math.min(1, reading.speed / 500), a = a0 + (a1 - a0) * f;
  x.lineCap = 'round'; x.lineWidth = 20;
  x.strokeStyle = track; x.beginPath(); x.arc(cx, cy, r, a0, a1); x.stroke();
  x.strokeStyle = mint; x.beginPath(); x.arc(cx, cy, r, a0, a); x.stroke();
  x.strokeStyle = ink; x.lineWidth = 7; x.beginPath(); x.moveTo(cx, cy); x.lineTo(cx + Math.cos(a) * (r - 34), cy + Math.sin(a) * (r - 34)); x.stroke();
  x.fillStyle = ink; x.beginPath(); x.arc(cx, cy, 13, 0, 6.283); x.fill();
  x.textAlign = 'center'; x.font = '600 46px Inter, system-ui, sans-serif'; x.fillText(Math.round(reading.speed), cx, 258);
  x.fillStyle = dim; x.font = '22px Inter, system-ui, sans-serif'; x.fillText('Mbps down', cx, 286);
});
const barTex = ctex(640, 84, (x, w, hh) => {
  rr(x, 2, 2, w - 4, hh - 4, 22); x.fillStyle = 'rgba(16,32,35,.94)'; x.fill(); x.strokeStyle = '#53706f'; x.lineWidth = 3; x.stroke();
  x.textBaseline = 'middle'; x.font = '600 27px Inter, system-ui, sans-serif';
  let px = 30;
  for (const [k, v] of [['CPU', Math.round(reading.cpu * 100) + '%'], ['RAM', Math.round(reading.ram * 100) + '%'], ['↓', reading.down.toFixed(1) + ' MB/s'], ['', reading.temp + '°']]) {
    if (k) { x.fillStyle = dim; x.fillText(k, px, hh / 2 + 1); px += x.measureText(k).width + 8; }
    x.fillStyle = ink; x.fillText(v, px, hh / 2 + 1); px += x.measureText(v).width + 30;
  }
});
const batteryTex = ctex(300, 140, (x, w, hh) => {
  panel(x, w, hh, 30);
  rr(x, 26, 40, 98, 56, 12); x.strokeStyle = ink; x.lineWidth = 5; x.stroke();
  rr(x, 128, 58, 8, 20, 3); x.fillStyle = ink; x.fill();
  rr(x, 35, 49, 80, 38, 7); x.fillStyle = '#5ee8ce'; x.fill();
  x.fillStyle = ink; x.font = '600 38px Inter, system-ui, sans-serif'; x.fillText('100%', 156, 78);
  x.fillStyle = dim; x.font = '20px Inter, system-ui, sans-serif'; x.fillText('Charging', 158, 106);
});
const liveTex = [cpuTex, gaugeTex, barTex];
function tickReading(t) {
  reading.cpu = .44 + .16 * Math.sin(t * .7) + .05 * Math.sin(t * 2.3);
  const run = t % 9; // a speed test: ramp, hold with jitter, settle
  reading.speed = run < 2 ? 312 * run / 2 : run < 6 ? 300 + 22 * Math.sin(t * 5) : 312 * Math.max(0, 1 - (run - 6) / 1.5);
  reading.down = 3.2 + 2.4 * (Math.sin(t * 1.1) * .5 + .5);
  reading.temp = Math.round(60 + 7 * Math.sin(t * .25));
  for (const tex of liveTex) tex._redraw();
}
document.fonts.ready.then(() => {
  for (const tex of [cardTex, batteryTex, ...liveTex]) tex._redraw();
});

/* ---------- water materials ---------- */
function strip(mat, colors) {
  const g = new T.PlaneGeometry(1, 1, N - 1, 1);
  if (colors) { const a = []; for (let r = 0; r < 2; r++) for (let i = 0; i < N; i++) { const c = colors[r]; a.push(c.r, c.g, c.b); } g.setAttribute('color', new T.Float32BufferAttribute(a, 3)); }
  const m = new T.Mesh(g, mat); m.frustumCulled = false; return m;
}
const backMat = new T.MeshBasicMaterial({ vertexColors: true });
const frontMat = new T.MeshBasicMaterial({ vertexColors: true, transparent: true, opacity: .26, depthWrite: false });
const iceMat = new T.MeshBasicMaterial({ map: iceTex, transparent: true, opacity: 0, depthWrite: false });
const surfMat = new T.MeshBasicMaterial({ color: 0x8ff2e2, transparent: true, opacity: .3, side: T.DoubleSide, depthWrite: false });
const lineMat = new T.LineBasicMaterial({ color: 0xd2fff7, transparent: true, opacity: .9 });
const back = strip(backMat, [lin(0x0e5157), lin(0x03181b)]);
const front = strip(frontMat, [lin(0x5df0dc), lin(0x0a5a5a)]);
const ice = new T.Mesh(front.geometry, iceMat); ice.frustumCulled = false; ice.position.z = .02; ice.renderOrder = 3; front.renderOrder = 2;
const surf = strip(surfMat); surf.renderOrder = 1;
const lineGeo = new T.BufferGeometry(); lineGeo.setAttribute('position', new T.BufferAttribute(new Float32Array(N * 3), 3));
const line = new T.Line(lineGeo, lineMat); line.frustumCulled = false; line.renderOrder = 4;
tank.add(back, front, ice, surf, line);

/* ---------- environment (rebuilt on resize) ---------- */
let env = null; const weeds = [];
const sandMat = new T.MeshStandardMaterial({ color: 0x5f5d4c, roughness: 1 });
const rockMat = new T.MeshStandardMaterial({ color: 0x2f3e40, roughness: .9, flatShading: true });
const weedCols = [0x2f8a4e, 0x47a85a, 0x2b6f63, 0x5cbf6a].map(c => new T.MeshStandardMaterial({ color: c, roughness: .7, side: T.DoubleSide }));
const rayMat = new T.MeshBasicMaterial({ map: rayTex, transparent: true, opacity: .07, blending: T.AdditiveBlending, depthWrite: false });
function build() {
  if (env) { tank.remove(env); env.traverse(o => o.geometry && o.geometry.dispose()); }
  env = new T.Group(); tank.add(env); weeds.length = 0;
  const sand = new T.Mesh(new T.BoxGeometry(tankW + 10, 5, 7.6), sandMat); sand.position.set(0, floorY - 2.5, 0); env.add(sand);
  for (let i = 0; i < 9; i++) { const r = rand(.35, 1.1); const m = new T.Mesh(new T.DodecahedronGeometry(r, 0), rockMat); m.position.set(rand(-tankW / 2, tankW / 2), floorY + r * .25, rand(-2.8, -.6)); m.rotation.set(rand(0, 3), rand(0, 3), 0); env.add(m); }
  const nw = Math.round(tankW / 2.4);
  for (let i = 0; i < nw; i++) {
    const hg = rand(1.4, Math.min(4.6, (rest - floorY) * .7)), g = new T.PlaneGeometry(.34, hg, 1, 10); g.translate(0, hg / 2, 0);
    const m = new T.Mesh(g, weedCols[i % 4]); m.position.set(-tankW / 2 + (i + rand(.1, .9)) * tankW / nw, floorY - .05, rand(-2.9, -1)); m.rotation.y = rand(-.6, .6);
    env.add(m); weeds.push({ m, base: g.attributes.position.array.slice(), hg, ph: rand(0, 6) });
  }
  for (let i = 0; i < 5; i++) { const m = new T.Mesh(new T.PlaneGeometry(rand(1, 2.2), rest - floorY + 1), rayMat); m.position.set(rand(-tankW / 2.4, tankW / 2.4), (rest + floorY) / 2, -2.95); m.rotation.z = rand(-.3, .3); env.add(m); }
}

/* ---------- glass DMG letters and floating installer ---------- */
function trace(path, points) {
  for (const [i, [x, y]] of points.entries()) {
    if (i === 0) path.moveTo(x, y);
    else path.lineTo(x, y);
  }
  path.closePath();
  return path;
}

const dShape = trace(new T.Shape(), [[0, 0], [1.25, 0], [2.1, .7], [2.32, 1.5], [2.1, 2.3], [1.25, 3], [0, 3]]);
dShape.holes.push(trace(new T.Path(), [[.55, .56], [.55, 2.44], [1.05, 2.44], [1.56, 2.02], [1.72, 1.5], [1.56, .98], [1.05, .56]]));
const mShape = trace(new T.Shape(), [[0, 0], [.55, 0], [.55, 2], [1.17, 1.05], [1.4, 1.05], [2.02, 2], [2.02, 0], [2.57, 0], [2.57, 3], [2.05, 3], [1.28, 1.82], [.52, 3], [0, 3]]);
const gShape = trace(new T.Shape(), [[2.3, 2.56], [1.81, 3], [.73, 3], [0, 2.27], [0, .73], [.73, 0], [1.84, 0], [2.36, .52], [2.36, 1.64], [1.17, 1.64], [1.17, 1.12], [1.81, 1.12], [1.81, .75], [1.61, .55], [.96, .55], [.55, .96], [.55, 2.04], [.96, 2.45], [1.61, 2.45], [1.95, 2.13]]);
const ext = { depth: .9, bevelEnabled: true, bevelThickness: .16, bevelSize: .12, bevelSegments: 4, curveSegments: 28 };
const glassMat = new T.MeshPhysicalMaterial({ color: 0xcff7f2, roughness: .08, metalness: 0, clearcoat: 1, clearcoatRoughness: .08, transparent: true, opacity: .9, emissive: 0x0d3f3d, emissiveIntensity: .7 });
const iceGlass = new T.Color(0xeaf8ff), seaGlass = new T.Color(0xcff7f2);
function letter(shape) { const g = new T.ExtrudeGeometry(shape, ext); g.center(); g.scale(1.05, 1.05, 1); return new T.Mesh(g, glassMat); }
const cardMesh = new T.Mesh(new T.PlaneGeometry(3.2, 2.12), new T.MeshStandardMaterial({ map: cardTex, transparent: true, side: T.DoubleSide, roughness: .4 }));
const bodies = [];
function addBody(mesh, r, dens, kind, fx, z) { tank.add(mesh); bodies.push({ mesh, r, dens, kind, fx, z, x: 0, y: 0, vx: 0, vy: 0, a: 0, av: 0, ph: rand(0, 6), m: r * r * dens, above: false }); }
addBody(letter(dShape), 1.45, 1.3, 'letter', -.17, -.3);
addBody(letter(mShape), 1.45, 1.3, 'letter', 0, .2);
addBody(letter(gShape), 1.45, 1.3, 'letter', .17, -.1);
addBody(cardMesh, 1.1, .7, 'float', -.33, -.9);
function widget(tex, w, hh) { return new T.Mesh(new T.PlaneGeometry(w, hh), new T.MeshStandardMaterial({ map: tex, transparent: true, side: T.DoubleSide, roughness: .4 })); }
addBody(widget(cpuTex, 1.875, 1.875), .85, .65, 'float', -.13, .5);
addBody(widget(gaugeTex, 2.625, 1.875), 1.05, .7, 'float', .12, -.6);
addBody(widget(barTex, 4.6, .6), .95, .45, 'float', .36, -1.4);
addBody(widget(batteryTex, 1.875, .875), .7, .55, 'float', -.43, .8);
bodies.at(-2).wide = bodies.at(-1).wide = true; // the menu bar strip and battery only fit a wide tank
function placeBodies() { for (const b of bodies) { b.x = b.kind === 'letter' ? Math.sign(b.fx) * Math.max(Math.abs(b.fx) * tankW, 2.95) : b.fx * tankW; b.y = b.kind === 'letter' ? floorY + b.r : rest - .1; b.vx = b.vy = b.av = 0; b.a = b.kind === 'letter' ? rand(-.12, .12) : 0; } }

/* ---------- fish + crab ---------- */
const fish = [];
const fishCols = [0x3d7bff, 0x5fd3ff, 0x3d7bff, 0xff8a3d, 0x2f64e0, 0x7fe3ff, 0x3d7bff];
for (const c of fishCols) {
  const mat = new T.MeshStandardMaterial({ color: c, roughness: .35, emissive: c, emissiveIntensity: .15 });
  const g = new T.Group();
  const body = new T.Mesh(new T.SphereGeometry(.3, 14, 10), mat); body.scale.set(1.7, .85, .6);
  const tail = new T.Mesh(new T.ConeGeometry(.24, .42, 4), mat); tail.rotation.z = -Math.PI / 2; tail.position.x = -.62;
  const eye = new T.Mesh(new T.SphereGeometry(.05, 8, 6), new T.MeshBasicMaterial({ color: 0x02080a })); eye.position.set(.33, .07, .15);
  g.add(body, tail, eye); g.scale.setScalar(rand(.7, 1.05)); tank.add(g);
  fish.push({ g, tail, x: 0, y: 0, z: rand(-2.2, 1.6), dir: Math.random() < .5 ? -1 : 1, sp: rand(1, 2.2), ty: 0, ph: rand(0, 6), turn: 0 });
}
// Five fish carry a Veyra module; tapping one names what that module shows.
const modules = [['CPU', 'Load, temperature', 'and top processes.'], ['RAM', 'Memory pressure,', 'swap and top apps.'], ['Disk', 'Free space,', 'reads and writes.'], ['Network', 'Live speeds and', 'a built-in speed test.'], ['Battery', 'Charge, health', 'and power draw.']];
modules.forEach(([name], i) => {
  const tex = ctex(220, 84, (x, w, hh) => { rr(x, 3, 3, w - 6, hh - 6, 38); x.fillStyle = 'rgba(16,32,35,.9)'; x.fill(); x.strokeStyle = mint; x.lineWidth = 4; x.stroke(); x.fillStyle = ink; x.font = '600 38px Inter, system-ui, sans-serif'; x.textAlign = 'center'; x.textBaseline = 'middle'; x.fillText(name, w / 2, hh / 2 + 2); });
  const badge = new T.Mesh(new T.PlaneGeometry(1.05, .4), new T.MeshBasicMaterial({ map: tex, transparent: true, depthWrite: false }));
  badge.renderOrder = 5; tank.add(badge); fish[i].badge = badge; fish[i].module = modules[i];
  document.fonts.ready.then(() => tex._redraw());
});
function placeFish() { for (const f of fish) { f.x = rand(-tankW / 2.5, tankW / 2.5); f.y = f.ty = rand(floorY + 1, rest - 1); } }
const crab = { g: new T.Group(), legs: [], x: 0, y: 0, vy: 0, dir: 1 };
{
  const cm = new T.MeshStandardMaterial({ color: 0xd9603a, roughness: .5 });
  const body = new T.Mesh(new T.SphereGeometry(.5, 16, 10), cm); body.scale.set(1.4, .62, 1); crab.g.add(body);
  for (const s of [-1, 1]) {
    const claw = new T.Mesh(new T.SphereGeometry(.22, 10, 8), cm); claw.scale.set(1.2, .8, .8); claw.position.set(s * .8, .18, .35); crab.g.add(claw);
    const eye = new T.Mesh(new T.SphereGeometry(.07, 8, 6), new T.MeshBasicMaterial({ color: 0x050505 })); eye.position.set(s * .18, .38, .3); crab.g.add(eye);
    for (let i = 0; i < 3; i++) { const leg = new T.Mesh(new T.CylinderGeometry(.04, .04, .55, 5), cm); leg.position.set(s * .7, -.12, (i - 1) * .3); leg.rotation.z = s * 1; leg._b = s * 1; crab.g.add(leg); crab.legs.push(leg); }
  }
  const pack = new T.Group(); pack.position.set(0, .5, 0); pack.rotation.z = .08;
  const shell = new T.Mesh(new T.BoxGeometry(.64, .34, .28), new T.MeshStandardMaterial({ color: 0x1a3033, roughness: .5 }));
  const charge = new T.Mesh(new T.BoxGeometry(.5, .22, .3), new T.MeshStandardMaterial({ color: 0x5ee8ce, emissive: 0x5ee8ce, emissiveIntensity: .6 }));
  const cap = new T.Mesh(new T.BoxGeometry(.07, .14, .14), shell.material); cap.position.x = .35;
  pack.add(shell, charge, cap); crab.g.add(pack);
  crab.g.position.z = 1.4; tank.add(crab.g);
}

/* ---------- cooling fan on the sand: it spins with the menu bar temperature ---------- */
const fan = { g: new T.Group(), rotor: new T.Group(), x: 0, spin: 0 };
{
  const metal = new T.MeshStandardMaterial({ color: 0x3c5558, roughness: .45, metalness: .3 });
  const stand = new T.Mesh(new T.CylinderGeometry(.08, .16, 1.3, 8), metal); stand.position.y = .65;
  const ring = new T.Mesh(new T.TorusGeometry(.92, .07, 8, 40), metal); ring.position.y = 1.5;
  const hub = new T.Mesh(new T.CylinderGeometry(.16, .16, .14, 16), new T.MeshStandardMaterial({ color: 0xa3f5e8, emissive: 0x2a8f86, emissiveIntensity: .5 })); hub.rotation.x = Math.PI / 2;
  const bladeMat = new T.MeshStandardMaterial({ color: 0x8fd9cc, roughness: .35, transparent: true, opacity: .85, side: T.DoubleSide });
  for (let i = 0; i < 5; i++) { const b = new T.Mesh(new T.PlaneGeometry(.26, .74), bladeMat); b.geometry.translate(0, .45, 0); b.rotation.set(0, .5, i * Math.PI * 2 / 5); fan.rotor.add(b); }
  fan.rotor.add(hub); fan.rotor.position.y = 1.5;
  fan.g.add(stand, ring, fan.rotor); tank.add(fan.g);
}

/* ---------- chip jellyfish: its pulse follows the CPU ring ---------- */
const chipTex = ctex(256, 256, x => {
  rr(x, 40, 40, 176, 176, 26); x.fillStyle = '#14292c'; x.fill();
  x.fillStyle = mint;
  for (let i = 0; i < 4; i++) { const p = 70 + i * 38; x.fillRect(p, 18, 12, 24); x.fillRect(p, 214, 12, 24); x.fillRect(18, p, 24, 12); x.fillRect(214, p, 24, 12); }
  x.strokeStyle = mint; x.lineWidth = 10; x.lineCap = x.lineJoin = 'round'; x.beginPath();
  [[72, 128], [104, 128], [118, 100], [138, 160], [156, 112], [184, 128]].forEach(([a, b], i) => i ? x.lineTo(a, b) : x.moveTo(a, b));
  x.stroke();
});
const jelly = { g: new T.Group(), arms: [], x: 0, y: 0, ph: 0 };
{
  const bell = new T.Mesh(new T.SphereGeometry(.85, 24, 12, 0, Math.PI * 2, 0, Math.PI / 2), new T.MeshStandardMaterial({ color: 0x9ff5e6, transparent: true, opacity: .32, roughness: .2, emissive: 0x2a8f86, emissiveIntensity: .4, side: T.DoubleSide, depthWrite: false }));
  bell.scale.y = .9;
  const chip = new T.Mesh(new T.PlaneGeometry(.9, .9), new T.MeshBasicMaterial({ map: chipTex, transparent: true }));
  chip.position.set(0, .32, .3);
  jelly.g.add(bell, chip);
  const armMat = new T.MeshBasicMaterial({ color: 0xa3f5e8, transparent: true, opacity: .55, side: T.DoubleSide, depthWrite: false });
  for (let i = 0; i < 6; i++) {
    const g = new T.PlaneGeometry(.06, 1.7, 1, 10); g.translate(0, -.85, 0);
    const m = new T.Mesh(g, armMat); m.position.set(-.6 + i * .24, 0, rand(-.2, .2)); jelly.g.add(m);
    jelly.arms.push({ m, base: g.attributes.position.array.slice(), ph: i * .7 });
  }
  tank.add(jelly.g);
}

/* ---------- particles ---------- */
function points(n, size, color, op, parent) {
  const g = new T.BufferGeometry(); g.setAttribute('position', new T.BufferAttribute(new Float32Array(n * 3).fill(-999), 3));
  const m = new T.PointsMaterial({ size, color, transparent: true, opacity: op, depthWrite: false }); const p = new T.Points(g, m); p.frustumCulled = false; parent.add(p); return p;
}
const NB = 70, bub = points(NB, .14, 0xc8fff6, .55, tank), bd = [];
for (let i = 0; i < NB; i++) bd.push({ x: 0, y: -999, z: rand(-2.5, 2.5), s: rand(.6, 1.8) });
const ND = 260, drops = points(ND, .15, 0xc6fff3, .85, tank), dd = [];
for (let i = 0; i < ND; i++) dd.push({ x: 0, y: -999, z: 0, vx: 0, vy: 0, on: false });
let dropIdx = 0;
function spawnDrop(x, y, vx, vy) { const d = dd[dropIdx]; dropIdx = (dropIdx + 1) % ND; d.x = x; d.y = y; d.z = rand(-2.5, 2.8); d.vx = vx; d.vy = vy; d.on = true; }
const NS = 240, snow = points(NS, .1, 0xffffff, 0, scene), sd = [];
for (let i = 0; i < NS; i++) sd.push({ x: 0, y: 0, z: rand(-2, 5), s: rand(.6, 1.6), ph: rand(0, 6) });
function placeSnow() { for (const s of sd) { s.x = rand(-Wv / 2, Wv / 2); s.y = rand(-Hv / 2, Hv / 2); } }
const shards = [];
function spawnShards() {
  for (let i = 0; i < 46; i++) {
    const g = new T.BufferGeometry(), r = rand(.45, 1.3), a0 = rand(0, 6.28), a1 = a0 + rand(1.6, 2.4), a2 = a1 + rand(1.6, 2.4);
    g.setAttribute('position', new T.Float32BufferAttribute([Math.cos(a0) * r, Math.sin(a0) * r, 0, Math.cos(a1) * r, Math.sin(a1) * r, 0, Math.cos(a2) * r, Math.sin(a2) * r, 0], 3)); g.computeVertexNormals();
    const m = new T.Mesh(g, new T.MeshStandardMaterial({ color: 0xe8f7ff, transparent: true, opacity: .85, roughness: .1, side: T.DoubleSide, emissive: 0x9cc6d6, emissiveIntensity: .35, depthWrite: false }));
    const x = rand(-tankW / 2 * .95, tankW / 2 * .95); m.position.set(x, rand(floorY + .5, rest), ZF + rand(0, .4)); tank.add(m);
    shards.push({ m, vx: rand(-5, 5) + Math.sign(x) * 2, vy: rand(4, 12), vz: rand(1, 6), rx: rand(-6, 6), ry: rand(-6, 6), life: rand(1.6, 2.6) });
  }
}

/* ---------- shake input ---------- */
const off = { x: 0, y: 0 }, offV = { x: 0, y: 0 }, tgt = { x: 0, y: 0 }, accS = { x: 0, y: 0 };
let pointer = null, grab = false, last = null, moved = 0, hintT = 0, autoShake = 0, energy = 0;
const wpp = () => Hv / H;
cv.addEventListener('pointerdown', event => {
  if (pointer !== null || event.button !== 0) return;
  pointer = event.pointerId;
  grab = true;
  last = [event.clientX, event.clientY];
  moved = 0;
  cv.setPointerCapture(pointer);
  document.body.classList.add('grabbing');
});
cv.addEventListener('pointermove', event => {
  if (event.pointerId !== pointer) return;
  const dxp = event.clientX - last[0], dyp = event.clientY - last[1];
  moved += Math.abs(dxp) + Math.abs(dyp);
  last = [event.clientX, event.clientY];
  tgt.x = clamp(tgt.x + dxp * wpp(), -4.5, 4.5);
  tgt.y = clamp(tgt.y - dyp * wpp(), -2.2, 2.2);
});
function release(event) {
  if (event.pointerId !== pointer) return;
  pointer = null;
  grab = false;
  tgt.x = tgt.y = 0;
  document.body.classList.remove('grabbing');
  if (event.type === 'pointerup' && moved < 6) tapFish(event);
}
const ray = new T.Raycaster();
function tapFish(event) {
  const { left, top } = cv.getBoundingClientRect();
  ray.setFromCamera(new T.Vector2((event.clientX - left) / W * 2 - 1, 1 - (event.clientY - top) / H * 2), cam);
  const f = fish.find(f => f.badge && ray.intersectObjects([f.g, f.badge], true).length);
  if (!f || winter) return;
  const key = 'fish:' + f.module[0];
  hint(key, f.module[0] + ' · ' + f.module[1], f.module[2]);
  clearTimeout(hintT); hintT = setTimeout(() => { if (hintKey === key) defaultHint(); }, 4000);
}
cv.addEventListener('pointerup', release);
cv.addEventListener('pointercancel', release);
cv.addEventListener('lostpointercapture', release);
document.getElementById('shakeBtn').addEventListener('click', () => { autoShake = t + .9; });
const winterBtn = document.getElementById('winterBtn');
winterBtn.addEventListener('click', toggleWinter);

/* ---------- winter ---------- */
let winter = false, winterVis = 0, freeze = 0, freezeTarget = 0, damage = 0, refreezeAt = 0, cracks = [], rectAsp = .4;
function toggleWinter() {
  winter = !winter; winterBtn.setAttribute('aria-pressed', winter); document.body.classList.toggle('winter', winter);
  damage = 0; cracks = []; refreezeAt = 0;
  if (winter) { freezeTarget = 1; hint('freezing', 'Winter edition.', 'It freezes over.'); } else { freezeTarget = 0; defaultHint(); }
}
function addCrack() {
  const cx = rand(.1, .9), cy = rand(.25, .85), rays = [], n = 3 + (Math.random() * 4 | 0);
  for (let k = 0; k < n; k++) {
    let a = rand(0, 6.28), u = cx, w = cy; const pts = [[u, w]];
    for (let s = 0, m = 5 + (Math.random() * 7 | 0); s < m; s++) { a += rand(-.55, .55); const st = rand(.02, .05); u += Math.cos(a) * st * rectAsp; w += Math.sin(a) * st; pts.push([u, w]); if (Math.random() < .18) rays.push([[u, w], [u + Math.cos(a + 1) * .03 * rectAsp, w + Math.sin(a + 1) * .03]]); }
    rays.push(pts);
  }
  cracks.push({ rays, born: t });
}
function shatter() {
  freeze = 0; freezeTarget = 0; damage = 0; cracks = []; refreezeAt = t + 7; spawnShards();
  for (let i = 0; i < N; i++) v[i] += rand(-7, 7) + Math.sin(i * .3) * 4;
  for (const b of bodies) { b.vy = rand(5, 11); b.vx = rand(-4, 4); b.av = rand(-4, 4); }
  for (let i = 0; i < 60; i++) spawnDrop(rand(-tankW / 2, tankW / 2), rest, rand(-3, 3), rand(4, 12));
  hint('broken', 'Ice broken.', 'It will freeze again.');
}

/* ---------- layout ---------- */
const crk = document.getElementById('cracks'), cx2 = crk.getContext('2d');
let frost;
const layoutRay = new T.Raycaster();
function layout() {
  if (!active) return;
  W = cv.clientWidth; H = cv.clientHeight; const asp = W / H;
  const tall = asp < .8; // phones and portrait tablets: zoom in and raise the water
  Hv = tall ? clamp(W / 30, 12.5, 17) / asp : Math.max(19, 26 / asp); Wv = Hv * asp;
  cam.aspect = asp; cam.position.set(0, .6, Hv / 2 / tanH); cam.lookAt(0, 0, 0); cam.updateProjectionMatrix();
  R.setSize(W, H, false);
  tankW = Wv + 1; dx = tankW / (N - 1); floorY = -Hv / 2 + Hv * (tall ? .1 : .08); rest = -Hv / 2 + Hv * .45;
  if (tall) { // raise the water until floating cards almost touch the download line
    const below = document.querySelector('.hero').getBoundingClientRect().bottom + 12, hit = new T.Vector3();
    cam.updateMatrixWorld(); layoutRay.setFromCamera(new T.Vector2(0, 1 - below / H * 2), cam);
    if (layoutRay.ray.intersectPlane(new T.Plane(new T.Vector3(0, 0, 1), 0), hit)) rest = Math.max(rest, hit.y - 1);
  }
  build(); placeBodies(); for (const b of bodies) if (b.wide) b.mesh.visible = !tall; placeFish(); for (const f of fish) f.g.visible = !tall || !!f.badge; placeSnow(); crab.x = tankW * (tall ? .3 : -.36); crab.y = floorY + .32; crab.vy = 0; jelly.x = tankW * .24; jelly.y = (floorY + rest) / 2; fan.x = tankW * .34; fan.g.position.set(fan.x, floorY - .05, -1.3);
  for (const b of bd) { b.x = rand(-tankW / 2, tankW / 2); b.y = rand(floorY, rest); }
  const dpr = Math.min(window.devicePixelRatio || 1, 2); crk.width = W * dpr; crk.height = H * dpr; cx2.setTransform(dpr, 0, 0, dpr, 0, 0);
  const radius = Math.hypot(W, H) / 2;
  frost = cx2.createRadialGradient(W / 2, H / 2, radius * .52, W / 2, H / 2, radius);
  frost.addColorStop(0, 'rgba(205, 239, 255, 0)');
  frost.addColorStop(1, 'rgba(205, 239, 255, .46)');
}
let rT = 0; addEventListener('resize', () => { clearTimeout(rT); rT = setTimeout(layout, 120); });
layout();
for (let i = 0; i < N; i++) h[i] = Math.sin(i * .09) * .35;

/* ---------- physics step ---------- */
const pv = { x: 0, y: 0 };
function step(dt) {
  if (t < autoShake) { tgt.x = Math.sin(t * 36) * 2.3; tgt.y = Math.cos(t * 27) * .7; } else if (!grab && autoShake) { tgt.x = tgt.y = 0; autoShake = 0; }
  pv.x = offV.x; pv.y = offV.y;
  offV.x += ((tgt.x - off.x) * 140 - offV.x * 15) * dt; offV.y += ((tgt.y - off.y) * 140 - offV.y * 15) * dt;
  off.x += offV.x * dt; off.y += offV.y * dt;
  accS.x += ((offV.x - pv.x) / dt - accS.x) * .3; accS.y += ((offV.y - pv.y) / dt - accS.y) * .3;
  const am = Math.hypot(accS.x, accS.y); if (am > 110) { accS.x *= 110 / am; accS.y *= 110 / am; }
  energy += (Math.min(1, am / 70) - energy) * .05;

  // waves
  const C = 520, D = .7 + freeze * 30, lo = -(rest - floorY) * .85, hi = (Hv / 2 - rest) * .9;
  for (let i = 0; i < N; i++) {
    const hl = i ? h[i - 1] : h[i], hr = i < N - 1 ? h[i + 1] : h[i], xn = colX(i) / (tankW / 2);
    wa[i] = C * (hl + hr - 2 * h[i]) - D * v[i] - accS.x * xn * 1.15 * (1 - freeze) - accS.y * .25 * Math.sin(i * .35 + t * 3) * (1 - freeze);
  }
  let mean = 0;
  for (let i = 0; i < N; i++) { v[i] += wa[i] * dt; h[i] = clamp(h[i] + v[i] * dt, lo, hi); mean += h[i]; }
  mean /= N; for (let i = 0; i < N; i++) { h[i] -= mean; if (freeze < .3 && v[i] > 5 && Math.random() < .03) spawnDrop(colX(i), rest + h[i], rand(-1, 1) - accS.x * .03, v[i] * .7 + rand(0, 2)); }

  // bodies
  if (freeze > .6) return;
  for (const b of bodies) {
    if (!b.mesh.visible) continue;
    const s = surfAt(b.x), f = clamp((s - (b.y - b.r)) / (2 * b.r), 0, 1);
    const sl = (surfAt(b.x + .4) - surfAt(b.x - .4)) / .8;
    let ax = -accS.x * .6 - sl * G * f * .5, ay = -G + G * f / b.dens - accS.y * .6;
    const c = colAt(b.x), k = f * Math.exp(-Math.max(0, s - b.y) / 3);
    b.vy += (v[c] - b.vy) * k * 3 * dt;
    b.vx += ax * dt; b.vy += ay * dt;
    const d = Math.exp(-(1.8 * f + .05) * dt); b.vx *= d; b.vy *= d;
    b.x += b.vx * dt; b.y += b.vy * dt;
    const tgtA = b.kind === 'float' ? Math.atan(sl) * f : 0;
    b.av += ((tgtA - b.a) * (b.kind === 'float' ? 8 : 3) - accS.x * .08) * dt; b.av *= Math.exp(-2 * dt); b.a += b.av * dt;
    if (b.y - b.r < floorY) { b.y = floorY + b.r; if (b.vy < 0) b.vy *= -.25; b.vx *= Math.exp(-3 * dt); }
    const half = Wv / 2 - Math.max(b.r, b.mesh.geometry.parameters.width / 2 || 0) - .2; if (b.x < -half) { b.x = -half; b.vx = Math.abs(b.vx) * .4; } if (b.x > half) { b.x = half; b.vx = -Math.abs(b.vx) * .4; }
    const top = Hv / 2 - b.r; if (b.y > top) { b.y = top; b.vy = -Math.abs(b.vy) * .3; }
    const above = b.y > s;
    if (above !== b.above && freeze < .3) { v[c] += b.vy * .6; if (c > 0) v[c - 1] += b.vy * .3; if (c < N - 1) v[c + 1] += b.vy * .3; if (Math.abs(b.vy) > 3) for (let q = 0; q < 6; q++) spawnDrop(b.x + rand(-.6, .6), s, rand(-2, 2), Math.abs(b.vy) * rand(.3, .7)); }
    b.above = above;
  }
  for (let i = 0; i < bodies.length; i++) for (let j = i + 1; j < bodies.length; j++) {
    const A = bodies[i], B = bodies[j], ex = B.x - A.x, ey = B.y - A.y, dd2 = Math.hypot(ex, ey) || .001, mn = A.r + B.r;
    if (dd2 >= mn || !A.mesh.visible || !B.mesh.visible) continue;
    const nx = ex / dd2, ny = ey / dd2, ov = mn - dd2, ta = A.m + B.m;
    A.x -= nx * ov * B.m / ta; A.y -= ny * ov * B.m / ta; B.x += nx * ov * A.m / ta; B.y += ny * ov * A.m / ta;
    const rv = (B.vx - A.vx) * nx + (B.vy - A.vy) * ny;
    if (rv < 0) { const jj = -1.3 * rv / (1 / A.m + 1 / B.m); A.vx -= jj * nx / A.m; A.vy -= jj * ny / A.m; B.vx += jj * nx / B.m; B.vy += jj * ny / B.m; A.av += rand(-.5, .5); B.av += rand(-.5, .5); }
  }
}

/* ---------- per-frame visuals ---------- */
function updWater() {
  const pb = back.geometry.attributes.position, pf = front.geometry.attributes.position, ps = surf.geometry.attributes.position, pl = lineGeo.attributes.position;
  for (let i = 0; i < N; i++) {
    const x = colX(i), y = rest + h[i];
    pb.setXYZ(i, x * 1.35, y, ZB); pb.setXYZ(N + i, x * 1.35, floorY - .3, ZB);
    pf.setXYZ(i, x, y, ZF); pf.setXYZ(N + i, x, floorY - .3, ZF);
    ps.setXYZ(i, x, y, ZB); ps.setXYZ(N + i, x, y, ZF);
    pl.setXYZ(i, x, y, ZF + .01);
  }
  pb.needsUpdate = pf.needsUpdate = ps.needsUpdate = pl.needsUpdate = true;
}
function proj(x, y, z) { const p = new T.Vector3(x + tank.position.x, y + tank.position.y, z).project(cam); return [(p.x + 1) / 2 * W, (1 - p.y) / 2 * H]; }
function drawCracks() {
  cx2.clearRect(0, 0, W, H);
  if (winterVis > .01) {
    cx2.globalAlpha = Math.max(freeze, winterVis * .35);
    cx2.fillStyle = frost;
    cx2.fillRect(0, 0, W, H);
    cx2.globalAlpha = 1;
  }
  if (!cracks.length) return;
  const [x0, y0] = proj(-tankW / 2, rest, ZF), [x1, y1] = proj(tankW / 2, floorY, ZF), rw = x1 - x0, rh = y1 - y0; rectAsp = rh / rw;
  cx2.lineCap = cx2.lineJoin = 'round';
  for (const c of cracks) {
    const k = Math.min(1, (t - c.born) * 5);
    for (const r of c.rays) {
      const m = Math.max(2, Math.ceil(r.length * k)); cx2.beginPath(); cx2.moveTo(x0 + r[0][0] * rw, y0 + r[0][1] * rh);
      for (let i = 1; i < m && i < r.length; i++) cx2.lineTo(x0 + r[i][0] * rw, y0 + r[i][1] * rh);
      cx2.strokeStyle = 'rgba(170,225,255,.35)'; cx2.lineWidth = 5; cx2.stroke(); cx2.strokeStyle = 'rgba(255,255,255,.95)'; cx2.lineWidth = 1.4; cx2.stroke();
    }
  }
}
const seaSurf = new T.Color(0x8ff2e2), iceSurf = new T.Color(0xf2fbff);
let t = 0, tPrev = performance.now(), accum = 0, lastTick = 0;
function frame(now) {
  if (!active) return;
  const dt = Math.min(.05, (now - tPrev) / 1000); tPrev = now; t += dt; accum += dt;
  let n = 0; while (accum >= STEP && n < 8) { step(STEP); accum -= STEP; n++; } if (n === 8) accum = 0;

  // winter state
  winterVis += ((winter ? 1 : 0) - winterVis) * Math.min(1, dt * 2);
  freeze += (freezeTarget - freeze) * Math.min(1, dt * 1.1);
  if (winter && !freezeTarget && refreezeAt && t > refreezeAt) { freezeTarget = 1; refreezeAt = 0; hint('freezing', 'Winter edition.', 'It freezes over.'); }
  if (winter && freeze > .9) {
    hint('break', 'Shake it to', 'break the ice.');
    damage += energy * dt * .9; while (cracks.length < Math.floor(damage * 7)) addCrack();
    if (damage >= 1) shatter();
  }
  iceMat.opacity = freeze * .85; frontMat.opacity = .26 + freeze * .2;
  surfMat.color.copy(seaSurf).lerp(iceSurf, freeze); surfMat.opacity = .3 + freeze * .45;
  glassMat.color.copy(seaGlass).lerp(iceGlass, freeze);
  snow.material.opacity = winterVis * .85;

  tank.position.set(off.x, off.y, 0);
  if (freeze < .7 && t - lastTick > .12) { lastTick = t; tickReading(t); }
  updWater();
  const live = 1 - Math.min(1, freeze * 1.4);
  for (const b of bodies) {
    b.mesh.position.set(b.x, b.y, b.z); b.mesh.rotation.z = b.a;
    b.mesh.rotation.y = (Math.sin(t * .8 + b.ph) * (b.kind === 'letter' ? .28 : .18) + b.vx * .03) * live + b.mesh.rotation.y * (1 - live);
  }
  for (const w of weeds) {
    const p = w.m.geometry.attributes.position;
    for (let k = 0; k < p.count; k++) { const yr = w.base[k * 3 + 1] / w.hg; p.setX(k, w.base[k * 3] + (Math.sin(t * 1.4 + w.ph + yr * 2.2) * .35 * yr - clamp(offV.x, -12, 12) * .05 * yr * yr) * live); }
    p.needsUpdate = true;
  }
  for (const f of fish) {
    if (live > 0) {
      if (Math.random() < .005) f.ty = rand(floorY + .8, rest - .8);
      if (Math.abs(f.x) > tankW / 2 - 1.2 && Math.sign(f.x) === f.dir) f.dir *= -1;
      f.x += (f.dir * f.sp * (1 + energy * 3) - accS.x * .03) * dt * live;
      f.y += ((f.ty - f.y) * .8 + Math.sin(t * 2 + f.ph) * .3) * dt * live;
      f.y = clamp(f.y, floorY + .6, surfAt(f.x) - .5);
      f.tail.rotation.y = Math.sin(t * (10 + energy * 12) + f.ph) * .5 * live;
    }
    f.turn += ((f.dir > 0 ? 0 : Math.PI) - f.turn) * Math.min(1, dt * 5 * live);
    f.g.position.set(f.x, f.y, f.z); f.g.rotation.y = f.turn;
    if (f.badge) f.badge.position.set(f.x, f.y + .5, f.z + .3);
  }
  if (live > 0) {
    const ground = floorY + .32, walking = Math.sin(t * .5) > 0;
    if (walking) crab.x += crab.dir * .9 * dt * live; if (Math.abs(crab.x) > tankW / 2 - 1.5) crab.dir = -Math.sign(crab.x);
    crab.vy -= 9 * dt * live; crab.y += crab.vy * dt * live; if (crab.y < ground) { crab.y = ground; crab.vy = energy > .55 ? rand(4, 7) : 0; }
    crab.x = clamp(crab.x - accS.x * .004, -tankW / 2 + 1, tankW / 2 - 1);
    crab.legs.forEach((l, i) => { l.rotation.z = l._b + Math.sin(t * 16 + i * 1.7) * (walking || crab.y > ground ? .35 : .05) * live; });
  }
  crab.g.position.set(crab.x, crab.y || floorY + .32, 1.4);
  if (live > 0) {
    jelly.ph += dt * (1.2 + reading.cpu * 4) * live; // a busier CPU ring makes it pulse faster
    const pulse = Math.max(0, Math.sin(jelly.ph));
    jelly.y = clamp(jelly.y + (pulse * 1.6 - .45) * dt * live, floorY + 2.2, rest - 1.4);
    jelly.x = clamp(jelly.x + Math.sin(t * .15) * .35 * dt * live, -tankW / 2 + 1.5, tankW / 2 - 1.5);
    jelly.g.scale.set(1 + pulse * .1, 1 - pulse * .14, 1);
    for (const a of jelly.arms) {
      const p = a.m.geometry.attributes.position;
      for (let k = 0; k < p.count; k++) { const yr = -a.base[k * 3 + 1] / 1.7; p.setX(k, a.base[k * 3] + Math.sin(jelly.ph * .8 + a.ph - yr * 3) * .22 * yr); }
      p.needsUpdate = true;
    }
  }
  jelly.g.position.set(jelly.x, jelly.y, -1.6);
  fan.spin += ((reading.temp - 48) * .45 * live - fan.spin) * Math.min(1, dt * 2); // hotter reading, faster fan
  fan.rotor.rotation.z -= fan.spin * dt;
  const pB = bub.geometry.attributes.position;
  bd.forEach((b, i) => { if (live > 0) { b.y += b.s * (1 + reading.speed / 120) * dt * live; b.x += Math.sin(t * 2 + i) * .2 * dt; const fx = b.x - fan.x; if (Math.abs(fx) < 2.6 && b.y < floorY + 4) b.x += Math.sign(fx) * fan.spin * .12 * dt; } if (b.y > surfAt(b.x) - .1) { b.x = rand(-tankW / 2, tankW / 2); b.y = floorY + .2; } pB.setXYZ(i, b.x, b.y, b.z); }); pB.needsUpdate = true;
  const pD = drops.geometry.attributes.position;
  dd.forEach((d, i) => { if (d.on) { d.vy -= G * dt; d.x += d.vx * dt; d.y += d.vy * dt; if (d.vy < 0 && d.y < surfAt(d.x)) d.on = false; } pD.setXYZ(i, d.on ? d.x : 0, d.on ? d.y : -999, d.z); }); pD.needsUpdate = true;
  if (winterVis > .01) { const pS = snow.geometry.attributes.position; sd.forEach((s, i) => { s.y -= s.s * dt; s.x += Math.sin(t + s.ph) * .2 * dt; if (s.y < -Hv / 2) { s.y = Hv / 2; s.x = rand(-Wv / 2, Wv / 2); } pS.setXYZ(i, s.x, s.y, s.z); }); pS.needsUpdate = true; }
  for (let i = shards.length - 1; i >= 0; i--) {
    const s = shards[i]; s.vy -= 20 * dt; s.m.position.x += s.vx * dt; s.m.position.y += s.vy * dt; s.m.position.z += s.vz * dt; s.m.rotation.x += s.rx * dt; s.m.rotation.y += s.ry * dt;
    s.life -= dt; s.m.material.opacity = Math.min(.85, s.life / 1.2 * .85);
    if (s.life <= 0) { tank.remove(s.m); s.m.geometry.dispose(); s.m.material.dispose(); shards.splice(i, 1); }
  }
  R.render(scene, cam);
  drawCracks();
  if (controls.hidden) {
    document.body.classList.add('aquarium-ready', 'aquarium-interactive');
    controls.hidden = false;
  }
  requestAnimationFrame(frame);
}
requestAnimationFrame(frame);
})();
