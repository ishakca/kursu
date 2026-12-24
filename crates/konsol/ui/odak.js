// Tek öğrencinin ekranı: kareleri çözer, çizer; fare ve klavyeyi iletir.
import { TUSLAR } from "./tuslar.js";

const { invoke } = window.__TAURI__.core;
const $ = (k) => document.getElementById(k);
const tuval = $("tuval"), cizim = tuval.getContext("2d");
const CODEC = { codec: "avc1.42c028", optimizeForLatency: true };

let cihaz = null, no = 0, cozucu = null, bozulma = 0, jpeg = false, jpegCozuluyor = false;
export const h264Var = (async () => {
  try { return !!(await window.VideoDecoder?.isConfigSupported(CODEC))?.supported; } catch { return false; }
})();

export const odaktaki = () => cihaz;
/** Her odakta değişir; önceki öğrenciden yolda kalan kareler bununla ayıklanır. */
export const odakNo = () => no;
export const jpegKullan = () => jpeg;
/** Açıkken öğrencinin kendi faresi ve klavyesi kapatılır. */
export const denetimde = () => !!cihaz && $("denetim").checked;

function ciz(resim, en, boy) {
  // Boyutu öğrenci bilgisayarı belirler.
  if (en > 4096 || boy > 4096) return resim.close();
  if (tuval.width !== en || tuval.height !== boy) { tuval.width = en; tuval.height = boy; }
  cizim.drawImage(resim, 0, 0);
  resim.close();
  $("sahne-not").textContent = "";
}

function cozucuAc() {
  cozucuKapat();
  const c = new VideoDecoder({
    output: (k) => (c === cozucu && cihaz ? ciz(k, k.displayWidth, k.displayHeight) : k.close()),
    error: (e) => c === cozucu && cozucuHatasi(e),
  });
  c.configure(CODEC);
  cozucu = c;
}

function cozucuHatasi(e) {
  console.warn("çözücü", e);
  cozucuKapat();
  // Bu bilgisayar H.264'ü çözemiyorsa JPEG'e geç; tek seferlik hatada anahtar kare yeter.
  if (++bozulma >= 3) { jpeg = true; degisti(); } else if (cihaz) invoke("anahtar_kare", { cihaz });
}

function cozucuKapat() {
  if (cozucu && cozucu.state !== "closed") cozucu.close();
  cozucu = null;
}

export async function kareGeldi(tampon) {
  const b = new DataView(tampon), veri = new Uint8Array(tampon, 12);
  if (!cihaz || b.getUint16(6, true) !== no) return;
  const h264 = b.getUint8(0) === 1, anahtar = b.getUint8(1) === 1;
  if (!h264) {
    // Ajan en çok 1280×720 yollar. Boyutu bozuk öğrenci belirleyemesin diye tarayıcıya küçülttürülür.
    const beklenen = no, [en, boy] = [b.getUint16(2, true), b.getUint16(4, true)];
    if (!en || !boy || en > 1280 || boy > 1280 || jpegCozuluyor) return;
    jpegCozuluyor = true;
    const r = await createImageBitmap(new Blob([veri], { type: "image/jpeg" }), { resizeWidth: en, resizeHeight: boy }).catch(() => null);
    jpegCozuluyor = false;
    if (r && cihaz && no === beklenen) ciz(r, en, boy); else r?.close();
    return;
  }
  // Çözücü yetişemiyorsa kareler birikmesin; yeni anahtar kareyle sürer.
  if (cozucu?.decodeQueueSize > 12) { cozucuKapat(); if (!anahtar) invoke("anahtar_kare", { cihaz }); }
  if (!cozucu) {
    if (!anahtar) return;
    cozucuAc();
  }
  try {
    cozucu.decode(new EncodedVideoChunk({ type: anahtar ? "key" : "delta", timestamp: b.getUint32(8, true) * 66000, data: veri }));
  } catch (e) { cozucuHatasi(e); }
}

let degisti = () => {};

export async function odakAc(kimlik, degisince) {
  degisti = degisince;
  jpeg = !(await h264Var);
  bozulma = 0;
  cihaz = kimlik;
  no = (no + 1) & 0xffff;
  cizim.clearRect(0, 0, tuval.width, tuval.height);
  $("sahne-not").textContent = "Görüntü bekleniyor…";
  $("denetim").checked = false;
  denetimAyarla();
  $("odak").hidden = false;
  $("odak-kapat").focus();
  degisti();
}

export function odakKapat() {
  hepsiniBirak();
  cihaz = null;
  cozucuKapat();
  $("odak").hidden = true;
  degisti();
}

// --- Girdi ---
// Sıra bozulmasın diye bir istek bitmeden ötekisi yollanmaz; bu arada birikenler toplu gider.
let kuyruk = [], yollaniyor = false;
const basili = new Set();

async function yolla(g) {
  const son = kuyruk.at(-1);
  if (g.FareTasi && son?.FareTasi) kuyruk[kuyruk.length - 1] = g; else kuyruk.push(g);
  if (yollaniyor) return;
  yollaniyor = true;
  try {
    while (kuyruk.length && cihaz) await invoke("girdi", { cihaz, girdiler: kuyruk.splice(0) });
  } finally { yollaniyor = false; kuyruk = []; }
}

function denetimAyarla() {
  tuval.parentElement.classList.toggle("denetim", $("denetim").checked);
  if (!$("denetim").checked) hepsiniBirak();
}
function hepsiniBirak() {
  for (const g of basili) yolla(typeof g === "number" ? { Tus: { kod: g, basili: false } } : { FareTusu: { tus: g, basili: false } });
  basili.clear();
}

function konum(e) {
  const r = tuval.getBoundingClientRect();
  const o = (n, bas, uz) => Math.round(Math.min(1, Math.max(0, (n - bas) / uz)) * 65535);
  return { FareTasi: { x: o(e.clientX, r.left, r.width), y: o(e.clientY, r.top, r.height) } };
}

$("denetim").addEventListener("change", () => { denetimAyarla(); degisti(); $("denetim").blur(); });
tuval.addEventListener("pointermove", (e) => denetimde() && yolla(konum(e)));
const FARE = ["Sol", "Orta", "Sag"];
tuval.addEventListener("pointerdown", (e) => {
  // Burada `preventDefault` çağrılmaz: tarayıcı o zaman mousedown ve mouseup üretmez, tıklama gitmez.
  if (denetimde() && FARE[e.button]) tuval.setPointerCapture(e.pointerId);
});
// pointerdown yalnızca ilk düğmede gelir; düğmeler mouse olaylarından izlenir.
tuval.addEventListener("mousedown", (e) => {
  if (!denetimde() || !FARE[e.button]) return;
  e.preventDefault();
  basili.add(FARE[e.button]);
  yolla(konum(e));
  yolla({ FareTusu: { tus: FARE[e.button], basili: true } });
});
window.addEventListener("mouseup", (e) => {
  if (basili.delete(FARE[e.button])) yolla({ FareTusu: { tus: FARE[e.button], basili: false } });
});
tuval.addEventListener("contextmenu", (e) => e.preventDefault());
let dy = 0, dx = 0;
tuval.addEventListener("wheel", (e) => {
  if (!denetimde()) return;
  e.preventDefault();
  dy -= e.deltaY / 100; dx += e.deltaX / 100;
  const s = (n) => Math.max(-20, Math.min(20, Math.trunc(n)));
  const [dikey, yatay] = [s(dy), s(dx)];
  if (dikey || yatay) { dy -= dikey; dx -= yatay; yolla({ Teker: { dikey, yatay } }); }
}, { passive: false });
for (const tur of ["keydown", "keyup"]) {
  window.addEventListener(tur, (e) => {
    if (!denetimde() || document.querySelector("dialog[open]")) return;
    const kod = TUSLAR.get(e.code);
    if (!kod) return;
    e.preventDefault();
    if (tur === "keydown") basili.add(kod); else if (!basili.delete(kod)) return;
    yolla({ Tus: { kod, basili: tur === "keydown" } });
  }, true);
}
window.addEventListener("blur", hepsiniBirak);
