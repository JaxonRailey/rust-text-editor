// Il sito si comporta come l'editor: file, schede, ricerca e impostazioni.
const $ = (s, da = document) => da.querySelector(s);
const $$ = (s, da = document) => [...da.querySelectorAll(s)];
const file = $$("article");
const stretto = matchMedia("(max-width: 760px)");
const schede = $(".schede");
let aperti = ["leggimi", "funzioni", "da-sapere"];

// ---- File e schede ----
const attuale = () => {
    const id = location.hash.slice(1);
    return file.some((f) => f.id === id) ? id : "leggimi";
};

function mostra(fuoco) {
    const id = attuale();
    if (!aperti.includes(id)) aperti.push(id);
    for (const f of file) f.classList.toggle("aperto", f.id === id);
    for (const a of $$(".elenco a")) {
        if (a.hash === "#" + id) a.setAttribute("aria-current", "page");
        else a.removeAttribute("aria-current");
    }
    $("#lingua").textContent = $("#" + id).dataset.lingua;
    disegnaSchede(id);
    numera();
    if (stretto.matches) pannello(null);
    if (fuoco) $("main").focus({ preventScroll: true });
}

function disegnaSchede(id) {
    schede.replaceChildren(...aperti.map((nome) => {
        const f = $("#" + nome);
        const scheda = document.createElement("div");
        scheda.className = f.dataset.tipo + (nome === id ? " attiva" : "");
        scheda.innerHTML = `<a href="#${nome}"><svg><use href="#i-file"/></svg>${f.dataset.nome}</a>
            <button type="button" aria-label="Chiudi ${f.dataset.nome}"><svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6 6 18"/></svg></button>`;
        if (nome === id) $("a", scheda).setAttribute("aria-current", "page");
        $("button", scheda).onclick = () => chiudi(nome);
        return scheda;
    }));
    const attiva = $(".attiva", schede);
    schede.scrollLeft = attiva.offsetLeft - schede.offsetLeft - 40;
}

// Il file già aperto non cambia l'indirizzo: va mostrato a mano.
for (const a of $$(".elenco a, .attivita a")) {
    a.addEventListener("click", () => { if (a.hash.slice(1) === attuale()) mostra(true); });
}

function chiudi(nome) {
    const posto = aperti.indexOf(nome);
    const era = attuale() === nome;
    aperti.splice(posto, 1);
    if (!aperti.length) aperti = ["leggimi"];
    if (era) location.hash = aperti[Math.min(posto, aperti.length - 1)];
    if (!era || attuale() === nome) mostra();
}

// ---- Numeri di riga ----
function numera() {
    const id = attuale();
    if (id === "schermata") return;
    const dove = $("#" + id + ".diviso .codice") ?? $("#" + id);
    let numeri = $(".numeri", dove);
    if (!numeri) {
        numeri = document.createElement("div");
        numeri.className = "numeri";
        numeri.setAttribute("aria-hidden", "true");
        dove.append(numeri);
    }
    numeri.textContent = "";
    const ultimo = numeri.previousElementSibling;
    const passo = parseFloat(getComputedStyle(numeri).lineHeight);
    const alto = ultimo.getBoundingClientRect().bottom - dove.getBoundingClientRect().top + dove.scrollTop - numeri.offsetTop;
    numeri.textContent = Array.from({ length: Math.round(alto / passo) }, (_, i) => i + 1).join("\n");
}

// ---- Pannelli ----
function pannello(nome) {
    document.body.classList.toggle("chiuso", !nome);
    for (const b of $$("[data-pannello]")) b.setAttribute("aria-pressed", String(b.dataset.pannello === nome));
    if (nome) {
        $("#p-file").hidden = nome !== "file";
        $("#p-cerca").hidden = nome !== "cerca";
    }
}
for (const b of $$("[data-pannello]")) {
    b.onclick = () => {
        const apri = b.getAttribute("aria-pressed") !== "true";
        pannello(apri ? b.dataset.pannello : null);
        if (apri && b.dataset.pannello === "cerca") $("#cerca").focus();
        numera();
    };
}

// ---- Ricerca ----
const righe = file.flatMap((f) => $$("h1, h2, p, li, td:first-child, [data-demo]", f)
    .filter((el) => !el.closest(".esempi") && el.textContent.trim())
    .map((el) => ({ f, el, testo: el.textContent.replace(/\s+/g, " ").trim() })));

function cerca() {
    const parola = $("#cerca").value.trim().toLowerCase();
    const trovate = parola ? righe.filter((r) => r.testo.toLowerCase().includes(parola)) : [];
    const gruppi = new Set(trovate.map((r) => r.f));
    $("#esito").textContent = !parola ? "Prova con “git” o “chiave”."
        : trovate.length ? `${trovate.length} ${trovate.length === 1 ? "riga" : "righe"} in ${gruppi.size} file` : "Nessun risultato.";
    $("#risultati").replaceChildren(...[...gruppi].flatMap((f) => {
        const titolo = document.createElement("h3");
        titolo.textContent = f.dataset.nome;
        return [titolo, ...trovate.filter((r) => r.f === f).map((r) => risultato(r, parola))];
    }));
}

function risultato({ f, el, testo }, parola) {
    const b = document.createElement("button");
    const da = testo.toLowerCase().indexOf(parola);
    const segno = document.createElement("mark");
    segno.textContent = testo.slice(da, da + parola.length);
    b.type = "button";
    b.append((da > 14 ? "…" : "") + testo.slice(da > 14 ? da - 12 : 0, da), segno, testo.slice(da + parola.length));
    b.onclick = () => {
        for (const t of $$(".trovata")) t.classList.remove("trovata");
        el.classList.add("trovata");
        history.pushState(null, "", "#" + f.id);
        mostra();
        el.scrollIntoView({ block: "center" });
    };
    return b;
}
$("#cerca").oninput = cerca;

// ---- settings.json ----
for (const b of $$("[data-spegni]")) {
    b.onclick = () => {
        const acceso = b.getAttribute("aria-pressed") !== "true";
        b.setAttribute("aria-pressed", String(acceso));
        b.textContent = String(acceso);
        for (const el of $$(`[data-parte="${b.dataset.spegni}"]`)) el.hidden = !acceso;
    };
}

// ---- funzioni.ts ----
function esempio(nome) {
    for (const b of $$("[data-demo]")) b.setAttribute("aria-pressed", String(b.dataset.demo === nome));
    for (const s of $$(".esempi section")) s.hidden = s.id !== "d-" + nome;
}
for (const b of $$("[data-demo]")) {
    b.onclick = () => {
        esempio(b.dataset.demo);
        if (matchMedia("(max-width: 1080px)").matches) $(".esempi").scrollIntoView({ block: "nearest" });
    };
}

const specchia = () => { for (const s of $$(".multi span")) s.textContent = $("#multi").value; };
$("#multi").oninput = specchia;

$("#prova-cerca").onclick = () => {
    pannello("cerca");
    $("#cerca").value = "Telegram";
    cerca();
    $("#cerca").focus();
};

const disordine = $("#disordine").textContent;
const ordine = `function totale(voci) {
    let s = 0;
    for (const v of voci) {
        s += v.prezzo;
    }
    return s;
}`;
$("#formatta").onclick = (e) => {
    const fatto = $("#disordine").textContent === ordine;
    $("#disordine").textContent = fatto ? disordine : ordine;
    e.target.textContent = fatto ? "Formatta" : "Annulla";
};

// Il testo sparisce e torna, come dopo una chiusura improvvisa.
let bozza = "";
$("#chiudi-bozza").onclick = (e) => {
    const campo = $("#bozza");
    const chiuso = campo.disabled;
    if (!chiuso) bozza = campo.value;
    campo.value = chiuso ? bozza : "";
    campo.disabled = !chiuso;
    e.target.textContent = chiuso ? "Chiudi all'improvviso" : "Riapri";
};

function impagina() {
    $("#resa").replaceChildren(...$("#md").value.split("\n").filter((r) => r.trim()).map((riga) => {
        const [, segno, casella, testo] = riga.match(/^(#{1,3} |- )?(\[[ xX]\] )?(.*)$/);
        const el = document.createElement(segno?.startsWith("#") ? "h4" : "div");
        if (segno === "- ") el.className = "voce" + (casella ? " casella" : "") + (/x/i.test(casella ?? "") ? " fatta" : "");
        const dentro = document.createElement("span");
        testo.split(/\*\*(.+?)\*\*/).forEach((pezzo, i) => {
            const b = document.createElement(i % 2 ? "b" : "span");
            b.textContent = pezzo;
            dentro.append(b);
        });
        el.append(dentro);
        return el;
    }));
}
$("#md").oninput = impagina;

// ---- Avvio ----
specchia();
impagina();
esempio("scrivi");
if (!stretto.matches) pannello("file");
mostra();
addEventListener("hashchange", () => mostra(true));
addEventListener("resize", numera);
document.fonts?.ready.then(numera);
