import { odakAc, odakKapat, odaktaki, odakNo, jpegKullan, denetimde, kareGeldi } from "./odak.js";
import { TUSLAR } from "./tuslar.js";

const { invoke, Channel, convertFileSrc } = window.__TAURI__.core;
const $ = (k) => document.getElementById(k);
/** Ağdan gelen adlar yalnızca textContent ile yazılır. */
function el(ad, sinif, metin) {
  const e = document.createElement(ad);
  if (sinif) e.className = sinif;
  if (metin !== undefined) e.textContent = metin;
  return e;
}

let durum = { sinif_adi: "", cihazlar: [], bekleyenler: [], yayin: false };
const secili = new Set(), kartlar = new Map();

// --- Bildirim ---
function bildir(metin, kotu = false, kalici = false) {
  const b = el("div", "bildirim" + (kotu ? " kotu" : ""));
  const k = el("button", "", "×");
  k.setAttribute("aria-label", "Bildirimi kapat");
  k.onclick = () => b.remove();
  b.append(el("span", "", metin), k);
  $("bildirimler").append(b);
  if (kalici) b.dataset.kalici = "";
  const gecici = $("bildirimler").querySelectorAll(":scope > :not([data-kalici])");
  if (gecici.length > 5) gecici[0].remove();
  if (!kalici) setTimeout(() => b.remove(), kotu ? 15000 : 6000);
  return b;
}
async function dene(is) {
  try { return await is(); } catch (e) { bildir(String(e), true); }
}

// --- Hedef ---
const hedef = () => (secili.size ? [...secili] : durum.cihazlar.map((c) => c.kimlik));
const bagliHedef = () => hedef().filter((k) => durum.cihazlar.find((c) => c.kimlik === k)?.bagli);
const adi = (k) => durum.cihazlar.find((c) => c.kimlik === k)?.ad ?? k;
const kac = (n) => `${n} bilgisayar`;

async function komut(k, tamam) {
  const c = bagliHedef();
  if (!c.length) return bildir("Bağlı bilgisayar yok.", true);
  const hatalar = await dene(() => invoke("komut", { cihazlar: c, komut: k }));
  if (!hatalar) return;
  if (hatalar.length < c.length) bildir(`${tamam}: ${kac(c.length - hatalar.length)}.`);
  if (hatalar.length) bildir(hatalar.map(([k, n]) => `${adi(k)}: ${n}`).join("\n"), true);
}

// --- Izgara ---
function kartOlustur(k) {
  const kart = el("div", "kart"), ekran = el("button", "ekran"), alt = el("label", "alt"), sec = el("input"), bilgi = el("div", "bilgi");
  const y = { kart, ekran, sec, resim: el("img"), not: el("span", "not"), kilit: el("span", "kilit"), kisit: el("span", "kisit"), ad: el("div", "ad"), ayrinti: el("div", "ayrinti") };
  sec.type = "checkbox";
  y.resim.alt = "";
  // Kare gelmeden önceki kırık resim simgesi görünmesin.
  y.resim.hidden = true;
  y.resim.onload = () => (y.resim.hidden = false);
  y.resim.onerror = () => (y.resim.hidden = true);
  sec.onchange = () => { sec.checked ? secili.add(k) : secili.delete(k); ciz(); };
  ekran.onclick = () => (durum.cihazlar.find((c) => c.kimlik === k)?.bagli ? odakAc(k, izlemeyiAyarla).then(odakCiz) : bildir("Bu bilgisayar bağlı değil.", true));
  bilgi.append(y.ad, y.ayrinti);
  alt.append(sec, bilgi);
  ekran.append(y.not, y.resim, y.kilit, y.kisit);
  kart.append(ekran, alt);
  return y;
}

function resimYenile(y, k, sira) {
  if (sira == null) { y.resim.hidden = true; y.resim.removeAttribute("src"); y.sira = null; return; }
  if (y.sira === sira) return;
  y.sira = sira;
  y.resim.src = `${convertFileSrc(k, "izgara")}?${sira}`;
}

function kilitYazisi(c) {
  if (c.kilitli) return c.kilit_istendi ? "Kilitli" : "Açılıyor…";
  if (!c.kilit_istendi) return "";
  return c.bagli ? "Kilitleniyor…" : "Kilit istendi";
}

function kisitYazisi({ internet, uygulamalar, usb }) {
  const tur = typeof internet === "string" ? internet : Object.keys(internet)[0];
  return [{ Kapali: "İnternet", Yalniz: "İzinli siteler", Haric: "Yasaklı siteler" }[tur], uygulamalar.length && "Programlar", usb && "USB"].filter(Boolean).join(" · ");
}

function ciz() {
  const { cihazlar } = durum, izleniyor = $("izgara-acik").checked;
  $("izgara").classList.toggle("isimler", !izleniyor);
  for (const k of [...kartlar.keys()]) {
    if (!cihazlar.some((c) => c.kimlik === k)) { kartlar.get(k).kart.remove(); kartlar.delete(k); secili.delete(k); }
  }
  // Ada göre sıra sabit kalır; bağlanıp kopan bilgisayar yer değiştirmez.
  const sirali = [...cihazlar].sort((a, b) => a.ad.localeCompare(b.ad, "tr", { numeric: true }));
  sirali.forEach((c, i) => {
    if (!kartlar.has(c.kimlik)) kartlar.set(c.kimlik, kartOlustur(c.kimlik));
    const y = kartlar.get(c.kimlik);
    if ($("izgara").children[i] !== y.kart) $("izgara").insertBefore(y.kart, $("izgara").children[i] ?? null);
    y.kart.classList.toggle("kopuk", !c.bagli);
    y.kart.classList.toggle("kilitli", c.kilitli);
    y.kart.classList.toggle("secili", secili.has(c.kimlik));
    y.sec.checked = secili.has(c.kimlik);
    y.sec.setAttribute("aria-label", `${c.ad} seç`);
    y.ad.textContent = c.ad;
    y.ayrinti.textContent = c.bagli ? [c.kullanici ?? "Oturum açık değil", c.pencere].filter(Boolean).join(" · ") : "Bağlı değil";
    y.ayrinti.title = c.bagli ? `${c.isletim} · CPU %${c.cpu} · Bellek %${c.ram}` : "";
    y.not.textContent = !izleniyor ? c.ad : !c.bagli ? "Kapalı" : c.ekran_sorunu ?? "Görüntü bekleniyor…";
    y.kilit.textContent = kilitYazisi(c);
    y.kilit.hidden = !y.kilit.textContent;
    y.kisit.textContent = c.kisit_hatasi ? "Kısıtlama sorunu" : !c.kisit ? "" : `⊘ ${kisitYazisi(c.kisit)}`;
    y.kisit.hidden = !y.kisit.textContent;
    y.kisit.classList.toggle("kotu", !!c.kisit_hatasi);
    y.kisit.title = c.kisit_hatasi ?? (c.kisit ? `Kısıtlı: ${kisitYazisi(c.kisit)}` : "");
    y.ekran.setAttribute("aria-label", `${c.ad} ekranını aç${c.bagli ? "" : ", bağlı değil"}${c.kilitli ? ", kilitli" : ""}${y.kisit.textContent && `, ${c.kisit_hatasi ? "kısıtlama sorunu" : `kısıtlı: ${kisitYazisi(c.kisit)}`}`}`);
    resimYenile(y, c.kimlik, c.bagli && !c.ekran_sorunu ? c.izgara_sira : null);
  });
  const bagli = cihazlar.filter((c) => c.bagli).length;
  $("sinif-adi").textContent = durum.sinif_adi;
  const ozet = [["bagli", bagli, "bağlı"], ["kapali", cihazlar.length - bagli, "kapalı"], ["kilitli", cihazlar.filter((c) => c.kilitli).length, "kilitli"]].filter(([, n]) => n);
  // Ekran okuyucu her yenilemede baştan okumasın.
  if ($("sayac").dataset.imza !== String(ozet)) {
    $("sayac").dataset.imza = ozet;
    $("sayac").replaceChildren(...ozet.map(([s, n, ad]) => el("span", `durum ${s}`, `${n} ${ad}`)));
  }
  $("hedef").textContent = secili.size ? `${secili.size} seçili` : "Tüm sınıf";
  $("hedef").classList.toggle("secim", secili.size > 0);
  $("secimi-temizle").hidden = !secili.size;
  $("bos").hidden = cihazlar.length > 0;
  for (const b of document.querySelectorAll(".cubuk button")) b.disabled = !cihazlar.length || (b.id === "odev" && !!odevKutusu);
  $("kisit-hepsini-kaldir").disabled = !cihazlar.some((c) => c.kisit);
  $("yayin-serit").hidden = !durum.yayin;
  $("kayit-rozet").hidden = !durum.bekleyenler.length;
  $("kayit-rozet").textContent = durum.bekleyenler.length;
  bekleyenleriCiz();
  odakCiz();
}

let bekliyor = false;
/** 30 öğrencinin durum mesajları arka arkaya gelir; en çok saniyede 5 kez çizilir. */
function yenile() {
  if (bekliyor) return;
  bekliyor = true;
  setTimeout(async () => { bekliyor = false; durum = (await dene(() => invoke("gorunum"))) ?? durum; ciz(); }, 200);
}

// --- İzleme ---
function izlemeyiAyarla() {
  // Pencere simge durumundayken veya odak açıkken küçük resimlere gerek yok.
  const izgara = $("izgara-acik").checked && !kucuk && !odaktaki();
  dene(() => invoke("izle", { izgara, odak: kucuk ? null : odaktaki(), no: odakNo(), jpeg: jpegKullan(), denetim: !kucuk && denetimde() }));
}
let kucuk = false;
addEventListener("kucultme", (e) => {
  if (e.detail === kucuk) return;
  kucuk = e.detail;
  izlemeyiAyarla();
});
$("izgara-acik").onchange = () => { izlemeyiAyarla(); yenile(); };

// 30 ekranın tek bakışta görünmesi için kart boyutu; seçim bu bilgisayarda kalır.
const boyutla = () => $("izgara").style.setProperty("--kart", `${$("boyut").value}px`);
$("boyut").value = localStorage.getItem("boyut") ?? 220;
$("boyut").oninput = () => { boyutla(); localStorage.setItem("boyut", $("boyut").value); };
boyutla();

// --- Odak ---
function odakCiz() {
  const k = odaktaki();
  if (!k) return;
  const c = durum.cihazlar.find((c) => c.kimlik === k);
  if (!c) return odakKapat();
  $("odak-ad").textContent = c.ad;
  $("odak-durum").textContent = !c.bagli ? "Bağlantı koptu, yeniden bekleniyor…" : c.ekran_sorunu ?? c.kullanici ?? "Oturum açık değil";
  $("odak-kilit").textContent = c.kilit_istendi ? "Kilidi aç" : "Kilitle";
}
$("odak-kapat").onclick = odakKapat;
// Denetimdeyken Esc öğrenciye gider; açık pencere varsa yalnızca onu kapatır.
addEventListener("keydown", (e) => { if (e.key === "Escape" && odaktaki() && !denetimde() && !document.querySelector("dialog[open]")) odakKapat(); });
$("odak-kilit").onclick = () => {
  const c = durum.cihazlar.find((c) => c.kimlik === odaktaki());
  kilitle([c.kimlik], !c.kilit_istendi);
};
$("odak-ad-degis").onclick = async () => {
  const cihaz = odaktaki(), ad = await sor({ baslik: "Yeniden adlandır", etiket: "Bilgisayarın adı", deger: adi(cihaz), tamam: "Kaydet" });
  if (ad) dene(() => invoke("cihaz_adlandir", { cihaz, ad }));
};
$("odak-sil").onclick = async () => {
  const cihaz = odaktaki();
  if (await sor({ baslik: `${adi(cihaz)} listeden silinsin mi?`, aciklama: "Bu bilgisayar bir daha bağlanamaz. Geri eklemek için yeniden onaylamanız gerekir.", tamam: "Sil" })) dene(() => invoke("cihaz_sil", { cihaz }));
};

// --- Pencereler ---
async function pencereleriYukle() {
  const cihaz = odaktaki(), liste = $("pencere-listesi");
  if (!cihaz) return;
  liste.replaceChildren(el("p", "soluk", "Yükleniyor…"));
  const p = await dene(() => invoke("pencereler", { cihaz }));
  // Bu arada başka bilgisayara geçilmiş olabilir.
  if (odaktaki() !== cihaz) return;
  if (!p?.length) return liste.replaceChildren(el("p", "soluk", p ? "Açık pencere yok." : "Liste alınamadı."));
  liste.replaceChildren(...p.map((x) => {
    const s = el("div", "satir"), bilgi = el("div", "bilgi", x.baslik), k = el("button", "", "Kapat"), z = el("button", "uyari", "Zorla kapat");
    bilgi.append(el("div", "soluk", x.surec));
    const kapat = (zorla) => dene(async () => {
      const h = await invoke("komut", { cihazlar: [cihaz], komut: { PencereKapat: { kimlik: x.kimlik, zorla } } });
      if (h.length) throw h[0][1];
      setTimeout(pencereleriYukle, 600);
    });
    k.onclick = () => kapat(false);
    z.title = "Kaydedilmemiş çalışma kaybolur";
    z.onclick = () => kapat(true);
    s.append(bilgi, k, z);
    return s;
  }));
}
$("odak-pencereler").onclick = () => { $("pencereler").showModal(); pencereleriYukle(); };
$("pencere-yenile").onclick = pencereleriYukle;
$("pencere-kapat").onclick = () => $("pencereler").close();

// --- Soru kutusu ---
function sor({ baslik, aciklama = "", etiket, deger = "", tamam }) {
  $("soru-baslik").textContent = baslik;
  $("soru-aciklama").textContent = aciklama;
  $("soru-aciklama").hidden = !aciklama;
  $("soru-alan").hidden = !etiket;
  $("soru-etiket").textContent = etiket ?? "";
  $("soru-metin").value = deger;
  $("soru-tamam").textContent = tamam;
  const d = $("soru");
  d.returnValue = "";
  d.showModal();
  if (etiket) $("soru-metin").select();
  return new Promise((coz) => d.addEventListener("close", () => coz(d.returnValue === "tamam" ? (etiket ? $("soru-metin").value.trim() : true) : null), { once: true }));
}
$("soru-vazgec").onclick = () => $("soru").close();
$("soru-metin").onkeydown = (e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); $("soru-tamam").click(); } };

// --- Sınıf işlemleri ---
const kilitMetni = "Lütfen öğretmeninizi dinleyin.";
async function kilitle(cihazlar, kilit) {
  if (kilit && !durum.kombinasyon && !(await tuslariAyarla())) return;
  await dene(() => invoke("kilitle", { cihazlar, metin: kilit ? kilitMetni : null }));
}
$("kilitle").onclick = () => kilitle(hedef(), true);
$("kilit-ac").onclick = () => kilitle(hedef(), false);
const yayin = (tamEkran) => dene(() => invoke("yayin_baslat", { cihazlar: hedef(), tamEkran }));
$("yayin-tam").onclick = () => yayin(true);
$("yayin-pencere").onclick = () => yayin(false);
$("yayin-dur").onclick = () => dene(() => invoke("yayin_durdur"));
$("mesaj").onclick = async () => {
  const m = await sor({ baslik: "Mesaj gönder", etiket: "Mesaj", tamam: "Gönder" });
  if (m) komut({ Mesaj: m }, "Mesaj gönderildi");
};
$("web").onclick = async () => {
  let a = await sor({ baslik: "Site aç", etiket: "Adres", deger: "https://", tamam: "Aç" });
  if (!a) return;
  if (!/^[a-z][a-z0-9+.-]*:/i.test(a)) a = "https://" + a;
  komut({ WebAc: a }, "Site açıldı");
};
$("program").onclick = async () => {
  const yol = await sor({ baslik: "Program aç", aciklama: "Programın öğrenci bilgisayarındaki tam yolunu yazın.", etiket: "Program yolu", deger: "C:\\Windows\\System32\\notepad.exe", tamam: "Aç" });
  if (yol) komut({ UygulamaAc: { yol, argumanlar: [] } }, "Program açıldı");
};
$("dosya").onclick = async () => {
  const c = bagliHedef();
  if (!c.length) return bildir("Bağlı bilgisayar yok.", true);
  await dene(() => invoke("dosya_gonder", { cihazlar: c }));
};
$("secimi-temizle").onclick = () => { secili.clear(); ciz(); };
$("sinif-adi").onclick = async () => {
  const ad = await sor({ baslik: "Sınıfın adı", etiket: "Ad", deger: durum.sinif_adi, tamam: "Kaydet" });
  if (ad) dene(() => invoke("sinif_adlandir", { ad }));
};

// Dosya: bütün sınıf için tek bir ilerleme satırı.
let aktarim = null;
function dosyaOlayi({ cihaz, ad, yuzde, hata }) {
  // Önceki aktarım bittiyse aynı dosyanın yeniden gönderimi baştan sayılır.
  const bitti = aktarim && [...aktarim.d.values()].every((y) => y < 0 || y === 100) && aktarim.d.has(cihaz);
  if (!aktarim || aktarim.ad !== ad || bitti) {
    if (aktarim) { clearTimeout(aktarim.zaman); aktarim.kutu.remove(); }
    aktarim = { ad, d: new Map(), kutu: bildir("", false, true) };
  }
  if (!aktarim.kutu.isConnected) $("bildirimler").append(aktarim.kutu);
  aktarim.d.set(cihaz, hata ? -1 : yuzde);
  if (hata) bildir(`${adi(cihaz)}, ${ad}: ${hata}`, true);
  const v = [...aktarim.d.values()], biten = v.filter((y) => y === 100).length, suren = v.filter((y) => y >= 0 && y < 100);
  aktarim.kutu.firstChild.textContent = suren.length
    ? `${ad} gönderiliyor: ${biten} tamamlandı, ${suren.length} sürüyor (%${Math.round(suren.reduce((a, b) => a + b, 0) / suren.length)})`
    : `${ad}: ${kac(biten)} aldı.`;
  // Sırada bekleyen öğrenci olabilir; yeni olay gelirse silme ertelenir.
  clearTimeout(aktarim.zaman);
  if (!suren.length) { const k = aktarim.kutu; aktarim.zaman = setTimeout(() => k.remove(), 15000); }
}

// --- Ödev toplama ---
let odevKutusu = null;
const odevIlerleme = (biten, toplam) => { if (odevKutusu) odevKutusu.firstChild.textContent = `Ödevler toplanıyor: ${biten}/${toplam}`; };
$("odev").onclick = async () => {
  const c = hedef();
  if (!bagliHedef().length) return bildir("Bağlı bilgisayar yok.", true);
  const t = new Date().toLocaleString("tr-TR", { day: "2-digit", month: "2-digit", year: "numeric", hour: "2-digit", minute: "2-digit" }).replace(":", ".");
  const ad = await sor({ baslik: `Ödev topla: ${secili.size ? kac(c.length) : "Tüm sınıf"}`, aciklama: "Öğrencilerin masaüstündeki Ödev Teslim klasörü alınır. Dosyalar öğrencide de kalır.", etiket: "Klasör adı", deger: `Ödev ${t}`, tamam: "Topla" });
  if (ad === null) return;
  if (odevKutusu) return;
  $("odev").disabled = true;
  odevKutusu = bildir("", false, true);
  odevIlerleme(0, c.length);
  const r = await dene(() => invoke("odev_topla", { cihazlar: c, ad: ad || `Ödev ${t}` }));
  odevKutusu.remove();
  odevKutusu = null;
  $("odev").disabled = !durum.cihazlar.length;
  if (r) odevSonucu(...r);
};
// Pencere açmaz: öğretmen o sırada yazı yazıyor veya bir bilgisayarı denetliyor olabilir.
function odevSonucu(klasor, sonuclar) {
  const alinan = sonuclar.filter((s) => s.dosya), dosya = alinan.reduce((a, s) => a + s.dosya, 0);
  const bos = sonuclar.filter((s) => !s.dosya && !s.hata && !s.atlanan.length), sorunlu = sonuclar.filter((s) => s.hata || s.atlanan.length);
  const b = bildir([dosya ? `${kac(alinan.length)}dan ${dosya} dosya alındı.` : "Hiç ödev gelmedi.", bos.length && `Klasörü boş: ${bos.length}.`, sorunlu.length && `Sorun olan: ${sorunlu.length}.`].filter(Boolean).join(" "), !!sorunlu.length, true);
  const dugme = (yazi, is) => { const d = el("button", "", yazi); d.onclick = is; b.lastChild.before(d); };
  if (klasor) dugme("Klasörü aç", () => dene(() => invoke("odev_klasoru_ac", { yol: klasor })));
  if (bos.length || sorunlu.length) dugme("Ayrıntı", () => {
    const bolum = (baslik, satirlar) => {
      const k = el("section"), u = el("ul");
      u.append(...satirlar.map((s) => el("li", "", s)));
      k.append(el("h3", "", baslik), u);
      return k;
    };
    const hatali = sonuclar.filter((s) => s.hata), atlanan = sonuclar.flatMap((s) => s.atlanan.map((a) => `${adi(s.cihaz)}, ${a}`));
    $("odev-liste").replaceChildren(...[
      hatali.length && bolum("Alınamayan bilgisayarlar", hatali.map((s) => `${adi(s.cihaz)}: ${s.hata}${s.dosya ? ` (${s.dosya} dosya alındı)` : ""}`)),
      bos.length && bolum("Klasörü boş olanlar", bos.map((s) => adi(s.cihaz))),
      atlanan.length && bolum("Alınmayan dosyalar", atlanan),
    ].filter(Boolean));
    $("odev-sonuc").showModal();
  });
}
$("odev-sonuc-kapat").onclick = () => $("odev-sonuc").close();

// --- Kısıtla ---
let kisitHedefi = [], kisitTuru = "Acik";
const satirlar = (k) => $(k).value.split(/[\n,;]+/).map((s) => s.trim()).filter(Boolean);
// Listeler bu bilgisayarda kalır; her derste yeniden yazılmaz.
const listeOku = (ad) => localStorage.getItem("kisit-" + ad) ?? "";
const siteliMi = (tur) => tur === "Yalniz" || tur === "Haric";
function kisitTuruSec(tur) {
  kisitTuru = tur;
  document.querySelector(`[name=internet][value=${tur}]`).checked = true;
  $("kisit-site-alan").hidden = $("kisit-not").hidden = !siteliMi(tur);
  $("kisit-site-etiket").textContent = tur === "Haric" ? "Yasaklı siteler (her satıra bir site)" : "İzinli siteler (her satıra bir site)";
  if (siteliMi(tur)) $("kisit-siteler").value = listeOku(tur);
}
for (const r of document.querySelectorAll("[name=internet]")) {
  r.onchange = () => {
    if (siteliMi(kisitTuru)) localStorage.setItem("kisit-" + kisitTuru, $("kisit-siteler").value);
    kisitTuruSec(r.value);
  };
}
$("kisit-ac").onclick = () => {
  kisitHedefi = hedef();
  // Hedefin tamamında aynı kısıtlama sürüyorsa pencere onu gösterir; birininki ötekilere yayılmaz.
  const suren = durum.cihazlar.filter((c) => kisitHedefi.includes(c.kimlik)).map((c) => c.kisit);
  const farkli = new Set(suren.map((k) => JSON.stringify(k))).size > 1, k = farkli ? null : suren[0];
  const tur = !k ? "Acik" : typeof k.internet === "string" ? k.internet : Object.keys(k.internet)[0];
  $("kisit-hedef").textContent = (secili.size ? `Seçili ${kac(secili.size)}` : "Tüm sınıf") + (farkli ? ". Şu anda kısıtlamaları farklı; uygularsanız hepsinde bunlar geçerli olur." : "");
  $("kisit-hata").textContent = "";
  kisitTuruSec(tur);
  if (siteliMi(tur)) $("kisit-siteler").value = k.internet[tur].join("\n");
  $("kisit-programlar").value = k ? k.uygulamalar.join("\n") : listeOku("program");
  $("kisit-usb").checked = k?.usb ?? false;
  $("kisit").showModal();
  document.querySelector("[name=internet]:checked").focus();
};
$("kisit-form").onsubmit = async (e) => {
  e.preventDefault();
  const kisit = { internet: siteliMi(kisitTuru) ? { [kisitTuru]: satirlar("kisit-siteler") } : kisitTuru, uygulamalar: satirlar("kisit-programlar"), usb: $("kisit-usb").checked };
  $("kisit-hata").textContent = "";
  try {
    await invoke("kisitla", { cihazlar: kisitHedefi, kisit });
  } catch (h) { $("kisit-hata").textContent = String(h); return; }
  if (siteliMi(kisitTuru)) localStorage.setItem("kisit-" + kisitTuru, $("kisit-siteler").value);
  localStorage.setItem("kisit-program", $("kisit-programlar").value);
  $("kisit").close();
};
const kisitKaldir = (cihazlar) => dene(() => invoke("kisitla", { cihazlar, kisit: { internet: "Acik", uygulamalar: [], usb: false } }));
$("kisit-hepsini-kaldir").onclick = () => kisitKaldir(durum.cihazlar.map((c) => c.kimlik));
$("kisit-kaldir").onclick = () => {
  kisitKaldir(kisitHedefi);
  $("kisit").close();
};
$("kisit-kapat").onclick = () => $("kisit").close();

// --- Güç ---
$("guc-ac").onclick = () => { $("guc-hedef").textContent = secili.size ? `Seçili ${kac(secili.size)}` : "Tüm sınıf"; $("guc").showModal(); };
$("guc-kapat").onclick = () => $("guc").close();
for (const b of document.querySelectorAll("[data-guc]")) {
  b.onclick = async () => {
    $("guc").close();
    const g = b.dataset.guc;
    if (g === "uyandir") {
      const n = await dene(() => invoke("uyandir", { cihazlar: hedef() }));
      return n === undefined || bildir(n ? "Açma sinyali gönderildi. Bilgisayarların açılması bir iki dakika sürebilir." : "Kapalı bilgisayar yok veya ağ adresi bilinmiyor.");
    }
    const n = bagliHedef().length;
    if (!n) return bildir("Bağlı bilgisayar yok.", true);
    if (await sor({ baslik: `${kac(n)}: ${b.textContent.toLocaleLowerCase("tr")}?`, aciklama: "Öğrencilerin kaydetmediği çalışmalar kaybolur.", tamam: b.textContent })) komut({ Guc: g }, "Komut gönderildi");
  };
}

// --- Kayıt ---
/** Yoldaki onay istekleri. İstekler yolda yer değiştirebilir; kayıt, onay ulaşmadan kapatılırsa düşerdi. */
let onay = Promise.resolve();
const onayla = (kimlikler) => (onay = Promise.all([onay, dene(() => invoke("kaydi_onayla", { kimlikler }))]));
function bekleyenleriCiz() {
  const { bekleyenler } = durum;
  $("hepsini-onayla").hidden = bekleyenler.length < 2;
  // Odak, her yenilemede kaybolmasın diye yalnızca liste değişince yeniden kurulur.
  const imza = JSON.stringify(bekleyenler);
  if ($("bekleyenler").dataset.imza === imza) return;
  $("bekleyenler").dataset.imza = imza;
  if (!bekleyenler.length) return $("bekleyenler").replaceChildren(el("p", "soluk", "Onay bekleyen bilgisayar yok."));
  $("bekleyenler").replaceChildren(...bekleyenler.map((b) => {
    const s = el("div", "satir"), o = el("button", "ana", "Onayla"), r = el("button", "", "Reddet");
    o.onclick = () => onayla([b.kimlik]);
    r.onclick = () => dene(() => invoke("kaydi_reddet", { kimlik: b.kimlik }));
    s.append(el("span", "kod", b.kod), el("span", "bilgi", b.ad), o, r);
    return s;
  }));
}
$("kayit-ac").onclick = $("bos-kayit").onclick = async () => {
  $("kayit").showModal();
  await dene(() => invoke("kayit_penceresi", { acik: true }));
  $("adresler").textContent = ((await dene(() => invoke("adresler"))) ?? []).join(", ") || "ağ bağlantısı yok";
};
$("kayit").addEventListener("close", async () => { await onay; dene(() => invoke("kayit_penceresi", { acik: false })); });
$("kayit-kapat").onclick = () => $("kayit").close();
$("kayit-dosyasi").onclick = async () => { if (await dene(() => invoke("kayit_dosyasi"))) bildir("Kayıt dosyası kaydedildi."); };
$("hepsini-onayla").onclick = async () => {
  // Soru açıkken gelen yeni istek onaylanmaz.
  const k = durum.bekleyenler.map((b) => b.kimlik);
  if (await sor({ baslik: `${kac(k.length)} onaylansın mı?`, aciklama: "Yalnızca listedeki bütün kodları öğrenci ekranlarındakiyle karşılaştırdıysanız onaylayın. Yabancı bir bilgisayar da istek göndermiş olabilir.", tamam: "Hepsini onayla" })) onayla(k);
};

// --- Kilit açma tuşları ---
let secilenTuslar = [], tusBasili = new Set();
/** Kaydedilirse doğru döner. */
async function tuslariAyarla() {
  if (durum.yayin) { bildir("Tuşlar öğrencilere görünmesin diye önce yayını durdurun.", true); return false; }
  const d = $("tuslar");
  d.returnValue = "";
  d.showModal();
  $("tuslar-kutu").focus();
  return new Promise((coz) => d.addEventListener("close", () => coz(d.returnValue === "tamam"), { once: true }));
}
const TUS_ADI = { Control: "Ctrl", Shift: "Shift", Alt: "Alt", " ": "Boşluk" };
$("tuslar-kutu").onkeydown = (e) => {
  // Tab ve Esc klavyeyle gezinmek için serbest kalır.
  if (["Tab", "Escape"].includes(e.code)) return;
  e.preventDefault();
  if (e.repeat) return;
  const kod = TUSLAR.get(e.code);
  // AltGr, Windows'ta fazladan bir Ctrl üretir.
  if (!kod || ["AltRight", "MetaLeft", "MetaRight", "ContextMenu"].includes(e.code)) { $("tuslar-hata").textContent = "Bu tuş kullanılamaz."; return; }
  if (!tusBasili.size) secilenTuslar = [];
  tusBasili.add(e.code);
  $("tuslar-hata").textContent = "";
  // Öğrenci bilgisayarı sağ/sol ve sayı takımı ayrımı yapmaz.
  const sade = e.code === "ShiftRight" ? TUSLAR.get("ShiftLeft") : kod & 0xff;
  if (!secilenTuslar.some((t) => t.kod === sade)) secilenTuslar.push({ kod: sade, ad: TUS_ADI[e.key] ?? e.code.replace(/^(Key|Digit)/, "") });
  $("tuslar-kutu").value = secilenTuslar.map((t) => t.ad).join(" + ");
  $("tuslar-kaydet").disabled = secilenTuslar.length < 3;
};
$("tuslar-kutu").onkeyup = (e) => tusBasili.delete(e.code);
$("tuslar-kutu").onblur = () => tusBasili.clear();
$("tuslar-ac").onclick = tuslariAyarla;
$("tuslar-kapat").onclick = () => $("tuslar").close();
$("tuslar-kaydet").onclick = async () => {
  try {
    await invoke("kombinasyon_ayarla", { tuslar: secilenTuslar.map((t) => t.kod) });
    $("tuslar").close("tamam");
    bildir("Kilit açma tuşları kaydedildi.");
  } catch (e) { $("tuslar-hata").textContent = String(e); }
};
$("tuslar").addEventListener("close", () => {
  secilenTuslar = [];
  $("tuslar-kutu").value = $("tuslar-hata").textContent = "";
  $("tuslar-kaydet").disabled = true;
});

// --- Yedek ---
async function yedekIsi(ad, tamam) {
  $("yedek-hata").textContent = "";
  try {
    if (await invoke(ad, { parola: $("yedek-parola").value })) { $("yedek").close(); bildir(tamam); }
  } catch (e) { $("yedek-hata").textContent = String(e); }
}
$("yedek-ac").onclick = () => $("yedek").showModal();
$("yedek-al").onclick = () => yedekIsi("yedekle", "Yedek kaydedildi.");
$("geri-yukle").onclick = () => yedekIsi("geri_yukle", "Yedek yüklendi.");
$("yedek-kapat").onclick = () => $("yedek").close();
$("yedek").addEventListener("close", () => { $("yedek-parola").value = ""; $("yedek-hata").textContent = ""; });

// --- Güncelleme ---
async function guncellemeBak() {
  // İnternet yoksa sessiz kalır; program internetsiz de kullanılır.
  const surum = await invoke("yeni_surum").catch((e) => console.warn("güncelleme", e)), d = $("guncelle");
  if (!surum) return;
  d.textContent = `Güncelle (${surum})`;
  d.hidden = false;
  d.onclick = async () => {
    if (!(await sor({ baslik: `Kürsü ${surum} kurulsun mu?`, aciklama: "Program kapanıp yeniden açılır; o sırada kilitler, kısıtlamalar ve yayın kalkar. Windows izin isterse Evet'e basın.", tamam: "Güncelle" }))) return;
    d.disabled = true;
    d.textContent = "Güncelleniyor…";
    // Başarılıysa program yeniden açılır, buraya dönülmez.
    await dene(() => invoke("guncelle"));
    d.disabled = false;
    d.textContent = `Güncelle (${surum})`;
  };
}

// --- Başlangıç ---
const olay = new Channel(), kare = new Channel();
olay.onmessage = (o) => {
  if (o.tur === "degisti") yenile();
  else if (o.tur === "izgara") { const y = kartlar.get(o.cihaz); if (y) resimYenile(y, o.cihaz, o.sira); }
  else if (o.tur === "bildirim") bildir(o.metin, true);
  else if (o.tur === "dosya") dosyaOlayi(o);
  else if (o.tur === "odev") odevIlerleme(o.biten, o.toplam);
};
kare.onmessage = (v) => kareGeldi(v instanceof ArrayBuffer ? v : new Uint8Array(v).buffer);
const sorun = await invoke("acilis_sorunu");
if (sorun) {
  // Sınıf açılamadı: yedek yüklenene dek başka hiçbir işlem çalışmaz.
  $("yedek-baslik").textContent = "Sınıf açılamadı";
  $("yedek-aciklama").textContent = `${sorun}. Aldığınız yedeğin parolasını yazıp yedeği seçin; program kendiliğinden yeniden açılır. Şimdiki dosyalar silinmez, ayrı bir klasöre taşınır.`;
  $("yedek-al").hidden = $("yedek-kapat").hidden = true;
  $("yedek").addEventListener("close", () => $("yedek").showModal());
  $("yedek").showModal();
} else {
  await invoke("dinle", { olay, kare });
  durum = (await dene(() => invoke("gorunum"))) ?? durum;
  ciz();
  izlemeyiAyarla();
  guncellemeBak();
}
